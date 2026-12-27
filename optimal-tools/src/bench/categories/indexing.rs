use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};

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
    let work = config.work_root.join("indexing");
    fs::create_dir_all(&work)?;
    let mut out = Vec::new();

    let normal_db = work.join("normal_full.db");
    let opt_db = work.join("opt_full.db");

    out.push(run_paired(
        "index_cold_full",
        "indexing",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |kind, eng| {
            let db = match kind {
                crate::types::EngineKind::Normal => &normal_db,
                crate::types::EngineKind::Optimized => &opt_db,
            };
            let _ = fs::remove_file(db);
            let stats = eng.index_full(root, db)?;
            Ok(WorkloadOutcome::ok(
                stats.bytes_indexed,
                stats.files_indexed as u64,
            ))
        },
    )?);

    // Ensure DBs exist for warm load
    if !normal_db.exists() {
        let _ = normal.index_full(root, &normal_db)?;
    }
    if !opt_db.exists() {
        let _ = optimized.index_full(root, &opt_db)?;
    }

    out.push(run_paired(
        "index_warm_load",
        "indexing",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |kind, eng| {
            let db = match kind {
                crate::types::EngineKind::Normal => &normal_db,
                crate::types::EngineKind::Optimized => &opt_db,
            };
            let stats = eng.index_load(db)?;
            Ok(WorkloadOutcome::ok(
                stats.bytes_indexed,
                stats.files_indexed as u64,
            ))
        },
    )?);

    // Incremental: modify N files in a temp copy to avoid touching dataset permanently
    let sandbox = work.join("sandbox_repo");
    prepare_sandbox(root, &sandbox, 1200)?;

    for (label, count) in [("incr_1", 1usize), ("incr_100", 100), ("incr_1000", 1000)] {
        let changed = pick_files(&sandbox, count)?;
        // Touch files
        for p in &changed {
            let mut c = fs::read_to_string(p).unwrap_or_default();
            c.push_str("\n// incr marker\n");
            let _ = fs::write(p, c);
        }
        let n_db = work.join(format!("normal_{label}.db"));
        let o_db = work.join(format!("opt_{label}.db"));
        // Seed indexes
        let _ = normal.index_full(&sandbox, &n_db)?;
        let _ = optimized.index_full(&sandbox, &o_db)?;

        let changed_c = changed.clone();
        out.push(run_paired(
            label,
            "indexing",
            config,
            count,
            dash,
            normal,
            optimized,
            |kind, eng| {
                let db = match kind {
                    crate::types::EngineKind::Normal => &n_db,
                    crate::types::EngineKind::Optimized => &o_db,
                };
                let stats = eng.index_incremental(&sandbox, db, &changed_c, &[])?;
                Ok(WorkloadOutcome {
                    bytes: stats.bytes_indexed,
                    files: stats.files_indexed as u64,
                    errors: 0,
                    correctness_ok: true,
                    cache_hit_ratio: None,
                    notes: vec![format!("incremental={}", stats.incremental)],
                })
            },
        )?);
    }

    Ok(out)
}

fn prepare_sandbox(src: &Path, dst: &Path, max_files: usize) -> Result<()> {
    if dst.exists() {
        fs::remove_dir_all(dst)?;
    }
    fs::create_dir_all(dst)?;
    let mut copied = 0usize;
    for entry in walkdir::WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(src).unwrap();
        let target = dst.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(entry.path(), &target)?;
        copied += 1;
        if copied >= max_files {
            break;
        }
    }
    Ok(())
}

fn pick_files(root: &Path, n: usize) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("bin") {
                continue;
            }
            files.push(p.to_path_buf());
            if files.len() >= n {
                break;
            }
        }
    }
    Ok(files)
}
