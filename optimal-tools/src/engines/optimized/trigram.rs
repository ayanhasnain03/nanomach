//! Trigram candidate index — Zoekt-style file filtering before content scan.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

use super::pool::SharedPool;
use super::snapshot::{FileId, RepoSnapshot, SnapFile};

/// Packed ASCII trigram as u32: b0<<16 | b1<<8 | b2
pub type Trigram = u32;

#[derive(Debug, Default, Clone)]
pub struct TrigramIndex {
    /// trigram → sorted unique file ids
    postings: HashMap<Trigram, Vec<FileId>>,
    file_trigram_count: HashMap<FileId, u32>,
    generation: u64,
}

impl TrigramIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn build_from_snapshot(snap: &RepoSnapshot, pool: &SharedPool) -> Self {
        let pairs: Vec<(Trigram, FileId)> = pool.install(|| {
            snap.text_files()
                .collect::<Vec<_>>()
                .par_iter()
                .flat_map_iter(|f| {
                    let bytes = read_bytes(snap, f);
                    let mut local = Vec::new();
                    if let Some(b) = bytes {
                        for t in iter_trigrams(&b) {
                            local.push((t, f.id));
                        }
                    }
                    local
                })
                .collect()
        });

        let mut postings: HashMap<Trigram, Vec<FileId>> = HashMap::new();
        let mut file_trigram_count: HashMap<FileId, u32> = HashMap::new();
        for (t, id) in pairs {
            postings.entry(t).or_default().push(id);
            *file_trigram_count.entry(id).or_default() += 1;
        }
        for v in postings.values_mut() {
            v.sort_unstable();
            v.dedup();
        }

        Self {
            postings,
            file_trigram_count,
            generation: snap.generation,
        }
    }

    pub fn remove_file(&mut self, id: FileId) {
        self.file_trigram_count.remove(&id);
        for v in self.postings.values_mut() {
            if let Ok(idx) = v.binary_search(&id) {
                v.remove(idx);
            }
        }
        self.postings.retain(|_, v| !v.is_empty());
    }

    pub fn reindex_file(&mut self, id: FileId, content: &[u8]) {
        self.remove_file(id);
        let mut count = 0u32;
        for t in iter_trigrams(content) {
            let e = self.postings.entry(t).or_default();
            match e.binary_search(&id) {
                Ok(_) => {}
                Err(i) => e.insert(i, id),
            }
            count += 1;
        }
        self.file_trigram_count.insert(id, count);
    }

    pub fn set_generation(&mut self, gen: u64) {
        self.generation = gen;
    }

    /// Conservative candidate set. Returns None → scan all text files.
    pub fn candidates_for_literal(&self, pattern: &str, universe: &[FileId]) -> Option<Vec<FileId>> {
        let bytes = pattern.as_bytes();
        if bytes.len() < 3 {
            return None;
        }
        let grams: Vec<Trigram> = iter_trigrams(bytes).collect();
        if grams.is_empty() {
            return None;
        }
        // Start from rarest trigram
        let mut grams = grams;
        grams.sort_by_key(|g| self.postings.get(g).map(|v| v.len()).unwrap_or(0));
        grams.dedup();

        let mut acc: Option<HashSet<FileId>> = None;
        for g in grams {
            let Some(post) = self.postings.get(&g) else {
                return Some(Vec::new());
            };
            let set: HashSet<FileId> = post.iter().copied().collect();
            acc = Some(match acc {
                None => set,
                Some(prev) => prev.intersection(&set).copied().collect(),
            });
            if acc.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
                return Some(Vec::new());
            }
        }
        let uni: HashSet<FileId> = universe.iter().copied().collect();
        let mut out: Vec<FileId> = acc
            .unwrap_or_default()
            .into_iter()
            .filter(|id| uni.contains(id))
            .collect();
        // Files never successfully indexed must still be scanned (conservative).
        for id in universe {
            if !self.file_trigram_count.contains_key(id) {
                out.push(*id);
            }
        }
        out.sort_unstable();
        out.dedup();
        Some(out)
    }

    pub fn candidates_for_patterns(
        &self,
        patterns: &[String],
        universe: &[FileId],
    ) -> Option<Vec<FileId>> {
        if patterns.is_empty() {
            return None;
        }
        let mut union: HashSet<FileId> = HashSet::new();
        let mut any = false;
        for p in patterns {
            match self.candidates_for_literal(p, universe) {
                None => return None, // short pattern → full scan
                Some(c) => {
                    any = true;
                    union.extend(c);
                }
            }
        }
        if any {
            Some(union.into_iter().collect())
        } else {
            None
        }
    }
}

fn read_bytes(snap: &RepoSnapshot, f: &SnapFile) -> Option<Vec<u8>> {
    if let Some(c) = snap.get_content(f.id) {
        return Some(c.as_bytes().to_vec());
    }
    std::fs::read(&f.path).ok()
}

pub fn iter_trigrams(bytes: &[u8]) -> impl Iterator<Item = Trigram> + '_ {
    let b: Vec<u8> = bytes
        .iter()
        .map(|c| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                *c
            }
        })
        .filter(|c| *c != b'\r')
        .collect();
    (0..b.len().saturating_sub(2)).map(move |i| pack_trigram(b[i], b[i + 1], b[i + 2]))
}

pub fn pack_trigram(a: u8, b: u8, c: u8) -> Trigram {
    ((a as u32) << 16) | ((b as u32) << 8) | (c as u32)
}

/// Pull longest plausible literal from a simple regex for candidate filtering.
pub fn extract_regex_literal(pattern: &str) -> Option<String> {
    // Very conservative: only unescaped alphanumeric/underscore runs of length >= 3.
    let mut best = String::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in pattern.chars() {
        if escaped {
            escaped = false;
            cur.clear();
            continue;
        }
        if ch == '\\' {
            escaped = true;
            if cur.len() > best.len() {
                best = cur.clone();
            }
            cur.clear();
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if cur.len() > best.len() {
                best = cur.clone();
            }
            cur.clear();
        }
    }
    if cur.len() > best.len() {
        best = cur;
    }
    if best.len() >= 3 {
        Some(best)
    } else {
        None
    }
}
