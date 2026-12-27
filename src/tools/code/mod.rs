mod lang;
mod outline;
mod search;
mod walk;

use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;

use super::paths::{display_path, resolve_path};
use super::registry::ToolRegistry;
use super::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};
use lang::detect_language;
use outline::file_outline;
use search::search_files;
use walk::is_source_file;

const MAX_OUTLINE_BYTES: u64 = 512 * 1024;
const DEFAULT_SEARCH_MAX: usize = 40;
const HARD_SEARCH_MAX: usize = 100;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(CodeOutline));
    registry.register(Arc::new(CodeSymbols));
    registry.register(Arc::new(CodeSearch));
}

fn require_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidArgs(format!("missing string field `{key}`")))
}

fn optional_string<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn optional_usize(
    args: &Value,
    key: &str,
    default: usize,
    hard_max: usize,
) -> Result<usize, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => {
            let n = v.as_u64().ok_or_else(|| {
                ToolError::InvalidArgs(format!("`{key}` must be a non-negative integer"))
            })?;
            Ok((n as usize).clamp(1, hard_max))
        }
    }
}

struct CodeOutline;

impl ToolInvoke for CodeOutline {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "code_outline".into(),
            description: "Tree-sitter outline of definitions in a source file (fn/struct/class/…)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Source file path"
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
            let path_str = require_string(&args, "path")?.to_string();
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || outline_one(&path))
                .await
                .map_err(|e| ToolError::msg(format!("code_outline join: {e}")))?
        }
        .boxed()
    }
}

fn outline_one(path: &std::path::Path) -> Result<String, ToolError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| ToolError::msg(format!("{}: {e}", display_path(path))))?;
    if !meta.is_file() {
        return Err(ToolError::msg(format!(
            "{} is not a file",
            display_path(path)
        )));
    }
    if meta.len() > MAX_OUTLINE_BYTES {
        return Err(ToolError::msg(format!(
            "{} is too large ({} bytes)",
            display_path(path),
            meta.len()
        )));
    }

    let Some(lang) = detect_language(path) else {
        return Err(ToolError::msg(format!(
            "unsupported language for {} (supported: rs, py, js, mjs, cjs, ts, tsx, go)",
            display_path(path)
        )));
    };

    let source = std::fs::read_to_string(path)
        .map_err(|e| ToolError::msg(format!("read {}: {e}", display_path(path))))?;

    let entries = file_outline(&source, lang)?;
    if entries.is_empty() {
        return Ok(format!(
            "{}  ({lang})\n(no definitions found)",
            display_path(path)
        ));
    }

    let mut out = format!(
        "{}  ({lang})  {} symbols\n",
        display_path(path),
        entries.len()
    );
    for e in entries {
        out.push_str(&format!(
            "L{}-{}  {:<12}  {}\n",
            e.start_line, e.end_line, e.kind, e.name
        ));
    }
    Ok(out)
}

struct CodeSymbols;

impl ToolInvoke for CodeSymbols {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "code_symbols".into(),
            description: "Find definitions by name (warm SymbolMap: exact/CI/substring; parses once)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Symbol name or substring to match"
                    },
                    "path": {
                        "type": "string",
                        "description": "File or directory to search (default: cwd)"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Max matches (default 40)"
                    }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            use crate::tools::optimal::engine;

            let query = require_string(&args, "query")?.trim().to_string();
            if query.is_empty() {
                return Err(ToolError::InvalidArgs("query must not be empty".into()));
            }
            let path_str = optional_string(&args, "path").unwrap_or(".");
            let path = resolve_path(path_str)?;
            let max = optional_usize(&args, "max_results", DEFAULT_SEARCH_MAX, HARD_SEARCH_MAX)?;
            // Warm SymbolMap: stay on the async thread (µs path). Cold: blocking parse.
            if engine::symbols_warm() {
                symbols_search(&path, &query, max)
            } else {
                tokio::task::spawn_blocking(move || symbols_search(&path, &query, max))
                    .await
                    .map_err(|e| ToolError::msg(format!("code_symbols join: {e}")))?
            }
        }
        .boxed()
    }
}

fn symbols_search(root: &std::path::Path, query: &str, max: usize) -> Result<String, ToolError> {
    use crate::tools::optimal::engine;

    if root.is_file() && !is_source_file(root) {
        return Err(ToolError::msg(format!(
            "not a supported source file: {}",
            display_path(root)
        )));
    }

    // Single hot path: SymbolMap search. Never reparse just because hits < max.
    let symbols = engine::find_symbols(root, query, max)?;
    if symbols.is_empty() {
        return Ok(format!(
            "no symbols matching `{query}` in {}",
            display_path(root)
        ));
    }

    let mut out = format!(
        "{} symbol(s) matching `{query}` (optimized SymbolMap)\n",
        symbols.len()
    );
    for s in symbols {
        out.push_str(&format!(
            "{}:{}  {}  {}\n",
            display_path(&s.path),
            s.line,
            s.kind,
            s.name
        ));
    }
    Ok(out)
}

struct CodeSearch;

impl ToolInvoke for CodeSearch {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "code_search".into(),
            description: "Fast regex search (OptimizedEngine: trigram candidates + parallel scan)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "Rust regex pattern"
                    },
                    "path": {
                        "type": "string",
                        "description": "File or directory (default: cwd)"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Max matching lines (default 40)"
                    }
                },
                "required": ["pattern"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let pattern = require_string(&args, "pattern")?.to_string();
            if pattern.trim().is_empty() {
                return Err(ToolError::InvalidArgs("pattern must not be empty".into()));
            }
            let path_str = optional_string(&args, "path").unwrap_or(".");
            let path = resolve_path(path_str)?;
            let max = optional_usize(&args, "max_results", DEFAULT_SEARCH_MAX, HARD_SEARCH_MAX)?;
            tokio::task::spawn_blocking(move || search_files(&path, &pattern, max))
                .await
                .map_err(|e| ToolError::msg(format!("code_search join: {e}")))?
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_rs_file(body: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ai-agent-code-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.rs");
        std::fs::write(&path, body).unwrap();
        path
    }

    #[tokio::test]
    async fn outline_finds_rust_fn() {
        let path = temp_rs_file("fn hello_phase6() {}\nstruct Foo;\n");
        let out = CodeOutline
            .execute(serde_json::json!({ "path": path.to_string_lossy() }))
            .await
            .unwrap();
        assert!(out.contains("hello_phase6"), "{out}");
        assert!(out.contains("Foo"), "{out}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn symbols_matches_name() {
        let path = temp_rs_file("fn find_me_please() {}\n");
        let dir = path.parent().unwrap().to_path_buf();
        let out = CodeSymbols
            .execute(serde_json::json!({
                "query": "find_me",
                "path": dir.to_string_lossy()
            }))
            .await
            .unwrap();
        assert!(out.contains("find_me_please"), "{out}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn search_finds_line() {
        let path = temp_rs_file("// unique_token_phase6\nfn x() {}\n");
        let dir = path.parent().unwrap().to_path_buf();
        let out = CodeSearch
            .execute(serde_json::json!({
                "pattern": "unique_token_phase6",
                "path": dir.to_string_lossy()
            }))
            .await
            .unwrap();
        assert!(out.contains("unique_token_phase6"), "{out}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn outline_requires_path() {
        let err = CodeOutline
            .execute(serde_json::json!({}))
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::InvalidArgs(_)));
    }
}
