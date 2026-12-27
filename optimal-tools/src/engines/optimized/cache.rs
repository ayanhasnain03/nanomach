//! Content / search / symbol caches with per-path invalidation (no global wipe on edit).

use moka::sync::Cache;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::types::{SearchMatch, SymbolInfo};

#[derive(Clone)]
pub struct CachedContent {
    pub mtime: u64,
    pub hash: u64,
    pub text: Arc<str>,
}

pub struct ContentCache {
    search: Cache<String, Vec<SearchMatch>>,
    symbols: Cache<String, Vec<SymbolInfo>>,
    content: Cache<String, CachedContent>, // key = path
    /// Reverse index: path → search cache keys that mentioned it (best-effort).
    search_keys_by_path: Mutex<std::collections::HashMap<String, HashSet<String>>>,
    bytes_budget: u64,
    approx_bytes: AtomicU64,
    generation: AtomicU64,
}

impl ContentCache {
    pub fn new(max_bytes: u64) -> Self {
        let max_capacity = (max_bytes / 4096).max(64);
        Self {
            search: Cache::builder()
                .max_capacity(max_capacity)
                .time_to_live(Duration::from_secs(600))
                .build(),
            symbols: Cache::builder()
                .max_capacity(max_capacity / 2)
                .time_to_live(Duration::from_secs(600))
                .build(),
            content: Cache::builder()
                .max_capacity(max_capacity)
                .time_to_live(Duration::from_secs(300))
                .build(),
            search_keys_by_path: Mutex::new(std::collections::HashMap::new()),
            bytes_budget: max_bytes,
            approx_bytes: AtomicU64::new(0),
            generation: AtomicU64::new(1),
        }
    }

    #[allow(dead_code)]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn get_search(&self, key: &str) -> Option<Vec<SearchMatch>> {
        self.search.get(key)
    }

    pub fn put_search(&self, key: &str, value: Vec<SearchMatch>) {
        let est = value.len() as u64 * 128;
        self.track(est);
        let mut paths = HashSet::new();
        for m in &value {
            paths.insert(m.path.to_string_lossy().to_string());
        }
        {
            let mut idx = self.search_keys_by_path.lock();
            for p in paths {
                idx.entry(p).or_default().insert(key.to_string());
            }
        }
        self.search.insert(key.to_string(), value);
    }

    pub fn get_symbols(&self, key: &str) -> Option<Vec<SymbolInfo>> {
        self.symbols.get(key)
    }

    pub fn put_symbols(&self, key: &str, value: Vec<SymbolInfo>) {
        let est = value.len() as u64 * 96;
        self.track(est);
        self.symbols.insert(key.to_string(), value);
    }

    pub fn get_content_path(&self, path: &Path) -> Option<CachedContent> {
        let key = path.to_string_lossy().to_string();
        self.content.get(&key)
    }

    pub fn put_content_path(&self, path: &Path, value: CachedContent) {
        self.track(value.text.len() as u64);
        let key = path.to_string_lossy().to_string();
        self.content.insert(key, value);
    }

    /// Legacy key API used by older call sites (path:mtime).
    #[allow(dead_code)]
    pub fn get_content(&self, key: &str) -> Option<String> {
        // If key looks like path:mtime, strip mtime.
        if let Some((path, _)) = key.rsplit_once(':') {
            return self
                .content
                .get(path)
                .map(|c| c.text.as_ref().to_string());
        }
        self.content.get(key).map(|c| c.text.as_ref().to_string())
    }

    #[allow(dead_code)]
    pub fn put_content(&self, key: &str, value: String) {
        let path = key.rsplit_once(':').map(|(p, _)| p).unwrap_or(key);
        self.put_content_path(
            Path::new(path),
            CachedContent {
                mtime: 0,
                hash: xxhash_rust::xxh3::xxh3_64(value.as_bytes()),
                text: Arc::<str>::from(value),
            },
        );
    }

    pub fn invalidate_path(&self, path: &str) {
        self.content.invalidate(path);
        self.symbols.invalidate(&format!("sym:{}", path));
        // Drop only search keys that referenced this path.
        let keys = {
            let mut idx = self.search_keys_by_path.lock();
            idx.remove(path).unwrap_or_default()
        };
        for k in keys {
            self.search.invalidate(&k);
        }
        // Also invalidate symbol name caches broadly but cheaply via generation bump
        // for name-keyed entries (sym:Name) — clear symbols cache only.
        self.symbols.invalidate_all();
        self.bump_generation();
    }

    pub fn invalidate_paths(&self, paths: &[PathBuf]) {
        for p in paths {
            self.invalidate_path(&p.to_string_lossy());
        }
    }

    pub fn clear(&self) {
        self.search.invalidate_all();
        self.symbols.invalidate_all();
        self.content.invalidate_all();
        self.search_keys_by_path.lock().clear();
        self.approx_bytes.store(0, Ordering::Relaxed);
        self.bump_generation();
    }

    fn track(&self, add: u64) {
        let cur = self.approx_bytes.fetch_add(add, Ordering::Relaxed) + add;
        if cur > self.bytes_budget {
            self.search.invalidate_all();
            self.search_keys_by_path.lock().clear();
            self.approx_bytes.store(0, Ordering::Relaxed);
        }
    }
}
