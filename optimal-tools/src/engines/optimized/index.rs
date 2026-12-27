use anyhow::{Context, Result};
use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};

use super::cache::ContentCache;
use super::discovery;
use super::symbols::SymbolMap;
use crate::config::ResourceLimits;
use crate::types::{IndexStats, SymbolInfo};

pub fn index_full_wal(
    root: &Path,
    db_path: &Path,
    limits: &ResourceLimits,
    _cache: &ContentCache,
    symbols_out: Option<&SymbolMap>,
) -> Result<IndexStats> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if db_path.exists() {
        let _ = fs::remove_file(db_path);
        let _ = fs::remove_file(format!("{}-wal", db_path.display()));
        let _ = fs::remove_file(format!("{}-shm", db_path.display()));
    }

    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA temp_store=MEMORY;
         PRAGMA cache_size=-64000;
         CREATE TABLE files (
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
         );
         CREATE INDEX idx_symbols_name ON symbols(name);
         CREATE VIRTUAL TABLE symbols_fts USING fts5(
            name,
            kind UNINDEXED,
            path UNINDEXED,
            line UNINDEXED,
            tokenize = 'unicode61'
         );",
    )?;

    let files = discovery::discover_parallel(root, None, limits)?;
    let text: Vec<_> = files.into_iter().filter(|f| !f.is_binary).collect();

    // Precompute rows in parallel
    let rows: Vec<_> = text
        .par_iter()
        .filter_map(|file| {
            let content = fs::read_to_string(&file.path).ok()?;
            let hash = blake3::hash(content.as_bytes()).to_hex().to_string();
            let mtime = file_mtime(&file.path);
            let mut syms = Vec::new();
            for (line_no, line) in content.lines().enumerate() {
                if let Some((name, kind)) = extract_symbol(line) {
                    syms.push((name, kind, line_no + 1));
                }
            }
            Some((
                file.path.to_string_lossy().to_string(),
                file.size,
                mtime,
                hash,
                syms,
            ))
        })
        .collect();

    let tx = conn.unchecked_transaction()?;
    let mut files_indexed = 0usize;
    let mut symbols = 0usize;
    let mut bytes = 0u64;

    // Batched inserts
    {
        let mut file_stmt = tx.prepare(
            "INSERT INTO files (path, size, mtime, content_hash) VALUES (?1, ?2, ?3, ?4)",
        )?;
        let mut sym_stmt =
            tx.prepare("INSERT INTO symbols (name, kind, path, line) VALUES (?1, ?2, ?3, ?4)")?;
        let mut fts_stmt = tx.prepare(
            "INSERT INTO symbols_fts (name, kind, path, line) VALUES (?1, ?2, ?3, ?4)",
        )?;

        for (path, size, mtime, hash, syms) in &rows {
            file_stmt.execute(params![path, *size as i64, mtime, hash])?;
            for (name, kind, line) in syms {
                sym_stmt.execute(params![name, kind, path, *line as i64])?;
                fts_stmt.execute(params![name, kind, path, *line as i64])?;
                symbols += 1;
            }
            files_indexed += 1;
            bytes += size;
        }
    }
    tx.commit()?;

    if let Some(map) = symbols_out {
        let mut all = Vec::with_capacity(symbols);
        for (path, _size, _mtime, _hash, syms) in &rows {
            for (name, kind, line) in syms {
                all.push(SymbolInfo {
                    name: name.clone(),
                    kind: kind.clone(),
                    path: PathBuf::from(path),
                    line: *line,
                    column: 1,
                });
            }
        }
        map.clear();
        map.insert_many(all);
    }

    let stats = IndexStats {
        files_indexed,
        symbols,
        bytes_indexed: bytes,
        incremental: false,
    };
    if let Some(map) = symbols_out {
        map.cache_db_stats(db_path, stats.clone());
    }
    Ok(stats)
}

