mod commands;
mod events;
mod input;
mod state;

pub use commands::Command;
pub use events::AppEvent;
#[allow(unused_imports)]
pub use state::{AppState, ChatMessage, ConnectionStatus, KeyAction, MessageRole};

use anyhow::{Context, Result};
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind, MouseEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures::StreamExt;
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::{self, Stdout, Write};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::{AgentEvent, AgentRuntime, HumanPriority, TaskBoard};
use crate::config::Config;
use crate::protocol::mcp_client::{self, SharedMcpHub};
use crate::tools::{self, ToolRegistry};
use crate::ui;

pub struct App {
    state: AppState,
    agent: Arc<AgentRuntime>,
    tools: Arc<ToolRegistry>,
    mcp: SharedMcpHub,
    human: Arc<HumanPriority>,
    tasks: TaskBoard,
    cancel: Option<CancellationToken>,
}

impl App {
    pub fn new() -> Self {
        let _ = crate::workspace::init();
        let config = Config::from_env();
        let registry = Arc::new(tools::default_registry());
        let tool_names = registry.names();
        let agent = Arc::new(AgentRuntime::new(
            config.model.clone(),
            Arc::clone(&registry),
        ));
        let human = agent.human_priority();
        let tasks = agent.task_board();
        Self {
            state: AppState::from_config(&config, tool_names),
            agent,
            tools: registry,
            mcp: mcp_client::new_shared_hub(),
            human,
            tasks,
            cancel: None,
        }
    }

    pub async fn run(&mut self) -> Result<()> {
        let mut terminal = setup_terminal()?;

        {
            let mut hub = self.mcp.lock().await;
            let summary = hub.bootstrap(self.tools.as_ref()).await;
            self.state.tool_names = self.tools.names();
            self.state.push_system(summary);
        }

        // Boot-warm SymbolMap in the background (load SQLite or one-time full index).
        let boot_tasks = self.tasks.clone();
        let boot_id = boot_tasks.start("boot-warm");
        tokio::task::spawn_blocking(move || {
            match crate::tools::boot_warm_index() {
                Ok(stats) => {
                    boot_tasks.finish(
                        boot_id,
                        true,
                        format!(
                            "files={} symbols={} bytes={}",
                            stats.files_indexed, stats.symbols, stats.bytes_indexed
                        ),
                    );
                    tracing::info!(
                        files = stats.files_indexed,
                        symbols = stats.symbols,
                        "boot-warm ready"
                    );
                }
                Err(err) => {
                    boot_tasks.finish(boot_id, false, err.to_string());
                    tracing::warn!(error = %err, "boot-warm failed");
                }
            }
        });

        let result = self.event_loop(&mut terminal).await;
        restore_terminal(&mut terminal)?;
        result
    }

    async fn event_loop(
        &mut self,
        terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    ) -> Result<()> {
        let (tx, mut rx) = mpsc::unbounded_channel::<AppEvent>();

        let event_tx = tx.clone();
        tokio::task::spawn_blocking(move || loop {
            match event::poll(Duration::from_millis(100)) {
                Ok(true) => match event::read() {
                    Ok(Event::Key(key)) => {
                        if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                            continue;
                        }
                        if event_tx.send(AppEvent::Key(key)).is_err() {
                            break;
                        }
                    }
                    Ok(Event::Resize(width, height)) => {
                        if event_tx.send(AppEvent::Resize { width, height }).is_err() {
                            break;
                        }
                    }
                    Ok(Event::Mouse(mouse)) => {
                        let event = match mouse.kind {
                            MouseEventKind::ScrollUp => AppEvent::Scroll { delta: 1 },
                            MouseEventKind::ScrollDown => AppEvent::Scroll { delta: -1 },
                            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                                AppEvent::HumanMouse
                            }
                            _ => continue,
                        };
                        if event_tx.send(event).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(err) => {
                        tracing::error!(error = %err, "terminal event error");
                        let _ = event_tx.send(AppEvent::Quit);
                        break;
                    }
                },
                Ok(false) => {
                    if event_tx.send(AppEvent::Tick).is_err() {
                        break;
                    }
                }
                Err(err) => {
                    tracing::error!(error = %err, "terminal poll error");
                    let _ = event_tx.send(AppEvent::Quit);
                    break;
                }
            }
        });

