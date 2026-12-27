use std::process::Stdio;
use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;
use tokio::process::Command;

use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};
use crate::workspace;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(GitStatus));
    registry.register(Arc::new(GitDiff));
    registry.register(Arc::new(GitLog));
    registry.register(Arc::new(GitCommit));
}

fn require_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing string field `{key}`")))
}

async fn git(args: &[&str]) -> Result<String, ToolError> {
    let cwd = workspace::root();
    let output = Command::new("git")
        .args(args)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| ToolError::msg(format!("git spawn failed: {e}")))?;

    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr);
    if !err.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(err.trim());
    }
    if !output.status.success() {
        return Err(ToolError::msg(format!(
            "git {} failed ({}): {}",
            args.first().unwrap_or(&""),
            output.status,
            text.trim()
        )));
    }
    if text.trim().is_empty() {
        Ok("(empty)".into())
    } else {
        Ok(text)
    }
}

struct GitStatus;

impl ToolInvoke for GitStatus {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "git_status".into(),
            description: "Show git status --short in the workspace.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, _args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move { git(&["status", "--short", "--branch"]).await }.boxed()
    }
}

struct GitDiff;

impl ToolInvoke for GitDiff {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "git_diff".into(),
            description: "Show git diff (optionally staged).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "staged": {
                        "type": "boolean",
                        "description": "If true, show --cached diff"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let staged = args
                .get("staged")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if staged {
                git(&["diff", "--cached"]).await
            } else {
                git(&["diff"]).await
            }
        }
        .boxed()
    }
}

struct GitLog;

impl ToolInvoke for GitLog {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "git_log".into(),
            description: "Show recent commits (oneline).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "description": "Max commits (default 10)"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10)
                .clamp(1, 50);
            let n = limit.to_string();
            git(&["log", "-n", &n, "--oneline"]).await
        }
        .boxed()
    }
}

struct GitCommit;

impl ToolInvoke for GitCommit {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "git_commit".into(),
            description: "Stage all tracked changes and create a commit with the given message."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" }
                },
                "required": ["message"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let message = require_string(&args, "message")?.trim().to_string();
            if message.is_empty() {
                return Err(ToolError::InvalidArgs("message must not be empty".into()));
            }
            git(&["add", "-u"]).await?;
            git(&["commit", "-m", &message]).await
        }
        .boxed()
    }
}
