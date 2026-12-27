use tokio::sync::oneshot;

#[derive(Debug)]
pub enum AgentEvent {

    ThinkingDelta(String),

    TextDelta(String),

    ToolStart { name: String },

    PermissionAsk {
        tool: String,
        detail: String,
        reply: oneshot::Sender<bool>,
    },

    ToolEnd {
        name: String,
        ok: bool,
        summary: String,
    },

    Done,

    Cancelled,

    Error(String),
}
