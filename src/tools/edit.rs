use std::fs;
use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;

use super::paths::{display_path, resolve_path};
use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};

const HARD_WRITE_MAX: usize = 512 * 1024;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(StrReplace));
    registry.register(Arc::new(InsertLines));
    registry.register(Arc::new(DeleteLines));
}

fn require_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing string field `{key}`")))
}

fn require_u64(args: &Value, key: &str) -> Result<u64, ToolError> {
    args.get(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing integer field `{key}`")))
}

fn optional_bool(args: &Value, key: &str) -> Result<bool, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| ToolError::InvalidArgs(format!("`{key}` must be a boolean"))),
    }
}

struct StrReplace;

impl ToolInvoke for StrReplace {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "str_replace".into(),
            description: "Replace an exact unique substring in a file (fails if 0 or >1 matches)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old_string": { "type": "string" },
                    "new_string": { "type": "string" },
                    "replace_all": {
                        "type": "boolean",
                        "description": "Replace every occurrence (default false)"
                    }
                },
                "required": ["path", "old_string", "new_string"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = require_string(&args, "path")?.to_string();
            let old = require_string(&args, "old_string")?.to_string();
            let new = require_string(&args, "new_string")?.to_string();
            let replace_all = optional_bool(&args, "replace_all")?;
            if old.is_empty() {
                return Err(ToolError::InvalidArgs("old_string must not be empty".into()));
            }
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || str_replace_inner(&path, &old, &new, replace_all))
                .await
                .map_err(|e| ToolError::msg(format!("str_replace join: {e}")))?
        }
        .boxed()
    }
}

fn str_replace_inner(
    path: &std::path::Path,
    old: &str,
    new: &str,
    replace_all: bool,
) -> Result<String, ToolError> {
    let content = fs::read_to_string(path)
        .map_err(|e| ToolError::msg(format!("read {}: {e}", display_path(path))))?;
    let count = content.matches(old).count();
    if count == 0 {
        return Err(ToolError::msg(format!(
            "old_string not found in {}",
            display_path(path)
        )));
    }
    if !replace_all && count > 1 {
        return Err(ToolError::msg(format!(
            "old_string matched {count} times in {} — set replace_all=true or make it unique",
            display_path(path)
        )));
    }

    // Single unique replace → OptimizedEngine atomic Safe write (sidecar undo).
    if !replace_all {
        use kloudcode_bench::EditOp;
        use crate::tools::optimal::engine;

        let updated_len = content.len() - old.len() + new.len();
        if updated_len > HARD_WRITE_MAX {
            return Err(ToolError::msg(format!(
                "result would exceed {HARD_WRITE_MAX} bytes"
            )));
        }
        let ops = [EditOp {
            path: path.to_path_buf(),
            find: old.to_string(),
            replace: new.to_string(),
            expected_hash: None,
        }];
        let results = engine::apply_edits(&ops)?;
        let res = results
            .into_iter()
            .next()
            .ok_or_else(|| ToolError::msg("edit engine returned no result"))?;
        if !res.success {
            return Err(ToolError::msg(format!(
                "str_replace failed on {}: {}",
                display_path(path),
                res.message
            )));
        }
        return Ok(format!(
            "updated {} (1 replacement, optimized)",
            display_path(path)
        ));
    }

    let updated = content.replace(old, new);
    if updated.len() > HARD_WRITE_MAX {
        return Err(ToolError::msg(format!(
            "result would exceed {HARD_WRITE_MAX} bytes"
        )));
    }
    fs::write(path, &updated)
        .map_err(|e| ToolError::msg(format!("write {}: {e}", display_path(path))))?;
    Ok(format!(
        "updated {} ({count} replacements)",
        display_path(path)
    ))
}

struct InsertLines;

impl ToolInvoke for InsertLines {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "insert_lines".into(),
            description: "Insert text before a 1-based line number (line 1 = top of file).".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "description": "1-based insert-before line" },
                    "content": { "type": "string" }
                },
                "required": ["path", "line", "content"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = require_string(&args, "path")?.to_string();
            let line = require_u64(&args, "line")?;
            let content = require_string(&args, "content")?.to_string();
            if line == 0 {
                return Err(ToolError::InvalidArgs("line must be >= 1".into()));
            }
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || insert_lines_inner(&path, line as usize, &content))
                .await
                .map_err(|e| ToolError::msg(format!("insert_lines join: {e}")))?
        }
        .boxed()
    }
}

