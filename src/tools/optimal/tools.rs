use std::path::PathBuf;
use std::sync::Arc;

use futures::FutureExt;
use serde_json::Value;

use super::engine;
use crate::tools::paths::{display_path, resolve_path};
use crate::tools::registry::ToolRegistry;
use crate::tools::traits::{PermissionLevel, ToolError, ToolInvoke, ToolSpec};

const DEFAULT_MAX: usize = 40;
const HARD_MAX: usize = 200;
const DEFAULT_CONTEXT_TOKENS: usize = 8_000;
const HARD_CONTEXT_TOKENS: usize = 32_000;

pub fn register(registry: &ToolRegistry) {
    registry.register(Arc::new(DiscoverFiles));
    registry.register(Arc::new(FileHash));
    registry.register(Arc::new(WorkspaceIndex));
    registry.register(Arc::new(PrepareContext));
    registry.register(Arc::new(OptimalCacheStats));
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

struct DiscoverFiles;

impl ToolInvoke for DiscoverFiles {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "discover_files".into(),
            description: "Fast git-aware file discovery (parallel, ignore-aware). Optional extension filter."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Root directory (default: workspace)"
                    },
                    "extensions": {
                        "type": "string",
                        "description": "Comma-separated extensions without dots (e.g. rs,ts,py)"
                    },
                    "max_results": {
                        "type": "integer",
                        "description": "Max paths to return (default 40)"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = optional_string(&args, "path").unwrap_or(".");
            let root = resolve_path(path_str)?;
            let max = optional_usize(&args, "max_results", DEFAULT_MAX, HARD_MAX)?;
            let exts: Vec<String> = optional_string(&args, "extensions")
                .map(|s| {
                    s.split(',')
                        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                        .filter(|e| !e.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            tokio::task::spawn_blocking(move || discover_inner(&root, &exts, max))
                .await
                .map_err(|e| ToolError::msg(format!("discover_files join: {e}")))?
        }
        .boxed()
    }
}

fn discover_inner(root: &std::path::Path, exts: &[String], max: usize) -> Result<String, ToolError> {
    let entries = if exts.is_empty() {
        engine::discover(root)?
    } else {
        let refs: Vec<&str> = exts.iter().map(String::as_str).collect();
        engine::discover_filtered(root, &refs)?
    };
    let total = entries.len();
    let shown: Vec<_> = entries.into_iter().take(max).collect();
    if shown.is_empty() {
        return Ok(format!("no files under {}", display_path(root)));
    }
    let mut out = format!(
        "{} file(s) under {} (showing {})\n",
        total,
        display_path(root),
        shown.len()
    );
    for e in shown {
        out.push_str(&format!(
            "{}\t{}B\t{}\n",
            display_path(&e.path),
            e.size,
            if e.is_binary { "bin" } else { "text" }
        ));
    }
    Ok(out)
}

struct FileHash;

impl ToolInvoke for FileHash {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "file_hash".into(),
            description: "Hash files in parallel (blake3 default; sha256 / xxh3 also supported)."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "File or directory to hash"
                    },
                    "algo": {
                        "type": "string",
                        "description": "blake3 | sha256 | xxh3 (default blake3)"
                    },
                    "max_files": {
                        "type": "integer",
                        "description": "Max files when path is a directory (default 40)"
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
            let algo = optional_string(&args, "algo")
                .unwrap_or("blake3")
                .to_string();
            let max = optional_usize(&args, "max_files", DEFAULT_MAX, HARD_MAX)?;
            let path = resolve_path(&path_str)?;
            tokio::task::spawn_blocking(move || hash_inner(&path, &algo, max))
                .await
                .map_err(|e| ToolError::msg(format!("file_hash join: {e}")))?
        }
        .boxed()
    }
}

fn hash_inner(path: &std::path::Path, algo: &str, max: usize) -> Result<String, ToolError> {
    let files: Vec<PathBuf> = if path.is_file() {
        vec![path.to_path_buf()]
    } else {
        engine::discover(path)?
            .into_iter()
            .filter(|e| !e.is_binary)
            .take(max)
            .map(|e| e.path)
            .collect()
    };
    if files.is_empty() {
        return Ok(format!("no hashable files under {}", display_path(path)));
    }
    let results = engine::hash_files(&files, algo)?;
    let mut out = format!("{} hash(es) via {}\n", results.len(), algo);
    for r in results {
        out.push_str(&format!(
            "{}\t{}\t{}B\n",
            r.digest,
            display_path(&r.path),
            r.bytes
        ));
    }
    Ok(out)
}

struct WorkspaceIndex;