        let signal_tx = tx.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                let _ = signal_tx.send(AppEvent::Interrupt);
            }
        });

        terminal
            .draw(|frame| ui::render(frame, &self.state))
            .context("failed to draw UI")?;
        let _ = terminal.backend_mut().flush();

        loop {

            let Some(first) = rx.recv().await else {
                break;
            };
            let mut should_quit = self.handle_event(first, &tx);
            while !should_quit {
                match rx.try_recv() {
                    Ok(ev) => {
                        should_quit = self.handle_event(ev, &tx);
                    }
                    Err(_) => break,
                }
            }

            terminal
                .draw(|frame| ui::render(frame, &self.state))
                .context("failed to draw UI")?;
            let _ = terminal.backend_mut().flush();

            if should_quit {
                self.cancel_agent();
                break;
            }
        }

        Ok(())
    }

    fn handle_event(&mut self, event: AppEvent, tx: &mpsc::UnboundedSender<AppEvent>) -> bool {
        match event {
            AppEvent::Quit => true,
            AppEvent::Interrupt => {
                if self.state.agent_busy {
                    self.cancel_agent();
                    false
                } else {
                    true
                }
            }
            AppEvent::Tick => {
                self.state.tick();
                false
            }
            AppEvent::HumanMouse => {

                false
            }
            AppEvent::Resize { width, height } => {
                self.state.on_resize(width, height);
                false
            }
            AppEvent::Scroll { delta } => {
                if delta > 0 {
                    self.state.scroll_offset =
                        self.state.scroll_offset.saturating_add(delta as u16);
                } else {
                    self.state.scroll_offset =
                        self.state.scroll_offset.saturating_sub((-delta) as u16);
                }
                false
            }
            AppEvent::AgentDelta { text } => {
                self.state.append_agent_delta(&text);
                false
            }
            AppEvent::AgentThinking { text } => {
                self.state.append_thinking_delta(&text);
                false
            }
            AppEvent::AgentTool { name, ok, detail } => {
                match ok {
                    None => self.state.tool_start(&name),
                    Some(flag) => self.state.tool_end(&name, flag, &detail),
                }
                false
            }
            AppEvent::PermissionAsk {
                tool,
                detail,
                reply,
            } => {
                self.state.begin_permission_ask(tool, detail, reply);
                false
            }
            AppEvent::AgentDone => {
                self.cancel = None;
                self.state.finish_agent_stream(false);
                false
            }
            AppEvent::AgentCancelled => {
                self.cancel = None;
                self.state.finish_agent_stream(true);
                false
            }
            AppEvent::AgentError { message } => {
                self.cancel = None;
                self.state.fail_agent_stream(message);
                false
            }
            AppEvent::SystemNotice { text } => {
                self.state.push_system(text);
                false
            }
            AppEvent::ToolsChanged { names } => {
                self.state.tool_names = names;
                false
            }
            AppEvent::Key(key) => match self.state.on_key(key) {
                KeyAction::Quit => true,
                KeyAction::PromptAgent => {
                    self.start_agent_stream(tx.clone());
                    false
                }
                KeyAction::CancelAgent => {
                    self.cancel_agent();
                    false
                }
                KeyAction::ShowTasks => {
                    self.state.push_system(self.tasks.summary());
                    false
                }
                KeyAction::Mcp { args } => {
                    self.run_mcp_command(args, tx.clone());
                    false
                }
                KeyAction::Continue => false,
            },
        }
    }

    fn run_mcp_command(&self, args: Vec<String>, tx: mpsc::UnboundedSender<AppEvent>) {
        let hub = Arc::clone(&self.mcp);
        let tools = Arc::clone(&self.tools);
        tokio::spawn(async move {
            let text = {
                let mut hub = hub.lock().await;
                hub.handle_command(&args, tools.as_ref()).await
            };
            let names = tools.names();
            let _ = tx.send(AppEvent::SystemNotice { text });
            let _ = tx.send(AppEvent::ToolsChanged { names });
        });
    }

    fn cancel_agent(&mut self) {
        self.human.interrupt();
        self.tasks.cancel_all_running();
        self.state.deny_pending_permission();
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
    }

    fn start_agent_stream(&mut self, tx: mpsc::UnboundedSender<AppEvent>) {
        if self.state.agent_busy {
            return;
        }

        let Some(prompt) = self.state.latest_user_prompt() else {
            self.state.push_system("nothing to send");
            return;
        };

        self.state.begin_agent_stream();
        let history = self.state.chat_history_for_llm();

        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());

        let agent = Arc::clone(&self.agent);
        tokio::spawn(async move {
            let mut stream = agent.run(prompt, history, cancel.clone());
            while let Some(event) = stream.next().await {
                if cancel.is_cancelled()
                    && !matches!(event, AgentEvent::Cancelled | AgentEvent::Error(_))
                {
                    let _ = tx.send(AppEvent::AgentCancelled);
                    return;
                }
                let app_event = match event {
                    AgentEvent::ThinkingDelta(text) => AppEvent::AgentThinking { text },
                    AgentEvent::TextDelta(text) => AppEvent::AgentDelta { text },
                    AgentEvent::ToolStart { name } => AppEvent::AgentTool {
                        name,
                        ok: None,
                        detail: String::new(),
                    },
                    AgentEvent::PermissionAsk {
                        tool,
                        detail,
                        reply,
                    } => AppEvent::PermissionAsk {
                        tool,
                        detail,
                        reply,
                    },
                    AgentEvent::ToolEnd { name, ok, summary } => AppEvent::AgentTool {
                        name,
                        ok: Some(ok),
                        detail: summary,
                    },
                    AgentEvent::Done => AppEvent::AgentDone,
                    AgentEvent::Cancelled => AppEvent::AgentCancelled,
                    AgentEvent::Error(message) => AppEvent::AgentError { message },
                };
                if tx.send(app_event).is_err() {
                    return;
                }
            }
        });
    }
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode().context("enable raw mode")?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture).context("enter alternate screen")?;
    let backend = CrosstermBackend::new(stdout);
    Terminal::new(backend).context("create terminal")
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode().context("disable raw mode")?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )
    .context("leave alternate screen")?;
    terminal.show_cursor().context("show cursor")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn ctrl_c_quits_when_idle() {
        let mut state = AppState::new();
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(state.on_key(key), KeyAction::Quit);
    }

    #[test]
    fn plain_q_types_letter() {
        let mut state = AppState::new();
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        assert_eq!(state.on_key(key), KeyAction::Continue);
        assert_eq!(state.input.as_string(), "q");
    }
}
