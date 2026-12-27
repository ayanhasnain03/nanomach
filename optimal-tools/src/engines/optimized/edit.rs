//! Fast write path: draft/safe/durable modes, wide sequential fast-path,
//! single-hash CAS, sidecar undo under `.kloud/undo/`, compact journal.

use anyhow::Result;
use blake3;
use crossbeam_channel::{bounded, unbounded};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::{ResourceLimits, WriteMode};
use crate::types::{EditOp, EditResult};

/// Apply edits with:
/// - sequential fast-path for disk-bound small/medium batches
/// - 2–4 workers max (NTFS-friendly)
/// - per-path in-memory batching (one read/write per file)
/// - WriteMode controls backup / journal / fsync cost
pub fn apply_edits_pooled(ops: &[EditOp], limits: &ResourceLimits) -> Result<Vec<EditResult>> {
    if ops.is_empty() {
        return Ok(Vec::new());
    }

    let mode = limits.write_mode;
    let mut by_path: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (i, op) in ops.iter().enumerate() {
        by_path.entry(op.path.clone()).or_default().push(i);
    }

    // Disk-bound small/medium batches: sequential beats a thread pool on Windows.
    if by_path.len() <= 64 {
        return Ok(apply_grouped_sequential(ops, &by_path, mode));
    }

    let results: Arc<Mutex<Vec<Option<EditResult>>>> =
        Arc::new(Mutex::new((0..ops.len()).map(|_| None).collect()));
    let ops_arc = Arc::new(ops.to_vec());

    let workers = limits
        .max_concurrent_edits
        .min(by_path.len())
        .clamp(1, 4);

    let (job_tx, job_rx) = bounded::<(PathBuf, Vec<usize>)>(limits.max_queued_tasks);
    let (done_tx, done_rx) = unbounded::<()>();

    let mut handles = Vec::new();
    for _ in 0..workers {
        let job_rx = job_rx.clone();
        let done_tx = done_tx.clone();
        let ops_c = Arc::clone(&ops_arc);
        let results = Arc::clone(&results);
        handles.push(thread::spawn(move || {
            while let Ok((path, indices)) = job_rx.recv() {
                let path_ops: Vec<EditOp> = indices.iter().map(|&i| ops_c[i].clone()).collect();
                let path_results = apply_path_batch(&path, &path_ops, mode);
                {
                    let mut guard = results.lock();
                    for (i, res) in indices.iter().zip(path_results.into_iter()) {
                        guard[*i] = Some(res);
                    }
                }
                let _ = done_tx.send(());
            }
        }));
    }
    drop(job_rx);
    drop(done_tx);

    // Durable multi-path: compact line journal (not pretty JSON).
    let journal = if mode.wants_journal() && by_path.len() > 1 {
        Some(begin_journal(&by_path)?)
    } else {
        None
    };

    let groups = by_path.len();
    for (path, indices) in by_path {
        job_tx.send((path, indices))?;
    }
    drop(job_tx);

    for _ in 0..groups {
        let _ = done_rx.recv();
    }
    for h in handles {
        let _ = h.join();
    }

    let locked = results.lock();
    let out: Vec<EditResult> = locked
        .iter()
        .cloned()
        .map(|r| {
            r.unwrap_or(EditResult {
                path: PathBuf::new(),
                success: false,
                conflict: false,
                rolled_back: false,
                bytes_written: 0,
                message: "missing result".into(),
            })
        })
        .collect();

    if let Some(j) = journal {
        let any_hard_fail = out.iter().any(|r| !r.success && !r.conflict && r.rolled_back);
        if any_hard_fail {
            rollback_journal(&j);
        } else {
            finish_journal(&j, mode.wants_fsync());
        }
    }

    Ok(out)
}

