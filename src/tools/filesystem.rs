use std::fs;
use std::io::Read;
use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;

use super::paths::{display_path, resolve_path};
use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};

const DEFAULT_READ_MAX: usize = 64 * 1024;
const HARD_READ_MAX: usize = 512 * 1024;
const HARD_WRITE_MAX: usize = 512 * 1024;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(ReadFile));
    registry.register(Arc::new(ListDir));
    registry.register(Arc::new(WriteFile));
    registry.register(Arc::new(MkDir));
}

fn require_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing string field `{key}`")))
}

fn optional_usize(args: &Value, key: &str) -> Result<Option<usize>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(|n| Some(n as usize)).ok_or_else(|| {
            ToolError::InvalidArgs(format!("`{key}` must be a non-negative integer"))
        }),
    }
}

fn optional_bool(args: &Value, key: &str) -> Result<bool, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| ToolError::InvalidArgs(format!("`{key}` must be a boolean"))),
    }
}

struct ReadFile;

impl ToolInvoke for ReadFile {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "read_file".into(),
            description: "Read a UTF-8 text file (size-capped). Prefer this over list_dir when explaining \
code — open README, manifests, and entry modules for real understanding.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "File path (relative to cwd or absolute)"
                    },
                    "max_bytes": {
                        "type": "integer",
                        "description": "Max bytes to read (default 65536, hard max 524288)"
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = require_string(&args, "path")?;
            let max = optional_usize(&args, "max_bytes")?
                .unwrap_or(DEFAULT_READ_MAX)
                .clamp(1, HARD_READ_MAX);
            let path = resolve_path(path_str)?;

            tokio::task::spawn_blocking(move || read_file_inner(&path, max))
                .await
                .map_err(|e| ToolError::msg(format!("read_file join: {e}")))?
        }
        .boxed()
    }
}

fn read_file_inner(path: &std::path::Path, max: usize) -> Result<String, ToolError> {
    let meta =
        fs::metadata(path).map_err(|e| ToolError::msg(format!("{}: {e}", display_path(path))))?;
    if !meta.is_file() {
        return Err(ToolError::msg(format!(
            "{} is not a regular file",
            display_path(path)
        )));
    }
    if meta.len() > max as u64 {
        return Err(ToolError::msg(format!(
            "{} is {} bytes — exceeds max_bytes={max}",
            display_path(path),
            meta.len()
        )));
    }

    let mut file =
        fs::File::open(path).map_err(|e| ToolError::msg(format!("{}: {e}", display_path(path))))?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.read_to_end(&mut buf)
        .map_err(|e| ToolError::msg(format!("read {}: {e}", display_path(path))))?;

    match String::from_utf8(buf) {
        Ok(text) => Ok(text),
        Err(err) => {
            let lossy = String::from_utf8_lossy(err.as_bytes());
            Ok(format!(
                "[warning: file is not valid UTF-8; showing lossy decode]\n{lossy}"
            ))
        }
    }
}

struct ListDir;

impl ToolInvoke for ListDir {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "list_dir".into(),
            description: "List directory entries (name + type). Use only for navigation — a tree is not \
a project explanation; follow with project_overview / read_file / code_search.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Directory path (default: cwd)"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = match args.get("path").and_then(|v| v.as_str()) {
                Some(p) if !p.trim().is_empty() => p,
                _ => ".",
            };
            let path = resolve_path(path_str)?;
            tokio::task::spawn_blocking(move || list_dir_inner(&path))
                .await
                .map_err(|e| ToolError::msg(format!("list_dir join: {e}")))?
        }
        .boxed()
    }
}

