use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

use crate::types::{EditOp, EditResult};

/// Sequential edits with content-hash checks, atomic write, and rollback.
pub fn apply_edits_sequential(ops: &[EditOp]) -> Result<Vec<EditResult>> {
    let mut results = Vec::with_capacity(ops.len());
    for op in ops {
        results.push(apply_one(op)?);
    }
    Ok(results)
}

fn apply_one(op: &EditOp) -> Result<EditResult> {
    let path = &op.path;
    let original = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            return Ok(EditResult {
                path: path.clone(),
                success: false,
                conflict: false,
                rolled_back: false,
                bytes_written: 0,
                message: format!("read failed: {e}"),
            });
        }
    };

    if let Some(expected) = &op.expected_hash {
        let actual = sha256_hex(original.as_bytes());
        if &actual != expected {
            return Ok(EditResult {
                path: path.clone(),
                success: false,
                conflict: true,
                rolled_back: false,
                bytes_written: 0,
                message: "content-hash conflict".into(),
            });
        }
    }

    if !original.contains(&op.find) {
        return Ok(EditResult {
            path: path.clone(),
            success: false,
            conflict: false,
            rolled_back: false,
            bytes_written: 0,
            message: "pattern not found".into(),
        });
    }

    let updated = original.replacen(&op.find, &op.replace, 1);
    let backup = format!("{}.kloudbak", path.display());
    fs::write(&backup, &original)?;

    match atomic_write(path, updated.as_bytes()) {
        Ok(()) => {
            let _ = fs::remove_file(&backup);
            Ok(EditResult {
                path: path.clone(),
                success: true,
                conflict: false,
                rolled_back: false,
                bytes_written: updated.len() as u64,
                message: "ok".into(),
            })
        }
        Err(e) => {
            // Rollback
            let _ = fs::write(path, &original);
            let _ = fs::remove_file(&backup);
            Ok(EditResult {
                path: path.clone(),
                success: false,
                conflict: false,
                rolled_back: true,
                bytes_written: 0,
                message: format!("write failed, rolled back: {e}"),
            })
        }
    }
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("kloudtmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}

#[allow(dead_code)]
pub fn content_hash(path: &Path) -> Result<String> {
    let data = fs::read(path)?;
    Ok(sha256_hex(&data))
}
