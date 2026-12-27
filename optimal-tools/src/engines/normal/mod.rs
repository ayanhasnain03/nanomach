//! Traditional sequential engine — reasonable stdlib-style implementations.
//! Not intentionally slow; just without parallel/cache/incremental optimizations.

mod discovery;
mod edit;
mod hash;
mod index;
mod parse;
mod search;

use anyhow::Result;
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::config::ResourceLimits;
use crate::types::*;

use super::traits::*;

pub struct NormalEngine {
    limits: ResourceLimits,
    cache_hits: AtomicU64,
    cache_misses: AtomicU64,
    // Tiny last-result memo only for interface parity (not a real cache).
    last_search: Mutex<Option<(String, Vec<SearchMatch>)>>,
}

impl NormalEngine {
    pub fn new(limits: ResourceLimits) -> Self {
        Self {
            limits,
            cache_hits: AtomicU64::new(0),
            cache_misses: AtomicU64::new(0),
            last_search: Mutex::new(None),
        }
    }
}

impl Engine for NormalEngine {
    fn name(&self) -> EngineKind {
        EngineKind::Normal
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities::default()
    }

    fn discover(&self, root: &Path) -> Result<Vec<FileEntry>> {
        discovery::discover_walkdir(root, None)
    }

    fn discover_filtered(&self, root: &Path, extensions: &[&str]) -> Result<Vec<FileEntry>> {
        discovery::discover_walkdir(root, Some(extensions))
    }

    fn search(&self, root: &Path, query: &SearchQuery) -> Result<Vec<SearchMatch>> {
        let key = format!("{:?}:{}", query.mode, query.pattern);
        if let Some((k, hits)) = self.last_search.lock().as_ref() {
            if k == &key {
                self.cache_hits.fetch_add(1, Ordering::Relaxed);
                return Ok(hits.clone());
            }
        }
        self.cache_misses.fetch_add(1, Ordering::Relaxed);
        let hits = search::search_sequential(root, query)?;
        *self.last_search.lock() = Some((key, hits.clone()));
        Ok(hits)
    }

    fn hash_files(&self, files: &[PathBuf], algo: HashAlgo) -> Result<Vec<HashResult>> {
        hash::hash_sequential(files, algo)
    }

    fn index_full(&self, root: &Path, db_path: &Path) -> Result<IndexStats> {
        index::index_full_simple(root, db_path)
    }

    fn index_load(&self, db_path: &Path) -> Result<IndexStats> {
        index::index_load_simple(db_path)
    }

    fn index_incremental(
        &self,
        root: &Path,
        db_path: &Path,
        changed: &[PathBuf],
        deleted: &[PathBuf],
    ) -> Result<IndexStats> {
        // Normal engine reindexes fully when anything changes.
        let _ = (changed, deleted);
        index::index_full_simple(root, db_path)
    }

    fn parse_symbols(&self, files: &[PathBuf]) -> Result<Vec<SymbolInfo>> {
        parse::parse_full(files)
    }

    fn lookup_symbol(&self, root: &Path, name: &str) -> Result<Vec<SymbolInfo>> {
        let files = discovery::discover_walkdir(root, Some(&["rs", "ts", "js", "py"]))?;
        let paths: Vec<_> = files.into_iter().map(|f| f.path).collect();
        let symbols = parse::parse_full(&paths)?;
        Ok(symbols.into_iter().filter(|s| s.name == name).collect())
    }

    fn apply_edits(&self, ops: &[EditOp]) -> Result<Vec<EditResult>> {
        edit::apply_edits_sequential(ops)
    }

    fn prepare_context(
        &self,
        root: &Path,
        focus: &str,
        max_tokens: usize,
    ) -> Result<ContextBundle> {
        search::prepare_context_simple(root, focus, max_tokens)
    }

    fn cache_stats(&self) -> (u64, u64) {
        (
            self.cache_hits.load(Ordering::Relaxed),
            self.cache_misses.load(Ordering::Relaxed),
        )
    }

    fn clear_cache(&self) {
        *self.last_search.lock() = None;
        self.cache_hits.store(0, Ordering::Relaxed);
        self.cache_misses.store(0, Ordering::Relaxed);
    }

    fn limits(&self) -> &ResourceLimits {
        &self.limits
    }
}
