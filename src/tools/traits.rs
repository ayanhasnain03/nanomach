use futures::future::BoxFuture;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PermissionLevel {

    Safe,

    Ask,

    Dangerous,
}

#[derive(Debug, Clone, thiserror::Error)]
#[allow(dead_code)]
pub enum ToolError {
    #[error("{0}")]
    Message(String),
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    #[error("permission denied: {0}")]
    Denied(String),
}

impl ToolError {
    pub fn msg(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    pub permission: PermissionLevel,
}

pub trait ToolInvoke: Send + Sync {
    fn spec(&self) -> &ToolSpec;

    fn execute(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>>;
}