fn apply_grouped_sequential(
    ops: &[EditOp],
    by_path: &HashMap<PathBuf, Vec<usize>>,
    mode: WriteMode,
) -> Vec<EditResult> {
    let mut out = vec![
        EditResult {
            path: PathBuf::new(),
            success: false,
            conflict: false,
            rolled_back: false,
            bytes_written: 0,
            message: String::new(),
        };
        ops.len()
    ];
    for (path, indices) in by_path {
        let path_ops: Vec<EditOp> = indices.iter().map(|&i| ops[i].clone()).collect();
        let path_results = apply_path_batch(path, &path_ops, mode);
        for (i, res) in indices.iter().zip(path_results.into_iter()) {
            out[*i] = res;
        }
    }
    out
}

/// Apply all ops for one path with a single read → multi-span → single atomic write.
fn apply_path_batch(path: &Path, ops: &[EditOp], mode: WriteMode) -> Vec<EditResult> {
    if ops.is_empty() {
        return Vec::new();
    }

    let original = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            return ops
                .iter()
                .map(|op| EditResult {
                    path: op.path.clone(),
                    success: false,
                    conflict: false,
                    rolled_back: false,
                    bytes_written: 0,
                    message: format!("read failed: {e}"),
                })
                .collect();
        }
    };

    // Prefer blake3; compute sha256 only when an expected hash doesn't match blake3.
    let orig_blake = blake3::hash(original.as_bytes()).to_hex().to_string();
    let mut orig_sha: Option<String> = None;
    let mut current = original.clone();
    let mut current_blake = orig_blake.clone();
    let mut current_sha: Option<String> = None;
    let mut results = Vec::with_capacity(ops.len());
    let mut dirty = false;

    for op in ops {
        if let Some(expected) = &op.expected_hash {
            let ok_now = expected == &current_blake
                || expected == &orig_blake
                || {
                    if current_sha.is_none() && expected.len() == 64 {
                        current_sha = Some(sha256_hex(current.as_bytes()));
                    }
                    if orig_sha.is_none() && expected.len() == 64 {
                        orig_sha = Some(sha256_hex(original.as_bytes()));
                    }
                    current_sha.as_deref() == Some(expected.as_str())
                        || orig_sha.as_deref() == Some(expected.as_str())
                };
            if !ok_now {
                results.push(EditResult {
                    path: path.to_path_buf(),
                    success: false,
                    conflict: true,
                    rolled_back: false,
                    bytes_written: 0,
                    message: "content-hash conflict".into(),
                });
                continue;
            }
        }

        if let Some(idx) = current.find(&op.find) {
            let mut next =
                String::with_capacity(current.len() - op.find.len() + op.replace.len());
            next.push_str(&current[..idx]);
            next.push_str(&op.replace);
            next.push_str(&current[idx + op.find.len()..]);
            current = next;
            current_blake = blake3::hash(current.as_bytes()).to_hex().to_string();
            current_sha = None; // invalidate cached sha after mutate
            dirty = true;
            results.push(EditResult {
                path: path.to_path_buf(),
                success: true,
                conflict: false,
                rolled_back: false,
                bytes_written: 0,
                message: "ok".into(),
            });
        } else {
            results.push(EditResult {
                path: path.to_path_buf(),
                success: false,
                conflict: false,
                rolled_back: false,
                bytes_written: 0,
                message: "pattern not found".into(),
            });
        }
    }

    if !dirty {
        return results;
    }

    let backup = if mode.wants_backup() {
        match write_sidecar_backup(path, original.as_bytes()) {
            Ok(p) => Some(p),
            Err(_) => {
                return results
                    .into_iter()
                    .map(|mut r| {
                        if r.success {
                            r.success = false;
                            r.message = "backup failed".into();
                        }
                        r
                    })
                    .collect();
            }
        }
    } else {
        None
    };

    match atomic_write(path, current.as_bytes(), mode.wants_fsync()) {
        Ok(()) => {
            let nbytes = current.len() as u64;
            for r in &mut results {
                if r.success {
                    r.bytes_written = nbytes;
                }
            }
            if let Some(b) = backup {
                // Keep durable backups until explicit cleanup; safe mode drops immediately.
                if !mode.wants_journal() {
                    let _ = fs::remove_file(&b);
                }
            }
            results
        }
        Err(e) => {
            let _ = fs::write(path, &original);
            if let Some(b) = backup {
                let _ = fs::remove_file(&b);
            }
            results
                .into_iter()
                .map(|mut r| {
                    if r.message == "ok" {
                        r.success = false;
                        r.rolled_back = true;
                        r.bytes_written = 0;
                        r.message = format!("write failed, rolled back: {e}");
                    }
                    r
                })
                .collect()
        }
    }
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}

