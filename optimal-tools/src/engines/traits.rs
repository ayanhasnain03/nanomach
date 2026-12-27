use anyhow::Result;
use std::path::{Path, PathBuf};

use crate::config::ResourceLimits;
use crate::types::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashAlgo {
    Default,
    Sha256,
    Blake3,
    Xxh3,
}

impl HashAlgo {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Sha256 => "sha256",
            Self::Blake3 => "blake3",
            Self::Xxh3 => "xxh3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Exact,
    CaseInsensitive,
    Regex,
    MultiPattern,
}

#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub pattern: String,
    pub patterns: Vec<String>,
    pub mode: SearchMode,
    pub extensions: Vec<String>,
    /// Soft cap on matches (None = unlimited). Enables early exit for hot paths.
    pub max_matches: Option<usize>,
}

impl SearchQuery {
    pub fn exact(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            patterns: vec![],
            mode: SearchMode::Exact,
            extensions: vec![],
            max_matches: None,
        }
    }

    pub fn regex(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            patterns: vec![],
            mode: SearchMode::Regex,
            extensions: vec![],
            max_matches: None,
        }
    }

    pub fn multi(patterns: Vec<String>) -> Self {
        Self {
            pattern: patterns.first().cloned().unwrap_or_default(),
            patterns,
            mode: SearchMode::MultiPattern,
            extensions: vec![],
            max_matches: None,
        }
    }

    pub fn case_insensitive(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            patterns: vec![],
            mode: SearchMode::CaseInsensitive,
            extensions: vec![],
            max_matches: None,
        }
    }

    pub fn with_max(mut self, max: usize) -> Self {
        self.max_matches = Some(max);
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct EngineCapabilities {
    pub parallel: bool,
    pub incremental_index: bool,
    pub content_cache: bool,
    pub mmap: bool,
    pub fs_watch: bool,
    pub git_aware: bool,
}

/// Shared public interface implemented by both engines.
pub trait Engine: Send + Sync {
    fn name(&self) -> EngineKind;
    fn capabilities(&self) -> EngineCapabilities;

    fn discover(&self, root: &Path) -> Result<Vec<FileEntry>>;
    fn discover_filtered(&self, root: &Path, extensions: &[&str]) -> Result<Vec<FileEntry>>;

    fn search(&self, root: &Path, query: &SearchQuery) -> Result<Vec<SearchMatch>>;

    fn hash_files(&self, files: &[PathBuf], algo: HashAlgo) -> Result<Vec<HashResult>>;

    fn index_full(&self, root: &Path, db_path: &Path) -> Result<IndexStats>;
    fn index_load(&self, db_path: &Path) -> Result<IndexStats>;
    fn index_incremental(
        &self,
        root: &Path,
        db_path: &Path,
        changed: &[PathBuf],
        deleted: &[PathBuf],
    ) -> Result<IndexStats>;

    fn parse_symbols(&self, files: &[PathBuf]) -> Result<Vec<SymbolInfo>>;
    fn lookup_symbol(&self, root: &Path, name: &str) -> Result<Vec<SymbolInfo>>;

    fn apply_edits(&self, ops: &[EditOp]) -> Result<Vec<EditResult>>;

    fn prepare_context(
        &self,
        root: &Path,
        focus: &str,
        max_tokens: usize,
    ) -> Result<ContextBundle>;

    fn cache_stats(&self) -> (u64, u64); // hits, misses
    fn clear_cache(&self);
    fn limits(&self) -> &ResourceLimits;
}
