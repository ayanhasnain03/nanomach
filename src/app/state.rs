use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

use super::commands::Command;
use super::input::InputBuffer;
use crate::ai::{ChatTurn, TurnRole};
use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageRole {
    User,
    Agent,
    System,
    Tool,
    Thinking,
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
    /// Wall time for this bubble (agent turn or tool call), when known.
    pub elapsed_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
}

impl ConnectionStatus {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    Continue,
    Quit,

    PromptAgent,

    CancelAgent,

    ShowTasks,

    Mcp { args: Vec<String> },
}

#[derive(Debug)]
pub struct PendingPermission {
    pub tool: String,
    pub detail: String,
    reply: oneshot::Sender<bool>,
}

impl PendingPermission {
    pub fn reply(self, allow: bool) {
        let _ = self.reply.send(allow);
    }
}

#[derive(Debug)]
pub struct AppState {
    pub title: String,
    pub model: String,
    pub connection: ConnectionStatus,
    pub messages: Vec<ChatMessage>,
    pub input: InputBuffer,

    pub scroll_offset: u16,
    pub terminal_size: (u16, u16),
    pub started_at: Instant,
    pub tick_count: u64,

    pub history: Vec<String>,

    pub history_index: Option<usize>,

    history_draft: String,
    pub show_help: bool,

    pub notice: Option<String>,

    pub agent_busy: bool,

    /// When the current agent turn started (live timer while busy).
    agent_started_at: Option<Instant>,

    /// Last completed agent turn duration.
    pub last_turn_ms: Option<u64>,

    tool_started_at: Option<Instant>,

    streaming_idx: Option<usize>,

    thinking_idx: Option<usize>,

    pending_tool_idx: Option<usize>,

    pub tool_names: Vec<String>,

    pub pending_permission: Option<PendingPermission>,
}

impl AppState {
    pub fn from_config(config: &Config, tool_names: Vec<String>) -> Self {
        let connection = if config.api_key_present {
            ConnectionStatus::Connected
        } else {
            ConnectionStatus::Disconnected
        };

        let notice = if config.api_key_present {
            Some(format!(
                "ready  ·  {}  ·  enter to send  ·  f1 help",
                config.model
            ))
        } else {
            Some("set OPENAI_API_KEY so Natasha can reply".into())
        };

        let intro = if config.api_key_present {
            format!("online · {} · ready when you are", config.model)
        } else {
            "offline · set OPENAI_API_KEY".into()
        };

        Self {
            title: "Natasha".into(),
            model: config.model.clone(),
            connection,
            messages: vec![ChatMessage {
                role: MessageRole::System,
                content: intro,
                elapsed_ms: None,
            }],
            input: InputBuffer::new(),
            scroll_offset: 0,
            terminal_size: (80, 24),
            started_at: Instant::now(),
            tick_count: 0,
            history: Vec::new(),
            history_index: None,
            history_draft: String::new(),
            show_help: false,
            notice,
            agent_busy: false,
            agent_started_at: None,
            last_turn_ms: None,
            tool_started_at: None,
            streaming_idx: None,
            thinking_idx: None,
            pending_tool_idx: None,
            tool_names,
            pending_permission: None,
        }
    }

    #[cfg(test)]
    pub fn new() -> Self {
        Self::from_config(
            &Config::from_env(),
            vec!["echo".into(), "session_info".into()],
        )
    }

    pub fn tick(&mut self) {
        self.tick_count = self.tick_count.wrapping_add(1);
    }

    pub fn on_resize(&mut self, width: u16, height: u16) {
        self.terminal_size = (width, height);
        tracing::debug!(width, height, "terminal resized");
    }

