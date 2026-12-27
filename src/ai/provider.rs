#[derive(Debug, Clone)]
pub struct ChatTurn {
    pub role: TurnRole,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum LlmChunk {
    Delta(String),
    Done,
    Cancelled,
}

#[allow(dead_code)]
pub trait LlmProvider: Send + Sync {
    fn stream_response(
        &self,
        prompt: String,
        history: Vec<ChatTurn>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> futures::stream::BoxStream<'static, Result<LlmChunk, String>>;
}
