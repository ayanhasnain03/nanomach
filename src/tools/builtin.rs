use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;

use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(SessionInfo));
    registry.register(Arc::new(Echo));
}

pub fn register_list_tools(registry: &ToolRegistry) {
    registry.register(Arc::new(ListTools {
        registry: registry.clone(),
    }));
}

struct SessionInfo;

impl ToolInvoke for SessionInfo {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "session_info".into(),
            description: "Return local session metadata: OS, cwd, workspace root, and process info.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, _args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let cwd = std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "(unknown)".into());
            let workspace = crate::workspace::root().display().to_string();
            let os = std::env::consts::OS;
            let arch = std::env::consts::ARCH;
            Ok(format!(
                "os={os}/{arch}\ncwd={cwd}\nworkspace={workspace}\npid={}",
                std::process::id()
            ))
        }
        .boxed()
    }
}

struct ListTools {
    registry: ToolRegistry,
}

impl ToolInvoke for ListTools {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "list_tools".into(),
            description: "List tools available to the agent in this session (includes connected MCP tools).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, _args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        let names = self.registry.names();
        async move {
            if names.is_empty() {
                Ok("(no tools)".into())
            } else {
                Ok(names.join(", "))
            }
        }
        .boxed()
    }
}

struct Echo;

impl ToolInvoke for Echo {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "echo".into(),
            description: "Echo back a short text string (architecture test tool).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {
                        "type": "string",
                        "description": "Text to echo back"
                    }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidArgs("missing string field `text`".into()))?;
            Ok(text.to_string())
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn echo_requires_text() {
        let tool = Echo;
        let err = tool.execute(serde_json::json!({})).await.unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }

    #[tokio::test]
    async fn echo_returns_text() {
        let tool = Echo;
        let out = tool
            .execute(serde_json::json!({"text": "hi"}))
            .await
            .unwrap();
        assert_eq!(out, "hi");
    }
}
