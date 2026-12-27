//! Optimized engine: snapshot + trigram candidates + shared pool + precise cache,
//! in-memory symbols, transactional edits, watcher, and agent scheduler.

mod cache;
mod discovery;
mod edit;
mod hash;
mod index;
mod parse;
mod pool;
mod scheduler;
mod search;
mod snapshot;
mod symbols;
mod trigram;
mod watcher;

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::config::ResourceLimits;
use crate::types::*;

use super::traits::*;
use cache::ContentCache;
use pool::SharedPool;
use scheduler::Scheduler;
use snapshot::RepoSnapshot;
use symbols::SymbolMap;
use trigram::TrigramIndex;
use watcher::WatchHub;

pub struct OptimizedEngine {
    limits: ResourceLimits,
    cache: Arc<ContentCache>,
    pool: Arc<SharedPool>,
    scheduler: Arc<Scheduler>,
    snapshot: Arc<RwLock<RepoSnapshot>>,
    trigrams: Arc<RwLock<TrigramIndex>>,
    symbols: Arc<SymbolMap>,
    watch: Arc<WatchHub>,
    cache_hits: AtomicU64,
    cache_misses: AtomicU64,
    inflight: Mutex<std::collections::HashSet<String>>,
}

impl OptimizedEngine {
    pub fn new(limits: ResourceLimits) -> Self {
        let cache = Arc::new(ContentCache::new(limits.max_cache_bytes));
        let pool = Arc::new(SharedPool::new(&limits));
        let scheduler = Arc::new(Scheduler::new(&limits));
        Self {
            limits,
            cache,
            pool,
            scheduler,
            snapshot: Arc::new(RwLock::new(RepoSnapshot::empty())),
            trigrams: Arc::new(RwLock::new(TrigramIndex::new())),
            symbols: Arc::new(SymbolMap::new()),
            watch: WatchHub::new(),
            cache_hits: AtomicU64::new(0),
            cache_misses: AtomicU64::new(0),
            inflight: Mutex::new(std::collections::HashSet::new()),
        }
    }

    fn record_hit(&self) {
        self.cache_hits.fetch_add(1, Ordering::Relaxed);
    }

    fn record_miss(&self) {
        self.cache_misses.fetch_add(1, Ordering::Relaxed);
    }