fn insert_lines_inner(
    path: &std::path::Path,
    line: usize,
    content: &str,
) -> Result<String, ToolError> {
    let existing = fs::read_to_string(path)
        .map_err(|e| ToolError::msg(format!("read {}: {e}", display_path(path))))?;
    let mut lines: Vec<&str> = existing.lines().collect();
    let idx = (line - 1).min(lines.len());
    let insert = content.trim_end_matches('\n');
    let chunk: Vec<&str> = if insert.is_empty() {
        vec![""]
    } else {
        insert.lines().collect()
    };
    lines.splice(idx..idx, chunk.iter().copied());
    let mut out = lines.join("\n");
    if existing.ends_with('\n') || !out.is_empty() {
        out.push('\n');
    }
    if out.len() > HARD_WRITE_MAX {
        return Err(ToolError::msg(format!(
            "result would exceed {HARD_WRITE_MAX} bytes"
        )));
    }
    fs::write(path, &out).map_err(|e| ToolError::msg(format!("write {}: {e}", display_path(path))))?;
    Ok(format!(
        "inserted {} line(s) at line {line} in {}",
        chunk.len(),
        display_path(path)
    ))
}

struct DeleteLines;

impl ToolInvoke for DeleteLines {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "delete_lines".into(),
            description: "Delete an inclusive 1-based line range from a file.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "start_line": { "type": "integer" },
                    "end_line": { "type": "integer" }
                },
                "required": ["path", "start_line", "end_line"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Ask,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = require_string(&args, "path")?.to_string();
            let start = require_u64(&args, "start_line")? as usize;
            let end = require_u64(&args, "end_line")? as usize;
            if start == 0 || end == 0 || end < start {
                return Err(ToolError::InvalidArgs(
                    "need 1-based start_line <= end_line".into(),
                ));
            }
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || delete_lines_inner(&path, start, end))
                .await
                .map_err(|e| ToolError::msg(format!("delete_lines join: {e}")))?
        }
        .boxed()
    }
}

fn delete_lines_inner(
    path: &std::path::Path,
    start: usize,
    end: usize,
) -> Result<String, ToolError> {
    let existing = fs::read_to_string(path)
        .map_err(|e| ToolError::msg(format!("read {}: {e}", display_path(path))))?;
    let lines: Vec<&str> = existing.lines().collect();
    if start > lines.len() {
        return Err(ToolError::msg(format!(
            "start_line {start} past end of file ({} lines)",
            lines.len()
        )));
    }
    let end = end.min(lines.len());
    let mut kept = Vec::with_capacity(lines.len());
    kept.extend_from_slice(&lines[..start - 1]);
    kept.extend_from_slice(&lines[end..]);
    let mut out = kept.join("\n");
    if existing.ends_with('\n') && !out.is_empty() {
        out.push('\n');
    }
    fs::write(path, &out).map_err(|e| ToolError::msg(format!("write {}: {e}", display_path(path))))?;
    Ok(format!(
        "deleted lines {start}-{end} ({} line(s)) in {}",
        end + 1 - start,
        display_path(path)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(body: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ai-agent-edit-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.txt");
        fs::write(&path, body).unwrap();
        path
    }

    #[tokio::test]
    async fn str_replace_once() {
        let path = temp_file("hello world\n");
        let out = StrReplace
            .execute(serde_json::json!({
                "path": path.to_string_lossy(),
                "old_string": "world",
                "new_string": "rust"
            }))
            .await
            .unwrap();
        assert!(out.contains("updated"), "{out}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello rust\n");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn str_replace_rejects_ambiguous() {
        let path = temp_file("aa aa\n");
        let err = StrReplace
            .execute(serde_json::json!({
                "path": path.to_string_lossy(),
                "old_string": "aa",
                "new_string": "b"
            }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("matched"), "{err}");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
