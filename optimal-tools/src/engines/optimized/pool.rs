//! Shared rayon pool — one pool per engine, no nested ThreadPoolBuilder spam.

use parking_lot::Mutex;
use rayon::ThreadPool;
use std::sync::Arc;

use crate::config::ResourceLimits;

pub struct SharedPool {
    inner: Mutex<Option<Arc<ThreadPool>>>,
    threads: usize,
}

impl SharedPool {
    pub fn new(limits: &ResourceLimits) -> Self {
        Self {
            inner: Mutex::new(None),
            threads: limits.max_worker_threads.max(1),
        }
    }

    pub fn get(&self) -> Arc<ThreadPool> {
        let mut guard = self.inner.lock();
        if let Some(p) = guard.as_ref() {
            return Arc::clone(p);
        }
        let built = Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(self.threads)
                .thread_name(|i| format!("kloud-worker-{i}"))
                .build()
                .expect("rayon pool"),
        );
        *guard = Some(Arc::clone(&built));
        built
    }

    pub fn install<OP, R>(&self, op: OP) -> R
    where
        OP: FnOnce() -> R + Send,
        R: Send,
    {
        self.get().install(op)
    }
}
