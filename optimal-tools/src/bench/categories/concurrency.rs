use anyhow::Result;
use crossbeam_channel::bounded;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use super::harness::{run_paired, WorkloadOutcome};
use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::{Engine, HashAlgo, SearchQuery};
use crate::types::ComparisonResult;

pub fn run(
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    let mut out = Vec::new();
    let files: Vec<_> = normal
        .discover(root)?
        .into_iter()
        .filter(|f| !f.is_binary)
        .map(|f| f.path)
        .take(500)
        .collect();
    let files = Arc::new(files);

    for agents in [1usize, 2, 4, 8, 16] {
        let name = format!("concurrent_agents_{agents}");
        let files_c = Arc::clone(&files);
        let root_owned = root.to_path_buf();
        out.push(run_paired(
            &name,
            "concurrency",
            config,
            agents,
            dash,
            normal,
            optimized,
            |_k, eng| {
                // Note: Engine trait object is Sync; share via pointer for workload.
                // We cannot clone trait objects — run identical task types via channels.
                let failures = Arc::new(AtomicU64::new(0));
                let completed = Arc::new(AtomicU64::new(0));
                let (tx, rx) = bounded::<usize>(config.limits.max_queued_tasks);
                let task_count = agents * 4;

                // Pre-generate task ids
                for i in 0..task_count {
                    tx.send(i % 3).ok();
                }
                drop(tx);

                let t0 = Instant::now();
                let workers = agents.min(config.limits.max_worker_threads).max(1);

                // For safety with &dyn Engine across threads, execute tasks on this thread
                // with a worker pool simulation using scoped threads when possible.
                // Engine is Sync, so we can use std::thread::scope.
                thread::scope(|scope| {
                    for _ in 0..workers {
                        let rx = rx.clone();
                        let failures = Arc::clone(&failures);
                        let completed = Arc::clone(&completed);
                        let files = Arc::clone(&files_c);
                        let root = root_owned.as_path();
                        scope.spawn(move || {
                            while let Ok(task) = rx.recv() {
                                let res = match task {
                                    0 => eng
                                        .search(root, &SearchQuery::exact("KloudEngine"))
                                        .map(|_| ()),
                                    1 => eng
                                        .hash_files(&files[..files.len().min(50)], HashAlgo::Blake3)
                                        .map(|_| ()),
                                    _ => eng.discover_filtered(root, &["rs", "ts"]).map(|_| ()),
                                };
                                if res.is_err() {
                                    failures.fetch_add(1, Ordering::Relaxed);
                                } else {
                                    completed.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        });
                    }
                });

                let elapsed = t0.elapsed();
                let done = completed.load(Ordering::Relaxed);
                let fail = failures.load(Ordering::Relaxed);
                Ok(WorkloadOutcome {
                    bytes: done * 1024,
                    files: done,
                    errors: fail,
                    correctness_ok: fail == 0,
                    cache_hit_ratio: None,
                    notes: vec![
                        format!("agents={agents}"),
                        format!("queue_tasks={task_count}"),
                        format!("wall_ms={}", elapsed.as_millis()),
                    ],
                })
            },
        )?);
    }

    Ok(out)
}