fn list_dir_inner(path: &std::path::Path) -> Result<String, ToolError> {
    let meta =
        fs::metadata(path).map_err(|e| ToolError::msg(format!("{}: {e}", display_path(path))))?;
    if !meta.is_dir() {
        return Err(ToolError::msg(format!(
            "{} is not a directory",
            display_path(path)
        )));
    }

    let mut entries: Vec<(String, &'static str)> = Vec::new();
    let rd =
        fs::read_dir(path).map_err(|e| ToolError::msg(format!("{}: {e}", display_path(path))))?;
    for entry in rd {
        let entry = entry.map_err(|e| ToolError::msg(format!("readdir: {e}")))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = match entry.file_type() {
            Ok(t) if t.is_dir() => "dir",
            Ok(t) if t.is_file() => "file",
            Ok(t) if t.is_symlink() => "link",
            _ => "other",
        };
        entries.push((name, kind));
    }
    entries.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    if entries.is_empty() {
        return Ok(format!("{}  (empty)", display_path(path)));
    }

    let mut out = format!("{}  ({} entries)\n", display_path(path), entries.len());
    for (name, kind) in entries.into_iter().take(500) {
        out.push_str(kind);
        out.push('\t');
        out.push_str(&name);
        out.push('\n');
    }
    Ok(out)
}

struct WriteFile;

impl ToolInvoke for WriteFile {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "write_file".into(),
            description: "Create or overwrite a UTF-8 text file (requires confirmation).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "File path (relative to cwd or absolute)"
                    },
                    "content": {
                        "type": "string",
                        "description": "Full file contents to write"
                    },
                    "create_dirs": {
                        "type": "boolean",
                        "description": "Create parent directories if missing (default false)"
                    }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = require_string(&args, "path")?.to_string();
            let content = require_string(&args, "content")?.to_string();
            let create_dirs = optional_bool(&args, "create_dirs")?;
            if content.len() > HARD_WRITE_MAX {
                return Err(ToolError::InvalidArgs(format!(
                    "content exceeds {HARD_WRITE_MAX} bytes"
                )));
            }
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || write_file_inner(&path, &content, create_dirs))
                .await
                .map_err(|e| ToolError::msg(format!("write_file join: {e}")))?
        }
        .boxed()
    }
}

fn write_file_inner(
    path: &std::path::Path,
    content: &str,
    create_dirs: bool,
) -> Result<String, ToolError> {
    if create_dirs {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    ToolError::msg(format!("create_dirs {}: {e}", display_path(parent)))
                })?;
            }
        }
    }

    fs::write(path, content.as_bytes())
        .map_err(|e| ToolError::msg(format!("write {}: {e}", display_path(path))))?;

    Ok(format!(
        "wrote {} bytes to {}",
        content.len(),
        display_path(path)
    ))
}

struct MkDir;

impl ToolInvoke for MkDir {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "mkdir".into(),
            description: "Create a directory (and parents). Requires confirmation.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Directory path to create"
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = require_string(&args, "path")?.to_string();
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || {
                fs::create_dir_all(&path)
                    .map_err(|e| ToolError::msg(format!("mkdir {}: {e}", display_path(&path))))?;
                Ok(format!("created {}", display_path(&path)))
            })
            .await
            .map_err(|e| ToolError::msg(format!("mkdir join: {e}")))?
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ai-agent-fs-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn read_write_roundtrip() {
        let dir = temp_dir();
        let path = dir.join("hello.txt");
        let path_str = path.to_string_lossy().to_string();

        let write = WriteFile;
        let out = write
            .execute(serde_json::json!({
                "path": path_str,
                "content": "hello phase 5"
            }))
            .await
            .unwrap();
        assert!(out.contains("wrote"));

        let read = ReadFile;
        let text = read
            .execute(serde_json::json!({ "path": path_str }))
            .await
            .unwrap();
        assert_eq!(text, "hello phase 5");

        let _ = fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn list_dir_shows_entries() {
        let dir = temp_dir();
        fs::write(dir.join("a.txt"), b"x").unwrap();
        let list = ListDir;
        let out = list
            .execute(serde_json::json!({ "path": dir.to_string_lossy() }))
            .await
            .unwrap();
        assert!(out.contains("a.txt"));
        let _ = fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn read_file_requires_path() {
        let err = ReadFile.execute(serde_json::json!({})).await.unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }
}
