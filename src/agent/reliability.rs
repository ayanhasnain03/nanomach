use std::time::Duration;

use futures::Future;
use tokio::time::timeout;

use crate::tools::ToolError;

pub const DEFAULT_TOOL_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn with_tool_timeout<F, T>(fut: F) -> Result<T, ToolError>
where
    F: Future<Output = Result<T, ToolError>>,
{
    with_timeout(DEFAULT_TOOL_TIMEOUT, fut).await
}

pub async fn with_timeout<F, T>(budget: Duration, fut: F) -> Result<T, ToolError>
where
    F: Future<Output = Result<T, ToolError>>,
{
    match timeout(budget, fut).await {
        Ok(inner) => inner,
        Err(_) => Err(ToolError::msg(format!(
            "tool timed out after {}s",
            budget.as_secs().max(1)
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn timeout_fires() {
        let err = with_timeout(Duration::from_millis(50), async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok::<_, ToolError>(())
        })
        .await
        .unwrap_err();
        assert!(err.to_string().contains("timed out"));
    }
}
