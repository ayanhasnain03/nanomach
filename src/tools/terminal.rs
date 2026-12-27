use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;

use super::paths::{display_path, resolve_path};
use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const HARD_TIMEOUT_SECS: u64 = 120;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
const MAX_COMMAND_CHARS: usize = 8_192;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(RunCommand));
}

struct RunCommand;

impl ToolInvoke for RunCommand {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "run_command".into(),
            description: "Run a shell command and return stdout/stderr (requires confirmation)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "Shell command to execute"
                    },
                    "cwd": {
                        "type": "string",
                        "description": "Working directory (default: process cwd)"
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "description": "Timeout in seconds (default 30, max 120)"
                    }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidArgs("missing string field `command`".into()))?
                .trim();
            if command.is_empty() {
                return Err(ToolError::InvalidArgs("command must not be empty".into()));
            }
            if command.chars().count() > MAX_COMMAND_CHARS {
                return Err(ToolError::InvalidArgs("command is too long".into()));
            }
            if command.contains('\0') {
                return Err(ToolError::InvalidArgs("command contains NUL".into()));
            }

            let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
                Some(p) if !p.trim().is_empty() => Some(resolve_path(p)?),
                _ => None,
            };

            let timeout_secs = match args.get("timeout_secs") {
                None | Some(Value::Null) => DEFAULT_TIMEOUT_SECS,
                Some(v) => {
                    let n = v.as_u64().ok_or_else(|| {
                        ToolError::InvalidArgs(
                            "`timeout_secs` must be a non-negative integer".into(),
                        )
                    })?;
                    n.clamp(1, HARD_TIMEOUT_SECS)
                }
            };

            run_command_inner(command, cwd.as_deref(), timeout_secs).await
        }
        .boxed()
    }
}

async fn run_command_inner(
    command: &str,
    cwd: Option<&std::path::Path>,
    timeout_secs: u64,
) -> Result<String, ToolError> {
    let mut cmd = {
        #[cfg(windows)]
        {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(command);
            c
        }
        #[cfg(not(windows))]
        {
            let mut c = Command::new("sh");
            c.arg("-c").arg(command);
            c
        }
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(dir) = cwd {
        if !dir.is_dir() {
            return Err(ToolError::msg(format!(
                "cwd is not a directory: {}",
                display_path(dir)
            )));
        }
        cmd.current_dir(dir);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| ToolError::msg(format!("spawn failed: {e}")))?;

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout.take() {
            let mut tmp = [0u8; 4096];
            loop {
                match pipe.read(&mut tmp).await {
                    Ok(0) => break,
                    Ok(n) => {
                        if buf.len() < MAX_OUTPUT_BYTES {
                            let room = MAX_OUTPUT_BYTES - buf.len();
                            buf.extend_from_slice(&tmp[..n.min(room)]);
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        buf
    });

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr.take() {
            let mut tmp = [0u8; 4096];
            loop {
                match pipe.read(&mut tmp).await {
                    Ok(0) => break,
                    Ok(n) => {
                        if buf.len() < MAX_OUTPUT_BYTES {
                            let room = MAX_OUTPUT_BYTES - buf.len();
                            buf.extend_from_slice(&tmp[..n.min(room)]);
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        buf
    });

    let wait = timeout(Duration::from_secs(timeout_secs), child.wait());
    let status = match wait.await {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => {
            let _ = child.kill().await;
            return Err(ToolError::msg(format!("wait failed: {e}")));
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(ToolError::msg(format!(
                "command timed out after {timeout_secs}s"
            )));
        }
    };

    let stdout_bytes = stdout_task.await.unwrap_or_default();
    let stderr_bytes = stderr_task.await.unwrap_or_default();

    let code = status.code().unwrap_or(-1);
    let stdout_text = String::from_utf8_lossy(&stdout_bytes);
    let stderr_text = String::from_utf8_lossy(&stderr_bytes);

    let mut out = format!("exit_code={code}\n");
    if !stdout_text.is_empty() {
        out.push_str("--- stdout ---\n");
        out.push_str(&stdout_text);
        if !stdout_text.ends_with('\n') {
            out.push('\n');
        }
    }
    if !stderr_text.is_empty() {
        out.push_str("--- stderr ---\n");
        out.push_str(&stderr_text);
        if !stderr_text.ends_with('\n') {
            out.push('\n');
        }
    }
    if stdout_text.is_empty() && stderr_text.is_empty() {
        out.push_str("(no output)\n");
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn run_echo_command() {
        let tool = RunCommand;
        #[cfg(windows)]
        let command = "echo hello-phase5";
        #[cfg(not(windows))]
        let command = "echo hello-phase5";

        let out = tool
            .execute(serde_json::json!({ "command": command }))
            .await
            .unwrap();
        assert!(out.contains("exit_code=0"));
        assert!(out.to_lowercase().contains("hello-phase5"));
    }

    #[tokio::test]
    async fn rejects_empty_command() {
        let err = RunCommand
            .execute(serde_json::json!({ "command": "  " }))
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }
}