/// Undo sidecars live under `<parent>/.kloud/undo/` — outside normal source watch noise
/// when `.kloud` is gitignored (synthetic datasets already ignore tooling dirs).
fn write_sidecar_backup(path: &Path, data: &[u8]) -> Result<PathBuf> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let undo = parent.join(".kloud").join("undo");
    fs::create_dir_all(&undo)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let backup = undo.join(format!("{name}.{stamp}.bak"));
    write_bytes(&backup, data, false)?;
    Ok(backup)
}

fn atomic_write(path: &Path, data: &[u8], fsync: bool) -> Result<()> {
    let tmp = path.with_extension("kloudtmp");
    write_bytes(&tmp, data, fsync)?;
    fs::rename(&tmp, path)?;
    if fsync {
        // Best-effort directory fsync is platform-specific; file sync already done.
        if let Ok(f) = File::open(path) {
            let _ = f.sync_data();
        }
    }
    Ok(())
}

fn write_bytes(path: &Path, data: &[u8], fsync: bool) -> Result<()> {
    let mut f = File::create(path)?;
    f.write_all(data)?;
    if fsync {
        f.sync_data()?;
    }
    Ok(())
}

struct JournalHandle {
    path: PathBuf,
    entries: Vec<(PathBuf, PathBuf)>, // (target, backup)
}

fn begin_journal(by_path: &HashMap<PathBuf, Vec<usize>>) -> Result<JournalHandle> {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join("kloud_txn");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.txn"));
    let mut entries = Vec::with_capacity(by_path.len());
    let mut lines = String::with_capacity(by_path.len() * 128);
    for p in by_path.keys() {
        let bak = p.with_extension("kloudbak"); // legacy marker in journal line; real bak is sidecar
        // Prefer recording the path; rollback uses sidecar if present else in-tree bak.
        lines.push_str(&format!("{}\t{}\n", p.display(), bak.display()));
        entries.push((p.clone(), bak));
    }
    write_bytes(&path, lines.as_bytes(), false)?;
    Ok(JournalHandle { path, entries })
}

fn rollback_journal(j: &JournalHandle) {
    for (target, bak) in &j.entries {
        // Prefer sidecar undo files if any; fall back to in-tree bak.
        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        let undo = parent.join(".kloud").join("undo");
        let restored = if bak.exists() {
            fs::copy(bak, target).is_ok()
        } else if undo.is_dir() {
            // Best-effort: newest matching bak
            let stem = target.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let mut candidates: Vec<_> = fs::read_dir(&undo)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.starts_with(stem))
                })
                .collect();
            candidates.sort();
            if let Some(last) = candidates.pop() {
                fs::copy(&last, target).is_ok()
            } else {
                false
            }
        } else {
            false
        };
        let _ = restored;
        let _ = fs::remove_file(bak);
    }
    let _ = fs::remove_file(&j.path);
}

fn finish_journal(j: &JournalHandle, fsync: bool) {
    for (target, bak) in &j.entries {
        let _ = fs::remove_file(bak);
        // Also clear durable sidecars for this target.
        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        let undo = parent.join(".kloud").join("undo");
        if let Ok(rd) = fs::read_dir(&undo) {
            let stem = target.file_name().and_then(|s| s.to_str()).unwrap_or("");
            for ent in rd.flatten() {
                let p = ent.path();
                if p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with(stem))
                {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }
    if fsync {
        if let Ok(f) = File::open(&j.path) {
            let _ = f.sync_data();
        }
    }
    let _ = fs::remove_file(&j.path);
}