    pub fn uptime(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// Elapsed ms for the in-flight agent turn, if any.
    pub fn agent_elapsed_ms(&self) -> Option<u64> {
        self.agent_started_at
            .map(|t| t.elapsed().as_millis() as u64)
    }

    pub fn push_system(&mut self, content: impl Into<String>) {
        self.messages.push(ChatMessage {
            role: MessageRole::System,
            content: content.into(),
            elapsed_ms: None,
        });
    }

    pub fn push_tool(&mut self, content: impl Into<String>) {
        self.messages.push(ChatMessage {
            role: MessageRole::Tool,
            content: content.into(),
            elapsed_ms: None,
        });
        self.scroll_offset = 0;
    }

    pub fn set_notice(&mut self, text: impl Into<String>) {
        self.notice = Some(text.into());
    }


    pub fn begin_permission_ask(
        &mut self,
        tool: String,
        detail: String,
        reply: oneshot::Sender<bool>,
    ) {

        if let Some(prev) = self.pending_permission.take() {
            prev.reply(false);
        }
        self.pending_permission = Some(PendingPermission {
            tool: tool.clone(),
            detail,
            reply,
        });
        self.set_notice(format!("allow `{tool}`?  y / n"));
    }


    pub fn answer_permission(&mut self, allow: bool) -> bool {
        let Some(pending) = self.pending_permission.take() else {
            return false;
        };
        let tool = pending.tool.clone();
        pending.reply(allow);
        if allow {
            self.set_notice(format!("allowed `{tool}`"));
        } else {
            self.set_notice(format!("denied `{tool}`"));
        }
        true
    }


    pub fn deny_pending_permission(&mut self) {
        if let Some(pending) = self.pending_permission.take() {
            pending.reply(false);
        }
    }


    pub fn chat_history_for_llm(&self) -> Vec<ChatTurn> {
        let Some(prompt_idx) = self
            .messages
            .iter()
            .rposition(|m| m.role == MessageRole::User)
        else {
            return Vec::new();
        };

        let mut turns = Vec::new();
        for msg in &self.messages[..prompt_idx] {
            match msg.role {
                MessageRole::User if !msg.content.is_empty() => {
                    turns.push(ChatTurn {
                        role: TurnRole::User,
                        content: msg.content.clone(),
                    });
                }
                MessageRole::Agent if !msg.content.is_empty() => {
                    turns.push(ChatTurn {
                        role: TurnRole::Assistant,
                        content: msg.content.clone(),
                    });
                }
                _ => {}
            }
        }
        turns
    }


    pub fn latest_user_prompt(&self) -> Option<String> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::User)
            .map(|m| m.content.clone())
    }


    pub fn begin_agent_stream(&mut self) {
        self.agent_busy = true;
        self.connection = ConnectionStatus::Connecting;
        self.agent_started_at = Some(Instant::now());
        self.tool_started_at = None;
        self.thinking_idx = None;
        self.pending_tool_idx = None;
        self.messages.push(ChatMessage {
            role: MessageRole::Agent,
            content: String::new(),
            elapsed_ms: None,
        });
        self.streaming_idx = Some(self.messages.len() - 1);
        self.scroll_offset = 0;
        self.set_notice("thinking…  esc to cancel");
    }


    pub fn split_agent_bubble(&mut self) {
        self.streaming_idx = None;
        self.thinking_idx = None;
    }

    pub fn append_thinking_delta(&mut self, text: &str) {
        if self.thinking_idx.is_none() {
            self.messages.push(ChatMessage {
                role: MessageRole::Thinking,
                content: String::new(),
                elapsed_ms: None,
            });
            self.thinking_idx = Some(self.messages.len() - 1);
        }
        if let Some(idx) = self.thinking_idx {
            if let Some(msg) = self.messages.get_mut(idx) {
                msg.content.push_str(text);
            }
        }
        self.scroll_offset = 0;
    }

    pub fn append_agent_delta(&mut self, text: &str) {
        self.thinking_idx = None;
        if self.streaming_idx.is_none() {
            self.messages.push(ChatMessage {
                role: MessageRole::Agent,
                content: String::new(),
                elapsed_ms: None,
            });
            self.streaming_idx = Some(self.messages.len() - 1);
        }
        if let Some(idx) = self.streaming_idx {
            if let Some(msg) = self.messages.get_mut(idx) {
                msg.content.push_str(text);
            }
        }
        self.scroll_offset = 0;
    }

    pub fn tool_start(&mut self, name: &str) {
        self.thinking_idx = None;
        self.tool_started_at = Some(Instant::now());
        self.messages.push(ChatMessage {
            role: MessageRole::Tool,
            content: format!("running {name}…"),
            elapsed_ms: None,
        });
        self.pending_tool_idx = Some(self.messages.len() - 1);
        self.scroll_offset = 0;
    }

    pub fn tool_end(&mut self, name: &str, ok: bool, detail: &str) {
        let tool_ms = self.tool_started_at.take().map(|t| t.elapsed().as_millis() as u64);
        let line = if ok {
            format!("{name}  ·  {detail}")
        } else {
            format!("{name} failed  ·  {detail}")
        };
        if let Some(idx) = self.pending_tool_idx.take() {
            if let Some(msg) = self.messages.get_mut(idx) {
                msg.content = line;
                msg.elapsed_ms = tool_ms;
            }
        } else {
            self.messages.push(ChatMessage {
                role: MessageRole::Tool,
                content: line,
                elapsed_ms: tool_ms,
            });
            self.scroll_offset = 0;
        }
        self.split_agent_bubble();
    }

    fn seal_turn_timing(&mut self) -> Option<u64> {
        let ms = self.agent_started_at.take().map(|t| t.elapsed().as_millis() as u64);
        self.tool_started_at = None;
        if let Some(ms) = ms {
            self.last_turn_ms = Some(ms);
            // Stamp the most recent agent bubble that still has no timing.
            if let Some(idx) = self
                .messages
                .iter()
                .rposition(|m| m.role == MessageRole::Agent && m.elapsed_ms.is_none())
            {
                if let Some(msg) = self.messages.get_mut(idx) {
                    msg.elapsed_ms = Some(ms);
                }
            }
        }
        ms
    }

    pub fn finish_agent_stream(&mut self, cancelled: bool) {
        self.deny_pending_permission();
        self.agent_busy = false;
        self.connection = if crate::ai::OpenAiProvider::api_key_present() {
            ConnectionStatus::Connected
        } else {
            ConnectionStatus::Disconnected
        };

        if let Some(idx) = self.streaming_idx {
            let empty = self
                .messages
                .get(idx)
                .map(|m| m.role == MessageRole::Agent && m.content.is_empty())
                .unwrap_or(false);
            if empty {
                self.messages.remove(idx);
            }
        }

        let ms = self.seal_turn_timing();
        let timing = ms.map(|m| format!(" · {}", format_elapsed(m))).unwrap_or_default();

        if cancelled {
            self.push_system(format!("cancelled{timing}"));
            self.set_notice(format!("cancelled{timing}  ·  esc / ctrl+c stops the agent"));
        } else {
            self.set_notice(format!("done{timing}"));
        }
        self.streaming_idx = None;
        self.thinking_idx = None;
        self.pending_tool_idx = None;
    }

    pub fn fail_agent_stream(&mut self, message: impl Into<String>) {
        self.deny_pending_permission();
        let message = message.into();
        if let Some(idx) = self.streaming_idx {
            let empty = self
                .messages
                .get(idx)
                .map(|m| m.content.is_empty())
                .unwrap_or(false);
            if empty {
                self.messages.remove(idx);
            }
        }
        let ms = self.seal_turn_timing();
        let timing = ms.map(|m| format!(" · {}", format_elapsed(m))).unwrap_or_default();
        self.streaming_idx = None;
        self.thinking_idx = None;
        self.pending_tool_idx = None;
        self.agent_busy = false;
        self.connection = if crate::ai::OpenAiProvider::api_key_present() {
            ConnectionStatus::Connected
        } else {
            ConnectionStatus::Disconnected
        };
        self.push_system(format!("error{timing} — {message}"));
        self.set_notice(format!("failed{timing}"));
    }


    pub fn on_key(&mut self, key: KeyEvent) -> KeyAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);


        if self.pending_permission.is_some() {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    self.answer_permission(true);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.answer_permission(false);
                }
                KeyCode::PageUp => {
                    self.scroll_offset = self.scroll_offset.saturating_add(5);
                }
                KeyCode::PageDown => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(5);
                }
                _ => {}
            }
            return KeyAction::Continue;
        }

        if self.agent_busy {
            if (ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')))
                || key.code == KeyCode::Esc
            {
                return KeyAction::CancelAgent;
            }
            match key.code {
                KeyCode::PageUp => {
                    self.scroll_offset = self.scroll_offset.saturating_add(5);
                }
                KeyCode::PageDown => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(5);
                }
                KeyCode::F(1) => self.show_help = !self.show_help,
                _ => {}
            }
            return KeyAction::Continue;
        }

        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            return KeyAction::Quit;
        }
        if ctrl && matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q')) {
            return KeyAction::Quit;
        }

        if self.show_help {
            match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?') | KeyCode::F(1) => {
                    self.show_help = false;
                }
                KeyCode::Char('q') | KeyCode::Char('Q') => {
                    self.show_help = false;
                }
                _ => {}
            }
            return KeyAction::Continue;
        }

        if matches!(key.code, KeyCode::F(1)) {
            self.show_help = true;
            return KeyAction::Continue;
        }
        if key.code == KeyCode::Char('?') && self.input.is_empty() {
            self.show_help = true;
            return KeyAction::Continue;
        }

        if key.code == KeyCode::Esc {
            if !self.input.is_empty() || self.history_index.is_some() {
                self.input.clear();
                self.history_index = None;
                self.history_draft.clear();
            }
            return KeyAction::Continue;
        }

        if ctrl && matches!(key.code, KeyCode::Char('l') | KeyCode::Char('L')) {
            self.clear_chat();
            return KeyAction::Continue;
        }

        match key.code {
            KeyCode::PageUp => {
                self.scroll_offset = self.scroll_offset.saturating_add(5);
                return KeyAction::Continue;
            }
            KeyCode::PageDown => {
                self.scroll_offset = self.scroll_offset.saturating_sub(5);
                return KeyAction::Continue;
            }
            KeyCode::Up if ctrl => {
                self.scroll_offset = self.scroll_offset.saturating_add(1);
                return KeyAction::Continue;
            }
            KeyCode::Down if ctrl => {
                self.scroll_offset = self.scroll_offset.saturating_sub(1);
                return KeyAction::Continue;
            }
            _ => {}
        }

        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        // Multi-line textarea: Shift/Alt+Enter or Ctrl+J insert a newline.
        // Plain Enter (and Ctrl+Enter) send.
        if matches!(key.code, KeyCode::Enter) {
            if shift || alt {
                self.input.insert_newline();
                return KeyAction::Continue;
            }
            return self.submit();
        }
        if ctrl && matches!(key.code, KeyCode::Char('j') | KeyCode::Char('J')) {
            self.input.insert_newline();
            return KeyAction::Continue;
        }

        // ↑/↓ move within the textarea; only reach prompt history at the edges.
        if key.code == KeyCode::Up && !ctrl {
            if self.input.cursor_on_first_line() {
                self.history_prev();
            } else {
                let _ = self.input.move_up();
            }
            return KeyAction::Continue;
        }
        if key.code == KeyCode::Down && !ctrl {
            if self.input.cursor_on_last_line() {
                self.history_next();
            } else {
                let _ = self.input.move_down();
            }
            return KeyAction::Continue;
        }

        let _ = self.input.handle_key(key);
        KeyAction::Continue
    }

    fn clear_chat(&mut self) {
        if self.agent_busy {
            return;
        }
        self.messages.clear();
        self.scroll_offset = 0;
        self.last_turn_ms = None;
        self.push_system("chat cleared — ready when you are");
        self.set_notice("cleared");
    }

    fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        match self.history_index {
            None => {
                self.history_draft = self.input.as_string();
                let idx = self.history.len() - 1;
                self.history_index = Some(idx);
                self.input.set(&self.history[idx]);
            }
            Some(0) => {}
            Some(i) => {
                let idx = i - 1;
                self.history_index = Some(idx);
                self.input.set(&self.history[idx]);
            }
        }
    }

    fn history_next(&mut self) {
        let Some(i) = self.history_index else {
            return;
        };
        if i + 1 >= self.history.len() {
            self.history_index = None;
            self.input.set(&self.history_draft);
            self.history_draft.clear();
        } else {
            let idx = i + 1;
            self.history_index = Some(idx);
            self.input.set(&self.history[idx]);
        }
    }

    fn submit(&mut self) -> KeyAction {
        let raw = self.input.as_string();
        if raw.trim().is_empty() {
            return KeyAction::Continue;
        }
        // Keep internal newlines / indent; drop trailing blank lines only.
        let content = raw.trim_end().to_string();

        self.history.push(content.clone());
        self.history_index = None;
        self.history_draft.clear();
        self.input.clear();
        self.scroll_offset = 0;
        self.notice = None;

        // Slash commands only on a single-line prompt.
        if !content.contains('\n') {
            if let Some(cmd) = Command::parse(content.trim()) {
                return self.run_command(cmd);
            }
        }

        self.messages.push(ChatMessage {
            role: MessageRole::User,
            content,
            elapsed_ms: None,
        });
        KeyAction::PromptAgent
    }

    fn run_command(&mut self, cmd: Command) -> KeyAction {
        match cmd {
            Command::Help => {
                self.show_help = true;
                KeyAction::Continue
            }
            Command::Clear => {
                self.clear_chat();
                KeyAction::Continue
            }
            Command::Quit => KeyAction::Quit,
            Command::Status => {
                let secs = self.uptime().as_secs();
                let key = if crate::ai::OpenAiProvider::api_key_present() {
                    "set"
                } else {
                    "missing"
                };
                let msg = format!(
                    "Natasha — model={}  key={}  messages={}  history={}  uptime={}s  busy={}  ·  {}  ·  {}",
                    self.model,
                    key,
                    self.messages.len(),
                    self.history.len(),
                    secs,
                    self.agent_busy,
                    crate::workspace::status_line(),
                    crate::platform::status_line(),
                );
                self.push_system(msg);
                KeyAction::Continue
            }
            Command::History => {
                if self.history.is_empty() {
                    self.push_system("history — empty");
                } else {
                    let listing = self
                        .history
                        .iter()
                        .rev()
                        .take(10)
                        .enumerate()
                        .map(|(i, s)| format!("{}. {s}", i + 1))
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    self.push_system(format!("history — {listing}"));
                }
                KeyAction::Continue
            }
            Command::Tools => {
                if self.tool_names.is_empty() {
                    self.push_system("tools — none registered");
                } else {
                    self.push_system(format!("tools — {}", self.tool_names.join(", ")));
                }
                KeyAction::Continue
            }
            Command::Mcp { args } => KeyAction::Mcp { args },
            Command::Acp => {
                self.push_system(crate::protocol::acp::status());
                KeyAction::Continue
            }
            Command::Workspace => {
                self.push_system(crate::workspace::status_line());
                KeyAction::Continue
            }
            Command::Tasks => KeyAction::ShowTasks,
            Command::Sessions => match crate::session::list() {
                Ok(ids) if ids.is_empty() => {
                    self.push_system("sessions — none (use /save)");
                    KeyAction::Continue
                }
                Ok(ids) => {
                    self.push_system(format!("sessions — {}", ids.join(", ")));
                    KeyAction::Continue
                }
                Err(err) => {
                    self.push_system(format!("sessions — {err}"));
                    KeyAction::Continue
                }
            },
            Command::Save { id } => {
                let id = id.unwrap_or_else(crate::session::new_id);
                let snap = crate::session::SessionSnapshot {
                    id: id.clone(),
                    model: self.model.clone(),
                    created_at: chrono_like_now(),
                    messages: self
                        .messages
                        .iter()
                        .map(|m| crate::session::SavedMessage {
                            role: match m.role {
                                MessageRole::User => "user".into(),
                                MessageRole::Agent => "agent".into(),
                                MessageRole::System => "system".into(),
                                MessageRole::Tool => "tool".into(),
                                MessageRole::Thinking => "thinking".into(),
                            },
                            content: m.content.clone(),
                        })
                        .collect(),
                };
                match crate::session::save(&snap) {
                    Ok(path) => {
                        self.push_system(format!("saved session `{id}` → {}", path.display()));
                    }
                    Err(err) => self.push_system(format!("save failed: {err}")),
                }
                KeyAction::Continue
            }
            Command::Load { id } => {
                match crate::session::load(&id) {
                    Ok(snap) => {
                        self.messages = snap
                            .messages
                            .into_iter()
                            .map(|m| ChatMessage {
                                role: match m.role.as_str() {
                                    "user" => MessageRole::User,
                                    "agent" => MessageRole::Agent,
                                    "tool" => MessageRole::Tool,
                                    "thinking" => MessageRole::Thinking,
                                    _ => MessageRole::System,
                                },
                                content: m.content,
                                elapsed_ms: None,
                            })
                            .collect();
                        self.scroll_offset = 0;
                        self.push_system(format!("loaded session `{id}` (model {})", snap.model));
                    }
                    Err(err) => self.push_system(format!("load failed: {err}")),
                }
                KeyAction::Continue
            }
            Command::Unknown { name } => {
                self.push_system(format!("unknown command /{name} — try /help"));
                KeyAction::Continue
            }
        }
    }
}

fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn format_elapsed(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 10_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else if ms < 60_000 {
        format!("{}s", (ms + 500) / 1000)
    } else {
        let secs = ms / 1000;
        format!("{}m{:02}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn test_state() -> AppState {
        AppState::from_config(
            &Config {
                model: "gpt-4o".into(),
                api_key_present: true,
            },
            vec!["echo".into()],
        )
    }

    #[test]
    fn enter_requests_agent() {
        let mut state = test_state();
        state.input.set("hello");
        assert_eq!(
            state.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            KeyAction::PromptAgent
        );
        assert!(state
            .messages
            .iter()
            .any(|m| m.role == MessageRole::User && m.content == "hello"));
    }

    #[test]
    fn slash_quit_requests_exit() {
        let mut state = test_state();
        state.input.set("/quit");
        assert_eq!(
            state.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            KeyAction::Quit
        );
    }

    #[test]
    fn streaming_ctrl_c_cancels() {
        let mut state = test_state();
        state.begin_agent_stream();
        assert_eq!(
            state.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            KeyAction::CancelAgent
        );
    }

    #[test]
    fn streaming_typing_does_not_cancel() {
        let mut state = test_state();
        state.begin_agent_stream();
        assert_eq!(
            state.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
            KeyAction::Continue
        );
        assert_eq!(
            state.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            KeyAction::CancelAgent
        );
    }

    #[test]
    fn deltas_append_to_agent_bubble() {
        let mut state = test_state();
        state.begin_agent_stream();
        state.append_agent_delta("Hi");
        state.append_agent_delta(" there");
        let agent = state
            .messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Agent)
            .unwrap();
        assert_eq!(agent.content, "Hi there");
    }

    #[test]
    fn history_excludes_current_prompt() {
        let mut state = test_state();
        state.messages.push(ChatMessage {
            role: MessageRole::User,
            content: "first".into(),
            elapsed_ms: None,
        });
        state.messages.push(ChatMessage {
            role: MessageRole::Agent,
            content: "answer".into(),
            elapsed_ms: None,
        });
        state.messages.push(ChatMessage {
            role: MessageRole::User,
            content: "second".into(),
            elapsed_ms: None,
        });
        state.begin_agent_stream();
        let hist = state.chat_history_for_llm();
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].content, "first");
        assert_eq!(hist[1].content, "answer");
    }
}