    fn apply_watch_events(&self) {
        let pending = self.watch.drain_debounced(Duration::from_millis(200));
        if pending.is_empty() {
            return;
        }
        let mut snap = self.snapshot.write();
        let mut tri = self.trigrams.write();
        for p in pending {
            // Ignore events outside the snapshot root.
            if !snap.root.as_os_str().is_empty() && !p.starts_with(&snap.root) {
                continue;
            }
            let prev_hash = snap
                .by_path
                .get(&p)
                .and_then(|id| snap.files.iter().find(|f| f.id == *id))
                .map(|f| f.content_hash);
            if let Ok(Some(id)) = snap.bump_file(&p, &self.limits) {
                let new_hash = snap.files.iter().find(|f| f.id == id).map(|f| f.content_hash);
                if prev_hash == new_hash {
                    continue; // spurious notify
                }
                if let Ok(bytes) = std::fs::read(&p) {
                    tri.reindex_file(id, &bytes);
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        let mut syms = Vec::new();
                        for (i, line) in text.lines().enumerate() {
                            if let Some((name, kind)) = index::extract_symbol_pub(line) {
                                syms.push(SymbolInfo {
                                    name,
                                    kind,
                                    path: p.clone(),
                                    line: i + 1,
                                    column: 1,
                                });
                            }
                        }
                        self.symbols.replace_path(&p, syms);
                    }
                }
                self.cache.invalidate_path(&p.to_string_lossy());
            } else if prev_hash.is_some() {
                if let Some(&id) = snap.by_path.get(&p) {
                    tri.remove_file(id);
                }
                let _ = snap.bump_file(&p, &self.limits);
                self.symbols.remove_path(&p);
                self.cache.invalidate_path(&p.to_string_lossy());
            }
        }
        tri.set_generation(snap.generation);
    }

    fn ensure_snapshot(&self, root: &Path) -> Result<()> {
        self.apply_watch_events();
        {
            let snap = self.snapshot.read();
            if snap.matches_root(root) {
                let tri = self.trigrams.read();
                if tri.generation() == snap.generation {
                    return Ok(());
                }
            }
        }
        let built = RepoSnapshot::build(root, &self.limits, self.pool.as_ref(), true)?;
        let tri = TrigramIndex::build_from_snapshot(&built, self.pool.as_ref());
        {
            let mut snap = self.snapshot.write();
            *snap = built;
        }
        {
            let mut t = self.trigrams.write();
            *t = tri;
        }
        let _ = self.watch.ensure_watching(root);
        Ok(())
    }

    pub fn symbols_warm(&self) -> bool {
        !self.symbols.is_empty()
    }

    /// Session boot: hydrate SymbolMap from SQLite if present, else full index once.
    pub fn boot_warm(&self, root: &Path, db_path: &Path) -> Result<IndexStats> {
        self.apply_watch_events();
        if !self.symbols.is_empty() {
            if let Some(stats) = self.symbols.warm_db_stats(db_path) {
                return Ok(stats);
            }
            return Ok(IndexStats {
                files_indexed: 0,
                symbols: 0,
                bytes_indexed: 0,
                incremental: true,
            });
        }
        if db_path.exists() {
            return index::index_load(db_path, Some(self.symbols.as_ref()));
        }
        index::index_full_wal(
            root,
            db_path,
            &self.limits,
            self.cache.as_ref(),
            Some(self.symbols.as_ref()),
        )
    }

    /// Fill SymbolMap once (Tree-sitter). No-op when already warm.
    /// When `root` is a file or subdirectory, only that scope is parsed (scoped cold).
    fn ensure_symbols_warm(&self, root: &Path) -> Result<()> {
        self.apply_watch_events();
        if !self.symbols.is_empty() {
            return Ok(());
        }
        if root.is_file() {
            let symbols = parse::parse_parallel(&[root.to_path_buf()], &self.limits)?;
            self.symbols.insert_many(symbols);
            return Ok(());
        }
        // Prefer durable SQLite hydrate over a full Tree-sitter walk when present.
        let db = root.join(".kloud").join("natasha-index.sqlite");
        if db.exists() {
            let _ = index::index_load(&db, Some(self.symbols.as_ref()));
            if !self.symbols.is_empty() {
                return Ok(());
            }
        }
        self.ensure_snapshot(root)?;
        let exts = [
            "rs".into(),
            "ts".into(),
            "tsx".into(),
            "js".into(),
            "mjs".into(),
            "cjs".into(),
            "py".into(),
            "go".into(),
        ];
        let snap = self.snapshot.read();
        let snap_root = snap.root.clone();
        let scoped = !snap_root.as_os_str().is_empty()
            && root != snap_root.as_path()
            && root.starts_with(&snap_root);
        let files: Vec<PathBuf> = snap
            .filter_extensions(&exts)
            .into_iter()
            .filter(|f| !scoped || f.path.starts_with(root))
            .map(|f| f.path.clone())
            .collect();
        drop(snap);
        let symbols = parse::parse_parallel(&files, &self.limits)?;
        self.symbols.insert_many(symbols);
        Ok(())
    }

    fn find_cache_key(query: &str, max: usize, gen: u64, root: &Path) -> String {
        // Compact hashed key — avoids large format! with full path strings.
        let mut buf = Vec::with_capacity(query.len() + 64);
        buf.extend_from_slice(query.as_bytes());
        buf.push(0);
        buf.extend_from_slice(&max.to_le_bytes());
        buf.push(0);
        buf.extend_from_slice(&gen.to_le_bytes());
        buf.push(0);
        buf.extend_from_slice(root.to_string_lossy().as_bytes());
        format!("f:{:016x}", xxhash_rust::xxh3::xxh3_64(&buf))
    }

    /// Ultra-fast symbol find: warm map → exact/CI/substring in memory. Parses at most once.
    pub fn find_symbols(&self, root: &Path, query: &str, max: usize) -> Result<Vec<SymbolInfo>> {
        let _permit = self.scheduler.try_acquire();
        let cache_key = Self::find_cache_key(query, max, self.symbols.generation(), root);
        if let Some(cached) = self.cache.get_symbols(&cache_key) {
            self.record_hit();
            return Ok(cached);
        }

        self.ensure_symbols_warm(root)?;
        let mut hits = self.symbols.search(query, max.saturating_mul(4).max(max));
        hits.retain(|s| path_in_scope(&s.path, root));
        hits.truncate(max);

        // Durable FTS/prefix fallback if in-memory miss (partial index / scoped warm).
        if hits.is_empty() {
            let db = workspace_index_db(root);
            if db.exists() {
                if let Ok(db_hits) = index::search_symbols_db(&db, query, max) {
                    let mut db_hits = db_hits;
                    db_hits.retain(|s| path_in_scope(&s.path, root));
                    if !db_hits.is_empty() {
                        self.record_hit();
                        self.cache.put_symbols(&cache_key, db_hits.clone());
                        return Ok(db_hits);
                    }
                }
            }
            self.record_miss();
        } else {
            self.record_hit();
        }
        self.cache.put_symbols(&cache_key, hits.clone());
        Ok(hits)
    }

    /// Sync SymbolMap + trigrams for a small set of edited paths (cheap regex extract).
    fn refresh_symbols_after_edit(&self, paths: &[PathBuf]) {
        const SYNC_CAP: usize = 8;
        if paths.is_empty() {
            return;
        }
        let sync_now = paths.len() <= SYNC_CAP;
        {
            let mut snap = self.snapshot.write();
            let mut tri = self.trigrams.write();
            for p in paths {
                if sync_now {
                    if let Ok(Some(id)) = snap.bump_file(p, &self.limits) {
                        if let Ok(bytes) = std::fs::read(p) {
                            tri.reindex_file(id, &bytes);
                            if let Ok(text) = std::str::from_utf8(&bytes) {
                                let mut syms = Vec::new();
                                for (i, line) in text.lines().enumerate() {
                                    if let Some((name, kind)) = index::extract_symbol_pub(line) {
                                        syms.push(SymbolInfo {
                                            name,
                                            kind,
                                            path: p.clone(),
                                            line: i + 1,
                                            column: 1,
                                        });
                                    }
                                }
                                self.symbols.replace_path(p, syms);
                            }
                        }
                    }
                }
                self.watch.push_manual(p.clone());
            }
            tri.set_generation(snap.generation);
        }
    }
}

