use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

use super::harness::{run_paired, WorkloadOutcome};
use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::Engine;
use crate::types::{ComparisonResult, EditOp};

pub fn run(
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    let work = config.work_root.join("editing");
    fs::create_dir_all(&work)?;
    let mut out = Vec::new();

    for (label, count) in [
        ("edit_1", 1usize),
        ("edit_10", 10),
        ("edit_50", 50),
        ("edit_100", 100),
        ("edit_500", 500),
    ] {
        // Fresh sandbox per batch size so both engines get identical patch inputs
        let sandbox = work.join(label);
        prepare_edit_sandbox(root, &sandbox, count.max(20))?;
        let ops = build_ops(&sandbox, count)?;

        // Clone sandbox for each engine run inside workload
        let ops_c = ops.clone();
        let sandbox_c = sandbox.clone();
        out.push(run_paired(
            label,
            "editing",
            config,
            count,
            dash,
            normal,
            optimized,
            |kind, eng| {
                let eng_dir = sandbox_c.join(kind.as_str());
                if eng_dir.exists() {
                    let _ = fs::remove_dir_all(&eng_dir);
                }
                copy_dir(&sandbox_c.join("base"), &eng_dir)?;
                let mut local_ops = ops_c.clone();
                for op in &mut local_ops {
                    let rel = op.path.strip_prefix(sandbox_c.join("base")).unwrap_or(&op.path);
                    op.path = eng_dir.join(rel);
                    // Refresh hash for sandbox copy
                    if let Ok(data) = fs::read(&op.path) {
                        let mut h = Sha256::new();
                        h.update(&data);
                        op.expected_hash = Some(hex::encode(h.finalize()));
                    }
                }
                let results = eng.apply_edits(&local_ops)?;
                let ok = results.iter().filter(|r| r.success).count();
                let conflicts = results.iter().filter(|r| r.conflict).count();
                let bytes: u64 = results.iter().map(|r| r.bytes_written).sum();
                Ok(WorkloadOutcome {
                    bytes,
                    files: ok as u64,
                    errors: (results.len() - ok) as u64,
                    correctness_ok: conflicts == 0 && ok == local_ops.len(),
                    cache_hit_ratio: None,
                    notes: vec![],
                })
            },
        )?);
    }

    // Conflict detection
    {
        let sandbox = work.join("conflict");
        prepare_edit_sandbox(root, &sandbox, 5)?;
        let base = sandbox.join("base");
        let mut ops = build_ops(&sandbox, 1)?;
        if let Some(op) = ops.first_mut() {
            op.path = base.join(
                op.path
                    .file_name()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("x.rs")),
            );
            // Wrong expected hash
            op.expected_hash = Some("deadbeef".into());
            // Fix path to an actual file
            if let Some(f) = first_text_file(&base) {
                op.path = f;
                op.find = "//".into();
                op.replace = "// patched".into();
                op.expected_hash = Some("0000".into());
            }
        }
        let n = normal.apply_edits(&ops)?;
        let o = optimized.apply_edits(&ops)?;
        let ok = n.iter().any(|r| r.conflict) && o.iter().any(|r| r.conflict);
        if let Some(c) = out.first_mut() {
            if !ok {
                c.normal.notes.push("conflict detection check failed".into());
            }
            c.normal.correctness_ok &= ok;
            c.optimized.correctness_ok &= ok;
        }
    }

    Ok(out)
}

fn prepare_edit_sandbox(src: &Path, dst: &Path, n: usize) -> Result<()> {
    let base = dst.join("base");
    if base.exists() {
        fs::remove_dir_all(dst)?;
    }
    fs::create_dir_all(&base)?;
    let mut copied = 0usize;
    for entry in walkdir::WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        if !matches!(ext, "rs" | "ts" | "js" | "py" | "md") {
            continue;
        }
        let target = base.join(format!("f_{copied}.{ext}"));
        fs::copy(entry.path(), &target)?;
        copied += 1;
        if copied >= n {
            break;
        }
    }
    Ok(())
}

fn build_ops(sandbox: &Path, n: usize) -> Result<Vec<EditOp>> {
    let base = sandbox.join("base");
    let mut ops = Vec::new();
    for entry in walkdir::WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let content = fs::read_to_string(&path).unwrap_or_default();
        let find = if content.contains("searchPattern") {
            "searchPattern".to_string()
        } else if let Some(line) = content.lines().next() {
            line.chars().take(12).collect::<String>()
        } else {
            continue;
        };
        if find.is_empty() || !content.contains(&find) {
            continue;
        }
        let mut h = Sha256::new();
        h.update(content.as_bytes());
        ops.push(EditOp {
            path,
            find: find.clone(),
            replace: format!("{find}_EDITED"),
            expected_hash: Some(hex::encode(h.finalize())),
        });
        if ops.len() >= n {
            break;
        }
    }
    Ok(ops)
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in walkdir::WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        let rel = entry.path().strip_prefix(src).unwrap();
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn first_text_file(root: &Path) -> Option<PathBuf> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
        .find(|e| e.file_type().is_file())
        .map(|e| e.path().to_path_buf())
}
