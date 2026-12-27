use crossterm::event::KeyEvent;
use tokio::sync::oneshot;

#[derive(Debug)]
pub enum AppEvent {

    Tick,

    Resize { width: u16, height: u16 },

    Key(KeyEvent),

    Scroll { delta: i16 },

    AgentDelta { text: String },

    AgentThinking { text: String },

    AgentTool {
        name: String,
        ok: Option<bool>,
        detail: String,
    },

    PermissionAsk {
        tool: String,
        detail: String,
        reply: oneshot::Sender<bool>,
    },

    AgentDone,

    AgentCancelled,

    AgentError { message: String },

    Interrupt,

    HumanMouse,

    SystemNotice { text: String },

    ToolsChanged { names: Vec<String> },

    Quit,
}