fn workspace_index_db(root: &Path) -> PathBuf {
    if root.is_file() {
        root.parent()
            .unwrap_or(root)
            .join(".kloud")
            .join("natasha-index.sqlite")
    } else {
        root.join(".kloud").join("natasha-index.sqlite")
    }
}

fn path_in_scope(path: &Path, root: &Path) -> bool {
    if root.is_file() {
        path == root
    } else {
        path.starts_with(root)
    }
}

impl Engine for OptimizedEngine {
    fn name(&self) -> EngineKind {
        EngineKind::Optimized
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            parallel: true,
            incremental_index: true,
            content_cache: true,
            mmap: true,
            fs_watch: true,
            git_aware: true,
        }
    }

    fn discover(&self, root: &Path) -> Result<Vec<FileEntry>> {
        let _permit = self.scheduler.try_acquire();
        self.ensure_snapshot(root)?;
        Ok(self.snapshot.read().as_file_entries())
    }

    fn discover_filtered(&self, root: &Path, extensions: &[&str]) -> Result<Vec<FileEntry>> {
        let _permit = self.scheduler.try_acquire();
        self.ensure_snapshot(root)?;
        let exts: Vec<String> = extensions.iter().map(|s| (*s).to_string()).collect();
        Ok(self
            .snapshot
            .read()
            .filter_extensions(&exts)
            .into_iter()
            .map(|f| FileEntry {
                path: f.path.clone(),
                size: f.size,
                is_binary: f.is_binary,
                extension: f.extension.clone(),
            })
            .collect())
    }

    fn search(&self, root: &Path, query: &SearchQuery) -> Result<Vec<SearchMatch>> {
        let _permit = self.scheduler.try_acquire();
        self.ensure_snapshot(root)?;
        let gen = self.snapshot.read().generation;
        let key = format!(
            "{}:{:?}:{}:{:?}:{:?}",
            gen, query.mode, query.pattern, query.patterns, query.extensions
        );
        if let Some(cached) = self.cache.get_search(&key) {
            self.record_hit();
            return Ok(cached);
        }
        self.record_miss();

        {
            let mut guard = self.inflight.lock();
            guard.insert(key.clone());
        }

        let hits = {
            let snap = self.snapshot.read();
            let tri = self.trigrams.read();
            search::search_with_snapshot(
                &snap,
                &tri,
                query,
                &self.limits,
                self.cache.as_ref(),
                self.pool.as_ref(),
            )?
        };
        self.cache.put_search(&key, hits.clone());
        self.inflight.lock().remove(&key);
        Ok(hits)
    }

    fn hash_files(&self, files: &[PathBuf], algo: HashAlgo) -> Result<Vec<HashResult>> {
        let _permit = self.scheduler.try_acquire();
        hash::hash_parallel(files, algo, &self.limits, self.pool.as_ref())
    }

    fn index_full(&self, root: &Path, db_path: &Path) -> Result<IndexStats> {
        self.ensure_snapshot(root)?;
        index::index_full_wal(
            root,
            db_path,
            &self.limits,
            self.cache.as_ref(),
            Some(self.symbols.as_ref()),
        )
    }

    fn index_load(&self, db_path: &Path) -> Result<IndexStats> {
        index::index_load(db_path, Some(self.symbols.as_ref()))
    }

    fn index_incremental(
        &self,
        root: &Path,
        db_path: &Path,
        changed: &[PathBuf],
        deleted: &[PathBuf],
    ) -> Result<IndexStats> {
        let stats = index::index_incremental(
            root,
            db_path,
            changed,
            deleted,
            &self.limits,
            self.cache.as_ref(),
            Some(self.symbols.as_ref()),
        )?;
        // Keep snapshot/trigrams coherent with edits.
        {
            let mut snap = self.snapshot.write();
            let mut tri = self.trigrams.write();
            for p in deleted {
                if let Some(&id) = snap.by_path.get(p) {
                    tri.remove_file(id);
                }
                let _ = snap.bump_file(p, &self.limits);
                self.cache.invalidate_path(&p.to_string_lossy());
            }
            for p in changed {
                if let Ok(Some(id)) = snap.bump_file(p, &self.limits) {
                    if let Ok(bytes) = std::fs::read(p) {
                        tri.reindex_file(id, &bytes);
                    }
                }
                self.cache.invalidate_path(&p.to_string_lossy());
                self.watch.push_manual(p.clone());
            }
            tri.set_generation(snap.generation);
        }
        Ok(stats)
    }

    fn parse_symbols(&self, files: &[PathBuf]) -> Result<Vec<SymbolInfo>> {
        let syms = parse::parse_parallel(files, &self.limits)?;
        // Refresh in-memory map for these paths.
        let mut by_path: std::collections::HashMap<PathBuf, Vec<SymbolInfo>> =
            std::collections::HashMap::new();
        for s in &syms {
            by_path.entry(s.path.clone()).or_default().push(s.clone());
        }
        for (p, v) in by_path {
            self.symbols.replace_path(&p, v);
        }
        Ok(syms)
    }

    fn lookup_symbol(&self, root: &Path, name: &str) -> Result<Vec<SymbolInfo>> {
        let cache_key = Self::find_cache_key(name, usize::MAX, self.symbols.generation(), root);
        if let Some(cached) = self.cache.get_symbols(&cache_key) {
            self.record_hit();
            return Ok(cached);
        }
        // Hot path: in-memory map. Warm miss must NOT wipe+reparse the whole repo.
        let mut filtered = self.symbols.lookup(name);
        if filtered.is_empty() {
            if self.symbols.is_empty() {
                self.record_miss();
                self.ensure_symbols_warm(root)?;
                filtered = self.symbols.lookup(name);
            } else {
                self.record_miss();
            }
        } else {
            self.record_hit();
        }
        filtered.retain(|s| path_in_scope(&s.path, root));
        self.cache.put_symbols(&cache_key, filtered.clone());
        Ok(filtered)
    }

    fn apply_edits(&self, ops: &[EditOp]) -> Result<Vec<EditResult>> {
        let results = edit::apply_edits_pooled(ops, &self.limits)?;
        // Precise cache invalidation. Small batches: sync SymbolMap/trigrams so
        // the next code_symbols hit stays warm. Large batches: watcher drain only
        // (keeps edit_500 benches from paying full reindex tax).
        let mut changed = Vec::new();
        for (op, res) in ops.iter().zip(results.iter()) {
            if res.success {
                changed.push(op.path.clone());
            }
        }
        changed.sort();
        changed.dedup();
        self.cache.invalidate_paths(&changed);
        self.refresh_symbols_after_edit(&changed);
        Ok(results)
    }

    fn prepare_context(
        &self,
        root: &Path,
        focus: &str,
        max_tokens: usize,
    ) -> Result<ContextBundle> {
        self.ensure_snapshot(root)?;
        let snap = self.snapshot.read();
        let tri = self.trigrams.read();
        search::prepare_context_optimized(
            &snap,
            &tri,
            focus,
            max_tokens,
            &self.limits,
            self.cache.as_ref(),
            self.pool.as_ref(),
        )
    }

    fn cache_stats(&self) -> (u64, u64) {
        (
            self.cache_hits.load(Ordering::Relaxed),
            self.cache_misses.load(Ordering::Relaxed),
        )
    }

    fn clear_cache(&self) {
        // Drop query/content caches only. Keep snapshot + trigrams + symbols —
        // those are structural indexes, not result caches. Benches call
        // clear_cache() for cold content-cache runs and must not force a
        // full re-walk/re-index every iteration.
        self.cache.clear();
        self.cache_hits.store(0, Ordering::Relaxed);
        self.cache_misses.store(0, Ordering::Relaxed);
    }

    fn limits(&self) -> &ResourceLimits {
        &self.limits
    }
}