pub fn index_load(db_path: &Path, symbols: Option<&SymbolMap>) -> Result<IndexStats> {
    // Fast path only when the in-memory map is already hydrated for this DB.
    if let Some(map) = symbols {
        if !map.is_empty() {
            if let Some(cached) = map.warm_db_stats(db_path) {
                return Ok(cached);
            }
        }
    }
    let conn = Connection::open(db_path).with_context(|| format!("open {}", db_path.display()))?;
    let files_indexed: usize = conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))?;
    let symbols_n: usize = conn.query_row("SELECT COUNT(*) FROM symbols", [], |r| r.get(0))?;
    let bytes_indexed: i64 = conn
        .query_row("SELECT COALESCE(SUM(size),0) FROM files", [], |r| r.get(0))
        .unwrap_or(0);
    let stats = IndexStats {
        files_indexed,
        symbols: symbols_n,
        bytes_indexed: bytes_indexed as u64,
        incremental: false,
    };
    if let Some(map) = symbols {
        if map.is_empty() && symbols_n > 0 {
            let mut stmt = conn
                .prepare("SELECT name, kind, path, line FROM symbols")
                .with_context(|| format!("prepare symbols {}", db_path.display()))?;
            let rows = stmt.query_map([], |r| {
                Ok(SymbolInfo {
                    name: r.get(0)?,
                    kind: r.get(1)?,
                    path: PathBuf::from(r.get::<_, String>(2)?),
                    line: r.get::<_, i64>(3)? as usize,
                    column: 1,
                })
            })?;
            let mut all = Vec::with_capacity(symbols_n);
            for row in rows {
                all.push(row?);
            }
            map.insert_many(all);
        }
        map.cache_db_stats(db_path, stats.clone());
    }
    Ok(stats)
}

