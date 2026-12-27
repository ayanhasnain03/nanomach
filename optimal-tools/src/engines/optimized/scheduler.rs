//! Agent / job scheduler with backpressure and memory-pressure soft caps.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::config::ResourceLimits;

#[allow(dead_code)]
pub struct Scheduler {
    max_inflight: usize,
    max_queued: usize,
    inflight: AtomicUsize,
    queued: AtomicUsize,
    rejected: AtomicU64,
    memory_pressure_threshold: f64,
    peak_inflight: AtomicUsize,
}

pub struct JobPermit<'a> {
    sched: &'a Scheduler,
}

impl Drop for JobPermit<'_> {
    fn drop(&mut self) {
        self.sched.inflight.fetch_sub(1, Ordering::AcqRel);
    }
}

#[allow(dead_code)]
impl Scheduler {
    pub fn new(limits: &ResourceLimits) -> Self {
        // Cap concurrent agents below logical core count on laptop profiles.
        let max_inflight = limits.max_worker_threads.clamp(2, 8);
        Self {
            max_inflight,
            max_queued: limits.max_queued_tasks,
            inflight: AtomicUsize::new(0),
            queued: AtomicUsize::new(0),
            rejected: AtomicU64::new(0),
            memory_pressure_threshold: limits.memory_pressure_threshold,
            peak_inflight: AtomicUsize::new(0),
        }
    }

    pub fn max_inflight(&self) -> usize {
        self.max_inflight
    }

    pub fn try_acquire(&self) -> Option<JobPermit<'_>> {
        loop {
            let cur = self.inflight.load(Ordering::Acquire);
            if cur >= self.max_inflight {
                self.rejected.fetch_add(1, Ordering::Relaxed);
                return None;
            }
            if self
                .inflight
                .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                self.peak_inflight.fetch_max(cur + 1, Ordering::Relaxed);
                return Some(JobPermit { sched: self });
            }
        }
    }

    /// Block briefly for a permit; used by internal pipelines.
    pub fn acquire_timeout(&self, timeout: Duration) -> Option<JobPermit<'_>> {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            if let Some(p) = self.try_acquire() {
                return Some(p);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }

    pub fn enqueue_ok(&self) -> bool {
        let q = self.queued.fetch_add(1, Ordering::AcqRel) + 1;
        if q > self.max_queued {
            self.queued.fetch_sub(1, Ordering::AcqRel);
            self.rejected.fetch_add(1, Ordering::Relaxed);
            false
        } else {
            true
        }
    }

    pub fn dequeue(&self) {
        self.queued.fetch_sub(1, Ordering::AcqRel);
    }

    pub fn under_memory_pressure(&self, rss_bytes: u64, budget_bytes: u64) -> bool {
        if budget_bytes == 0 {
            return false;
        }
        (rss_bytes as f64 / budget_bytes as f64) >= self.memory_pressure_threshold
    }

    pub fn stats(&self) -> (usize, usize, u64, usize) {
        (
            self.inflight.load(Ordering::Relaxed),
            self.queued.load(Ordering::Relaxed),
            self.rejected.load(Ordering::Relaxed),
            self.peak_inflight.load(Ordering::Relaxed),
        )
    }
}
