use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use kloudcode_bench::engines::traits::{Engine, HashAlgo, SearchQuery};
use kloudcode_bench::engines::OptimizedEngine;
use kloudcode_bench::{
    ContextBundle, EditOp, EditResult, FileEntry, HashResult, IndexStats, ResourceLimits,
    SearchMatch, SymbolInfo, WriteMode,
};

use crate::tools::traits::ToolError;
use crate::workspace;

static ENGINE: OnceLock<OptimizedEngine> = OnceLock::new();

/// Shared OptimizedEngine tuned for laptop workloads; Safe writes (sidecar undo).
pub fn shared() -> &'static OptimizedEngine {
    ENGINE.get_or_init(|| {
        let mut limits = ResourceLimits::default();
        limits.write_mode = WriteMode::Safe;
        OptimizedEngine::new(limits)
    })
}

pub fn map_err(err: impl ToString) -> ToolError {
    ToolError::msg(err.to_string())
}

pub fn discover(root: &Path) -> Result<Vec<FileEntry>, ToolError> {
    shared().discover(root).map_err(map_err)
}

pub fn discover_filtered(root: &Path, extensions: &[&str]) -> Result<Vec<FileEntry>, ToolError> {
    shared()
        .discover_filtered(root, extensions)
        .map_err(map_err)
}

pub fn search_regex(root: &Path, pattern: &str) -> Result<Vec<SearchMatch>, ToolError> {
    search_regex_capped(root, pattern, None)
}

pub fn search_exact(root: &Path, pattern: &str) -> Result<Vec<SearchMatch>, ToolError> {
    search_exact_capped(root, pattern, None)
}

pub fn search_regex_capped(
    root: &Path,
    pattern: &str,
    max: Option<usize>,
) -> Result<Vec<SearchMatch>, ToolError> {
    let mut query = SearchQuery::regex(pattern);
    query.max_matches = max;
    shared().search(root, &query).map_err(map_err)
}

pub fn search_exact_capped(
    root: &Path,
    pattern: &str,
    max: Option<usize>,
) -> Result<Vec<SearchMatch>, ToolError> {
    let mut query = SearchQuery::exact(pattern);
    query.max_matches = max;
    shared().search(root, &query).map_err(map_err)
}

pub fn hash_files(files: &[PathBuf], algo: &str) -> Result<Vec<HashResult>, ToolError> {
    let algo = parse_algo(algo)?;
    shared().hash_files(files, algo).map_err(map_err)
}

pub fn index_full(root: &Path, db_path: &Path) -> Result<IndexStats, ToolError> {
    shared().index_full(root, db_path).map_err(map_err)
}

pub fn index_load(db_path: &Path) -> Result<IndexStats, ToolError> {
    shared().index_load(db_path).map_err(map_err)
}

pub fn parse_symbols(files: &[PathBuf]) -> Result<Vec<SymbolInfo>, ToolError> {
    shared().parse_symbols(files).map_err(map_err)
}

pub fn lookup_symbol(root: &Path, name: &str) -> Result<Vec<SymbolInfo>, ToolError> {
    shared().lookup_symbol(root, name).map_err(map_err)
}

/// Exact → case-insensitive → substring against the warm SymbolMap (parses at most once).
pub fn find_symbols(
    root: &Path,
    query: &str,
    max: usize,
) -> Result<Vec<SymbolInfo>, ToolError> {
    shared()
        .find_symbols(root, query, max)
        .map_err(map_err)
}

pub fn symbols_warm() -> bool {
    shared().symbols_warm()
}

/// Hydrate SymbolMap at session start: load SQLite if present, else full index once.
pub fn boot_warm() -> Result<IndexStats, ToolError> {
    let root = workspace::root();
    let db = default_index_db();
    if let Some(parent) = db.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ToolError::msg(format!("create {}: {e}", parent.display())))?;
    }
    shared().boot_warm(&root, &db).map_err(map_err)
}

pub fn apply_edits(ops: &[EditOp]) -> Result<Vec<EditResult>, ToolError> {
    shared().apply_edits(ops).map_err(map_err)
}

pub fn prepare_context(
    root: &Path,
    focus: &str,
    max_tokens: usize,
) -> Result<ContextBundle, ToolError> {
    shared()
        .prepare_context(root, focus, max_tokens)
        .map_err(map_err)
}

pub fn cache_stats() -> (u64, u64) {
    shared().cache_stats()
}

pub fn default_index_db() -> PathBuf {
    workspace::root().join(".kloud").join("natasha-index.sqlite")
}

fn parse_algo(algo: &str) -> Result<HashAlgo, ToolError> {
    match algo.trim().to_ascii_lowercase().as_str() {
        "" | "default" | "blake3" => Ok(HashAlgo::Blake3),
        "sha256" | "sha-256" => Ok(HashAlgo::Sha256),
        "xxh3" | "xxhash" => Ok(HashAlgo::Xxh3),
        other => Err(ToolError::InvalidArgs(format!(
            "unknown hash algo `{other}` (use blake3, sha256, or xxh3)"
        ))),
    }
}

/// Source extensions used by symbol / outline workflows.
pub const SOURCE_EXTS: &[&str] = &["rs", "py", "js", "mjs", "cjs", "ts", "tsx", "go"];