pub fn index_incremental(
    _root: &Path,
    db_path: &Path,
    changed: &[PathBuf],
    deleted: &[PathBuf],
    _limits: &ResourceLimits,
    cache: &ContentCache,
    symbols_out: Option<&SymbolMap>,
) -> Result<IndexStats> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;

    let tx = conn.unchecked_transaction()?;
    for path in deleted {
        let p = path.to_string_lossy();
        tx.execute("DELETE FROM files WHERE path = ?1", params![p.as_ref()])?;
        tx.execute("DELETE FROM symbols WHERE path = ?1", params![p.as_ref()])?;
        let _ = tx.execute("DELETE FROM symbols_fts WHERE path = ?1", params![p.as_ref()]);
        cache.invalidate_path(p.as_ref());
        if let Some(map) = symbols_out {
            map.remove_path(path);
        }
    }

    for path in changed {
        let p = path.to_string_lossy().to_string();
        tx.execute("DELETE FROM files WHERE path = ?1", params![&p])?;
        tx.execute("DELETE FROM symbols WHERE path = ?1", params![&p])?;
        let _ = tx.execute("DELETE FROM symbols_fts WHERE path = ?1", params![&p]);
        cache.invalidate_path(&p);

        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let meta = fs::metadata(path)?;
        let hash = blake3::hash(content.as_bytes()).to_hex().to_string();
        let mtime = file_mtime(path);
        tx.execute(
            "INSERT INTO files (path, size, mtime, content_hash) VALUES (?1, ?2, ?3, ?4)",
            params![&p, meta.len() as i64, mtime, hash],
        )?;
        // Ensure FTS exists on older DBs upgraded in place.
        let _ = tx.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS symbols_fts USING fts5(
                name, kind UNINDEXED, path UNINDEXED, line UNINDEXED, tokenize = 'unicode61'
            );",
        );
        let mut mem_syms = Vec::new();
        for (line_no, line) in content.lines().enumerate() {
            if let Some((name, kind)) = extract_symbol(line) {
                tx.execute(
                    "INSERT INTO symbols (name, kind, path, line) VALUES (?1, ?2, ?3, ?4)",
                    params![&name, &kind, &p, (line_no + 1) as i64],
                )?;
                let _ = tx.execute(
                    "INSERT INTO symbols_fts (name, kind, path, line) VALUES (?1, ?2, ?3, ?4)",
                    params![&name, &kind, &p, (line_no + 1) as i64],
                );
                mem_syms.push(SymbolInfo {
                    name,
                    kind,
                    path: path.to_path_buf(),
                    line: line_no + 1,
                    column: 1,
                });
            }
        }
        if let Some(map) = symbols_out {
            map.replace_path(path, mem_syms);
        }
    }
    tx.commit()?;

    // Invalidate warm cache then recompute.
    if let Some(map) = symbols_out {
        *map.last_db.write() = None;
    }
    let total = index_load(db_path, symbols_out)?;
    Ok(IndexStats {
        files_indexed: total.files_indexed,
        symbols: total.symbols,
        bytes_indexed: total.bytes_indexed,
        incremental: true,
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

/// Durable symbol lookup without loading the full map into RAM.
/// Order: exact name → name prefix (btree) → FTS5 prefix token → LIKE substring.
pub fn search_symbols_db(db_path: &Path, query: &str, max: usize) -> Result<Vec<SymbolInfo>> {
    if max == 0 || query.is_empty() {
        return Ok(Vec::new());
    }
    let conn = Connection::open(db_path)?;
    let mut out = Vec::with_capacity(max.min(64));

    // Exact
    {
        let mut stmt = conn.prepare(
            "SELECT name, kind, path, line FROM symbols WHERE name = ?1 LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![query, max as i64], row_to_symbol)?;
        for row in rows {
            out.push(row?);
        }
        if out.len() >= max {
            return Ok(out);
        }
    }

    // Prefix via btree index (name >= q AND name < q+successor roughly via LIKE)
    {
        let prefix = format!("{query}%");
        let mut stmt = conn.prepare(
            "SELECT name, kind, path, line FROM symbols WHERE name LIKE ?1 ESCAPE '\\' LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![prefix, max as i64], row_to_symbol)?;
        for row in rows {
            let s = row?;
            if !out.iter().any(|e| e.name == s.name && e.path == s.path && e.line == s.line) {
                out.push(s);
                if out.len() >= max {
                    return Ok(out);
                }
            }
        }
    }

    // FTS5 prefix token (identifier-like queries)
    let fts_q = sanitize_fts_query(query);
    if let Some(q) = fts_q {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT name, kind, path, line FROM symbols_fts WHERE symbols_fts MATCH ?1 LIMIT ?2",
        ) {
            if let Ok(rows) = stmt.query_map(params![q, max as i64], row_to_symbol) {
                for row in rows.flatten() {
                    if !out.iter().any(|e| e.name == row.name && e.path == row.path && e.line == row.line)
                    {
                        out.push(row);
                        if out.len() >= max {
                            return Ok(out);
                        }
                    }
                }
            }
        }
    }

    // Substring LIKE (last resort; still cheaper than Tree-sitter walk)
    if out.len() < max && query.len() >= 2 {
        let sub = format!("%{query}%");
        let mut stmt = conn.prepare(
            "SELECT name, kind, path, line FROM symbols WHERE name LIKE ?1 ESCAPE '\\' LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![sub, max as i64], row_to_symbol)?;
        for row in rows {
            let s = row?;
            if !out.iter().any(|e| e.name == s.name && e.path == s.path && e.line == s.line) {
                out.push(s);
                if out.len() >= max {
                    break;
                }
            }
        }
    }

    Ok(out)
}

fn row_to_symbol(r: &rusqlite::Row<'_>) -> rusqlite::Result<SymbolInfo> {
    Ok(SymbolInfo {
        name: r.get(0)?,
        kind: r.get(1)?,
        path: PathBuf::from(r.get::<_, String>(2)?),
        line: r.get::<_, i64>(3)? as usize,
        column: 1,
    })
}

fn sanitize_fts_query(query: &str) -> Option<String> {
    // Only safe identifier tokens → prefix match `token*`.
    let tok: String = query
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if tok.len() < 2 {
        return None;
    }
    Some(format!("{tok}*"))
}

pub fn extract_symbol_pub(line: &str) -> Option<(String, String)> {
    extract_symbol(line)
}

fn extract_symbol(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    for (prefix, kind) in [
        ("export class ", "class"),
        ("export function ", "function"),
        ("class ", "class"),
        ("function ", "function"),
        ("pub struct ", "class"),
        ("pub fn ", "function"),
        ("fn ", "function"),
        ("def ", "function"),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                return Some((name, kind.into()));
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn file_hash_in_db(db_path: &Path, path: &Path) -> Result<Option<String>> {
    let conn = Connection::open(db_path)?;
    let p = path.to_string_lossy();
    let hash = conn
        .query_row(
            "SELECT content_hash FROM files WHERE path = ?1",
            params![p.as_ref()],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    Ok(hash)
}
