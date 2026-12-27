use anyhow::Result;
use std::path::Path;
use std::time::Instant;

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
    let focus = "KloudEngine";
    let max_tokens = 8_000;

    out.push(run_paired(
        "context_prepare",
        "context",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            let t0 = Instant::now();
            let bundle = eng.prepare_context(root, focus, max_tokens)?;
            let elapsed = t0.elapsed().as_secs_f64().max(1e-9);
            let tokens_per_sec = bundle.estimated_tokens as f64 / elapsed;
            Ok(WorkloadOutcome {
                bytes: bundle.bytes,
                files: bundle.files.len() as u64,
                errors: 0,
                correctness_ok: true,
                cache_hit_ratio: None,
                notes: vec![
                    format!("tokens_per_sec={tokens_per_sec:.1}"),
                    "AI generation not included — context prep only".into(),
                ],
            })
        },
    )?);

    Ok(out)
}
