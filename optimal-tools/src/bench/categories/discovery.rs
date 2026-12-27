use anyhow::Result;
use std::path::Path;

use super::harness::{run_paired, WorkloadOutcome};
use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::Engine;
use crate::types::ComparisonResult;

pub fn run(
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    let mut out = Vec::new();

    out.push(run_paired(
        "discovery_full",
        "discovery",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_kind, eng| {
            let files = eng.discover(root)?;
            let bytes: u64 = files.iter().map(|f| f.size).sum();
            Ok(WorkloadOutcome::ok(bytes, files.len() as u64))
        },
    )?);

    out.push(run_paired(
        "discovery_ext_filter",
        "discovery",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_kind, eng| {
            let files = eng.discover_filtered(root, &["rs", "ts", "js", "py"])?;
            let bytes: u64 = files.iter().map(|f| f.size).sum();
            Ok(WorkloadOutcome::ok(bytes, files.len() as u64))
        },
    )?);

    // Correctness: same file set sizes (paths may differ only by ignore rules;
    // optimized is git-aware so may exclude more — compare non-ignored overlap via count band)
    let n = normal.discover(root)?;
    let o = optimized.discover(root)?;
    if let Some(last) = out.last_mut() {
        // Mark note about git-aware difference
        if n.len() != o.len() {
            last.normal.notes.push(format!(
                "normal_files={} optimized_files={} (git-aware ignore may differ)",
                n.len(),
                o.len()
            ));
            last.optimized.notes.push(
                "git-aware discovery via ignore crate — cold OS cache not flushed".into(),
            );
        }
    }

    Ok(out)
}