impl ToolInvoke for WorkspaceIndex {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "workspace_index".into(),
            description: "Build or load the SQLite WAL code index (symbols + file metadata). Safe local index."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Root to index (default: workspace)"
                    },
                    "mode": {
                        "type": "string",
                        "description": "full | load (default full)"
                    }
                },
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let path_str = optional_string(&args, "path").unwrap_or(".");
            let mode = optional_string(&args, "mode")
                .unwrap_or("full")
                .to_ascii_lowercase();
            let root = resolve_path(path_str)?;
            tokio::task::spawn_blocking(move || index_inner(&root, &mode))
                .await
                .map_err(|e| ToolError::msg(format!("workspace_index join: {e}")))?
        }
        .boxed()
    }
}

fn index_inner(root: &std::path::Path, mode: &str) -> Result<String, ToolError> {
    let db = engine::default_index_db();
    if let Some(parent) = db.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ToolError::msg(format!("create {}: {e}", display_path(parent))))?;
    }
    let stats = match mode {
        "load" => engine::index_load(&db)?,
        "full" => engine::index_full(root, &db)?,
        other => {
            return Err(ToolError::InvalidArgs(format!(
                "mode must be full or load, got `{other}`"
            )));
        }
    };
    Ok(format!(
        "index {} — files={} symbols={} bytes={} incremental={} db={}",
        mode,
        stats.files_indexed,
        stats.symbols,
        stats.bytes_indexed,
        stats.incremental,
        display_path(&db)
    ))
}

struct PrepareContext;

impl ToolInvoke for PrepareContext {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "prepare_context".into(),
            description: "Gather focused files + symbols for a query (trigram search). Use after \
project_overview when digging into a topic; then read_file the listed paths for real content."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "focus": {
                        "type": "string",
                        "description": "Focus query / symbol / topic"
                    },
                    "path": {
                        "type": "string",
                        "description": "Root (default: workspace)"
                    },
                    "max_tokens": {
                        "type": "integer",
                        "description": "Approx token budget (default 8000)"
                    }
                },
                "required": ["focus"],
                "additionalProperties": false
            }),
            permission: PermissionLevel::Safe,
        })
    }

    fn execute(&self, args: Value) -> futures::future::BoxFuture<'_, Result<String, ToolError>> {
        async move {
            let focus = require_string(&args, "focus")?.trim().to_string();
            if focus.is_empty() {
                return Err(ToolError::InvalidArgs("focus must not be empty".into()));
            }
            let path_str = optional_string(&args, "path").unwrap_or(".");
            let root = resolve_path(path_str)?;
            let max_tokens =
                optional_usize(&args, "max_tokens", DEFAULT_CONTEXT_TOKENS, HARD_CONTEXT_TOKENS)?;
            tokio::task::spawn_blocking(move || context_inner(&root, &focus, max_tokens))
                .await
                .map_err(|e| ToolError::msg(format!("prepare_context join: {e}")))?
        }
        .boxed()
    }
}

fn context_inner(
    root: &std::path::Path,
    focus: &str,
    max_tokens: usize,
) -> Result<String, ToolError> {
    let bundle = engine::prepare_context(root, focus, max_tokens)?;
    let mut out = format!(
        "context for `{focus}` — ~{} tokens, {} bytes, {} file(s), {} symbol(s)\n",
        bundle.estimated_tokens,
        bundle.bytes,
        bundle.files.len(),
        bundle.symbols.len()
    );
    out.push_str("files:\n");
    for f in bundle.files.iter().take(40) {
        out.push_str(&format!("  {}\n", display_path(f)));
    }
    if !bundle.symbols.is_empty() {
        out.push_str("symbols:\n");
        for s in bundle.symbols.iter().take(40) {
            out.push_str(&format!("  {s}\n"));
        }
    }
    Ok(out)
}

struct OptimalCacheStats;

impl ToolInvoke for OptimalCacheStats {
    fn spec(&self) -> &ToolSpec {
        use std::sync::OnceLock;
        static SPEC: OnceLock<ToolSpec> = OnceLock::new();
        SPEC.get_or_init(|| ToolSpec {
            name: "optimal_cache_stats".into(),
            description: "Report OptimizedEngine content-cache hit/miss counts for this session."
                .into(),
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
            let (hits, misses) = engine::cache_stats();
            let total = hits + misses;
            let ratio = if total == 0 {
                0.0
            } else {
                hits as f64 / total as f64 * 100.0
            };
            Ok(format!(
                "cache hits={hits} misses={misses} hit_ratio={ratio:.1}%"
            ))
        }
        .boxed()
    }
}
