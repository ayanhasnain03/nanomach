use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use std::fs;
use std::path::{Path, PathBuf};

use super::discovery;
use crate::types::IndexStats;

pub fn index_full_simple(root: &Path, db_path: &Path) -> Result<IndexStats> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if db_path.exists() {
        let _ = fs::remove_file(db_path);
    }
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "CREATE TABLE files (
            path TEXT PRIMARY KEY,
            size INTEGER NOT NULL,
            mtime INTEGER NOT NULL,
            content_hash TEXT NOT NULL
        );
        CREATE TABLE symbols (
            name TEXT NOT NULL,
            kind TEXT NOT NULL,
            path TEXT NOT NULL,
            line INTEGER NOT NULL
        );",
    )?;

    let files = discovery::discover_walkdir(root, None)?;
    let mut bytes = 0u64;
    let mut symbols = 0usize;
    let mut indexed = 0usize;

    for file in &files {
        if file.is_binary {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file.path) else {
            continue;
        };
        let hash = {
            use sha2::{Digest, Sha256};
            let mut h = Sha256::new();
            h.update(content.as_bytes());
            hex::encode(h.finalize())
        };
        let mtime = file_mtime(&file.path);
        conn.execute(
            "INSERT INTO files (path, size, mtime, content_hash) VALUES (?1, ?2, ?3, ?4)",
            params![
                file.path.to_string_lossy(),
                file.size as i64,
                mtime,
                hash
            ],
        )?;
        for (line_no, line) in content.lines().enumerate() {
            if let Some(name) = extract_symbol_line(line) {
                let kind = if line.contains("class ") || line.contains("struct ") {
                    "class"
                } else if line.contains("fn ") || line.contains("function ") || line.contains("def ")
                {
                    "function"
                } else {
                    "symbol"
                };
                conn.execute(
                    "INSERT INTO symbols (name, kind, path, line) VALUES (?1, ?2, ?3, ?4)",
                    params![name, kind, file.path.to_string_lossy(), (line_no + 1) as i64],
                )?;
                symbols += 1;
            }
        }
        bytes += file.size;
        indexed += 1;
    }

    Ok(IndexStats {
        files_indexed: indexed,
        symbols,
        bytes_indexed: bytes,
        incremental: false,
    })
}

pub fn index_load_simple(db_path: &Path) -> Result<IndexStats> {
    let conn = Connection::open(db_path).with_context(|| format!("open {}", db_path.display()))?;
    let files_indexed: usize = conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))?;
    let symbols: usize = conn.query_row("SELECT COUNT(*) FROM symbols", [], |r| r.get(0))?;
    let bytes_indexed: i64 = conn
        .query_row("SELECT COALESCE(SUM(size),0) FROM files", [], |r| r.get(0))
        .unwrap_or(0);
    Ok(IndexStats {
        files_indexed,
        symbols,
        bytes_indexed: bytes_indexed as u64,
        incremental: false,
    })
}

fn file_mtime(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn extract_symbol_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    for prefix in [
        "export class ",
        "export function ",
        "class ",
        "function ",
        "pub struct ",
        "pub fn ",
        "fn ",
        "def ",
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn listed_paths(db_path: &Path) -> Result<Vec<PathBuf>> {
    let conn = Connection::open(db_path)?;
    let mut stmt = conn.prepare("SELECT path FROM files ORDER BY path")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows
        .filter_map(|r| r.ok())
        .map(PathBuf::from)
        .collect())
}
