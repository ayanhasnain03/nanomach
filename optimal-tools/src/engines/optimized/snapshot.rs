//! Repository snapshot: interned paths, content hashes, generation counter.

use anyhow::Result;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::discovery;
use super::pool::SharedPool;
use crate::config::ResourceLimits;
use crate::types::FileEntry;

pub type FileId = u32;

#[derive(Debug, Clone)]
pub struct SnapFile {
    pub id: FileId,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u64,
    pub content_hash: u64, // xxh3-64
    pub is_binary: bool,
    pub extension: String,
}

#[derive(Debug)]
pub struct RepoSnapshot {
    pub root: PathBuf,
    pub generation: u64,
    pub files: Vec<SnapFile>,
    pub by_path: HashMap<PathBuf, FileId>,
    /// Optional warm content for small/medium text files (Arc to share).
    pub contents: HashMap<FileId, Arc<str>>,
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

impl RepoSnapshot {
    pub fn empty() -> Self {
        Self {
            root: PathBuf::new(),
            generation: 0,
            files: Vec::new(),
            by_path: HashMap::new(),
            contents: HashMap::new(),
        }
    }

    pub fn build(
        root: &Path,
        limits: &ResourceLimits,
        pool: &SharedPool,
        preload_content: bool,
    ) -> Result<Self> {
        let entries = discovery::discover_parallel(root, None, limits)?;
        let gen = GENERATION.fetch_add(1, Ordering::AcqRel);

        let built: Vec<SnapFile> = pool.install(|| {
            entries
                .par_iter()
                .enumerate()
                .map(|(i, e)| {
                    let mtime = file_mtime(&e.path);
                    let content_hash = if e.is_binary {
                        hash_file_meta(e)
                    } else {
                        hash_file_bytes(&e.path).unwrap_or_else(|| hash_file_meta(e))
                    };
                    SnapFile {
                        id: i as FileId,
                        path: e.path.clone(),
                        size: e.size,
                        mtime,
                        content_hash,
                        is_binary: e.is_binary,
                        extension: e.extension.clone(),
                    }
                })
                .collect()
        });

        let mut by_path = HashMap::with_capacity(built.len());
        for f in &built {
            by_path.insert(f.path.clone(), f.id);
        }

        let contents = if preload_content {
            pool.install(|| {
                built
                    .par_iter()
                    .filter(|f| !f.is_binary && f.size <= limits.mmap_threshold_bytes)
                    .filter_map(|f| {
                        let s = fs::read_to_string(&f.path).ok()?;
                        Some((f.id, Arc::<str>::from(s)))
                    })
                    .collect()
            })
        } else {
            HashMap::new()
        };

        Ok(Self {
            root: root.to_path_buf(),
            generation: gen,
            files: built,
            by_path,
            contents,
        })
    }

    pub fn matches_root(&self, root: &Path) -> bool {
        self.generation > 0 && paths_equal(&self.root, root)
    }

    pub fn text_files(&self) -> impl Iterator<Item = &SnapFile> {
        self.files.iter().filter(|f| !f.is_binary)
    }

    pub fn filter_extensions(&self, exts: &[String]) -> Vec<&SnapFile> {
        if exts.is_empty() {
            return self.text_files().collect();
        }
        let lower: Vec<String> = exts.iter().map(|e| e.to_ascii_lowercase()).collect();
        self.text_files()
            .filter(|f| lower.iter().any(|e| e == &f.extension))
            .collect()
    }

    pub fn as_file_entries(&self) -> Vec<FileEntry> {
        self.files
            .iter()
            .map(|f| FileEntry {
                path: f.path.clone(),
                size: f.size,
                is_binary: f.is_binary,
                extension: f.extension.clone(),
            })
            .collect()
    }

    pub fn get_content(&self, id: FileId) -> Option<Arc<str>> {
        self.contents.get(&id).cloned()
    }

    pub fn bump_file(
        &mut self,
        path: &Path,
        limits: &ResourceLimits,
    ) -> Result<Option<FileId>> {
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(_) => {
                if let Some(id) = self.by_path.remove(path) {
                    self.files.retain(|f| f.id != id);
                    self.contents.remove(&id);
                }
                self.generation = GENERATION.fetch_add(1, Ordering::AcqRel);
                return Ok(None);
            }
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_binary = ext == "bin" || looks_binary(path);
        let size = meta.len();
        if size > limits.max_file_size_bytes {
            return Ok(None);
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let content_hash = hash_file_bytes(path).unwrap_or(mtime);
        let content = if !is_binary && size <= limits.mmap_threshold_bytes {
            fs::read_to_string(path).ok().map(Arc::<str>::from)
        } else {
            None
        };

        if let Some(&id) = self.by_path.get(path) {
            if let Some(f) = self.files.iter_mut().find(|f| f.id == id) {
                f.size = size;
                f.mtime = mtime;
                f.content_hash = content_hash;
                f.is_binary = is_binary;
                f.extension = ext;
            }
            if let Some(c) = content {
                self.contents.insert(id, c);
            } else {
                self.contents.remove(&id);
            }
            self.generation = GENERATION.fetch_add(1, Ordering::AcqRel);
            Ok(Some(id))
        } else {
            let id = self.files.iter().map(|f| f.id).max().unwrap_or(0).saturating_add(1);
            self.files.push(SnapFile {
                id,
                path: path.to_path_buf(),
                size,
                mtime,
                content_hash,
                is_binary,
                extension: ext,
            });
            self.by_path.insert(path.to_path_buf(), id);
            if let Some(c) = content {
                self.contents.insert(id, c);
            }
            self.generation = GENERATION.fetch_add(1, Ordering::AcqRel);
            Ok(Some(id))
        }
    }
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    // Best-effort equality without requiring canonicalize on every call.
    a == b
        || a.canonicalize().ok().as_deref() == b.canonicalize().ok().as_deref()
}

fn file_mtime(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn hash_file_meta(e: &FileEntry) -> u64 {
    let mut buf = e.path.to_string_lossy().into_owned().into_bytes();
    buf.extend_from_slice(&e.size.to_le_bytes());
    xxhash_rust::xxh3::xxh3_64(&buf)
}

fn hash_file_bytes(path: &Path) -> Option<u64> {
    let bytes = fs::read(path).ok()?;
    Some(xxhash_rust::xxh3::xxh3_64(&bytes))
}

fn looks_binary(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 512];
    let n = file.read(&mut buf).unwrap_or(0);
    buf[..n].contains(&0)
}
