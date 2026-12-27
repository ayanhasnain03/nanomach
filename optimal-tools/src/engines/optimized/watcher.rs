//! Optional FS watcher — debounced invalidation into snapshot/trigram/symbol layers.

use anyhow::Result;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub struct WatchHub {
    pending: Mutex<HashSet<PathBuf>>,
    last_flush: Mutex<Instant>,
    root: Mutex<Option<PathBuf>>,
    _watcher: Mutex<Option<RecommendedWatcher>>,
    _thread: Mutex<Option<thread::JoinHandle<()>>>,
}

impl WatchHub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(HashSet::new()),
            last_flush: Mutex::new(Instant::now()),
            root: Mutex::new(None),
            _watcher: Mutex::new(None),
            _thread: Mutex::new(None),
        })
    }

    pub fn ensure_watching(self: &Arc<Self>, root: &Path) -> Result<()> {
        {
            let cur = self.root.lock();
            if cur.as_ref().is_some_and(|p| p == root) && self._watcher.lock().is_some() {
                return Ok(());
            }
        }
        *self.root.lock() = Some(root.to_path_buf());

        let (tx, rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })?;
        watcher.watch(root, RecursiveMode::Recursive)?;
        *self._watcher.lock() = Some(watcher);

        let hub = Arc::clone(self);
        let handle = thread::Builder::new()
            .name("kloud-watch".into())
            .spawn(move || {
                while let Ok(res) = rx.recv() {
                    if let Ok(event) = res {
                        for p in event.paths {
                            hub.pending.lock().insert(p);
                        }
                    }
                }
            })?;
        *self._thread.lock() = Some(handle);
        Ok(())
    }

    pub fn drain_debounced(&self, debounce: Duration) -> Vec<PathBuf> {
        let mut last = self.last_flush.lock();
        if last.elapsed() < debounce {
            return Vec::new();
        }
        *last = Instant::now();
        let mut pending = self.pending.lock();
        let out: Vec<_> = pending.drain().collect();
        out
    }

    pub fn push_manual(&self, path: PathBuf) {
        self.pending.lock().insert(path);
    }
}
