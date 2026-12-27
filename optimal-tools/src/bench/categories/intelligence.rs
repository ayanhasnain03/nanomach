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
    let files: Vec<_> = normal
        .discover_filtered(root, &["rs", "ts", "js", "py"])?
        .into_iter()
        .map(|f| f.path)
        .take(match config.profile {
            crate::types::Profile::Small => 200,
            crate::types::Profile::Medium => 500,
            crate::types::Profile::Large => 800,
            crate::types::Profile::Xl => 1200,
            crate::types::Profile::Stress => 1500,
        })
        .collect();

    let mut out = Vec::new();

    out.push(run_paired(
        "parse_symbols_full",
        "intelligence",
        config,
        files.len(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            let syms = eng.parse_symbols(&files)?;
            Ok(WorkloadOutcome::ok(
                syms.len() as u64 * 64,
                files.len() as u64,
            ))
        },
    )?);

    out.push(run_paired(
        "symbol_lookup",
        "intelligence",
        config,
        files.len(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            let hits = eng.lookup_symbol(root, "KloudEngine")?;
            Ok(WorkloadOutcome {
                bytes: hits.len() as u64 * 64,
                files: hits.len() as u64,
                errors: 0,
                correctness_ok: true,
                cache_hit_ratio: None,
                notes: vec![
                    "Symbol extraction via Tree-sitter + regex fallback; not LSP-backed reference accuracy".into(),
                ],
            })
        },
    )?);

    // Name-set overlap as soft correctness (Tree-sitter vs regex may differ on broken files)
    {
        let sample: Vec<_> = files.iter().take(40).cloned().collect();
        let n: std::collections::HashSet<_> = normal
            .parse_symbols(&sample)?
            .into_iter()
            .map(|s| (s.path, s.name, s.kind))
            .collect();
        let o: std::collections::HashSet<_> = optimized
            .parse_symbols(&sample)?
            .into_iter()
            .map(|s| (s.path, s.name, s.kind))
            .collect();
        let inter = n.intersection(&o).count();
        let union = n.union(&o).count().max(1);
        let overlap = inter as f64 / union as f64;
        if let Some(c) = out.first_mut() {
            c.normal.notes.push(format!(
                "symbol_jaccard={overlap:.3} (syntax-error files may diverge)"
            ));
            c.optimized.correctness_ok = overlap >= 0.85;
            c.normal.correctness_ok = overlap >= 0.85;
        }
    }

    Ok(out)
}
