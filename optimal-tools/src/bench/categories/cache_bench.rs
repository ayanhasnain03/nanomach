use anyhow::Result;
use std::path::Path;

use super::harness::{run_paired, WorkloadOutcome};
use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::{Engine, SearchQuery};
use crate::types::ComparisonResult;

pub fn run(
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    let mut out = Vec::new();
    let pattern = "KloudEngine";

    // Cold cache
    normal.clear_cache();
    optimized.clear_cache();
    out.push(run_paired(
        "cache_cold_search",
        "cache",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let hits = eng.search(root, &SearchQuery::exact(pattern))?;
            let (h, m) = eng.cache_stats();
            let ratio = if h + m > 0 {
                Some(h as f64 / (h + m) as f64)
            } else {
                Some(0.0)
            };
            Ok(WorkloadOutcome {
                bytes: hits.len() as u64 * 64,
                files: hits.len() as u64,
                errors: 0,
                correctness_ok: true,
                cache_hit_ratio: ratio,
                notes: vec!["cold cache (engine-level); OS page cache not flushed".into()],
            })
        },
    )?);

    // Warm / repeated
    out.push(run_paired(
        "cache_warm_repeated",
        "cache",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            let q = SearchQuery::exact(pattern);
            let _ = eng.search(root, &q)?;
            let _ = eng.search(root, &q)?;
            let hits = eng.search(root, &q)?;
            let (h, m) = eng.cache_stats();
            let ratio = if h + m > 0 {
                Some(h as f64 / (h + m) as f64)
            } else {
                None
            };
            Ok(WorkloadOutcome {
                bytes: hits.len() as u64 * 64,
                files: hits.len() as u64,
                errors: 0,
                correctness_ok: true,
                cache_hit_ratio: ratio,
                notes: vec![],
            })
        },
    )?);

    Ok(out)
}
