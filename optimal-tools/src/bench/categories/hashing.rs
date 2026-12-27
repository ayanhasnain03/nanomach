use anyhow::Result;
use std::path::Path;

use super::harness::{run_paired, WorkloadOutcome};
use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::{Engine, HashAlgo};
use crate::types::ComparisonResult;

pub fn run(
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    let files: Vec<_> = normal
        .discover(root)?
        .into_iter()
        .filter(|f| !f.is_binary)
        .map(|f| f.path)
        .collect();
    // Cap hashing set for stress profiles to stay within memory budget
    let max_files = match config.profile {
        crate::types::Profile::Stress | crate::types::Profile::Xl => 8_000,
        _ => files.len(),
    };
    let files = files.into_iter().take(max_files).collect::<Vec<_>>();
    let mut out = Vec::new();

    for algo in [HashAlgo::Sha256, HashAlgo::Blake3, HashAlgo::Xxh3] {
        let name = format!("hash_{}", algo.as_str());
        let files_ref = &files;
        out.push(run_paired(
            &name,
            "hashing",
            config,
            files_ref.len(),
            dash,
            normal,
            optimized,
            |_k, eng| {
                let results = eng.hash_files(files_ref, algo)?;
                let bytes: u64 = results.iter().map(|r| r.bytes).sum();
                Ok(WorkloadOutcome::ok(bytes, results.len() as u64))
            },
        )?);
    }

    // Correctness: SHA-256 digests must match across engines
    {
        let sample: Vec<_> = files.iter().take(50).cloned().collect();
        let n = normal.hash_files(&sample, HashAlgo::Sha256)?;
        let o = optimized.hash_files(&sample, HashAlgo::Sha256)?;
        let ok = n == o;
        if let Some(c) = out.first_mut() {
            c.normal.correctness_ok = ok;
            c.optimized.correctness_ok = ok;
            if !ok {
                c.normal
                    .notes
                    .push("SHA-256 digest mismatch between engines".into());
            }
        }
    }

    Ok(out)
}
