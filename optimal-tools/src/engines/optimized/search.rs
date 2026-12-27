//! Candidate-first parallel search over a repository snapshot.

use aho_corasick::{AhoCorasick, AhoCorasickBuilder};
use anyhow::Result;
use memchr::memmem;
use rayon::prelude::*;
use regex::RegexBuilder;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use super::cache::{CachedContent, ContentCache};
use super::pool::SharedPool;
use super::snapshot::{FileId, RepoSnapshot, SnapFile};
use super::trigram::{extract_regex_literal, TrigramIndex};
use crate::config::ResourceLimits;
use crate::engines::traits::{SearchMode, SearchQuery};
use crate::types::{ContextBundle, SearchMatch};

pub fn search_with_snapshot(
    snap: &RepoSnapshot,
    trigrams: &TrigramIndex,
    query: &SearchQuery,
    limits: &ResourceLimits,
    cache: &ContentCache,
    pool: &SharedPool,
) -> Result<Vec<SearchMatch>> {
    let universe_files = snap.filter_extensions(&query.extensions);
    let universe_ids: Vec<FileId> = universe_files.iter().map(|f| f.id).collect();

    let mut candidate_ids: Vec<FileId> = match query.mode {
        SearchMode::Exact | SearchMode::CaseInsensitive => trigrams
            .candidates_for_literal(&query.pattern, &universe_ids)
            .unwrap_or(universe_ids.clone()),
        SearchMode::MultiPattern => trigrams
            .candidates_for_patterns(&query.patterns, &universe_ids)
            .unwrap_or(universe_ids.clone()),
        SearchMode::Regex => {
            if let Some(lit) = extract_regex_literal(&query.pattern) {
                trigrams
                    .candidates_for_literal(&lit, &universe_ids)
                    .unwrap_or(universe_ids.clone())
            } else {
                universe_ids.clone()
            }
        }
    };

    // If candidates cover most of the corpus, skip filter overhead and scan all —
    // but keep the candidate set when a match cap is set (early exit benefits).
    if query.max_matches.is_none()
        && !universe_ids.is_empty()
        && candidate_ids.len() * 100 / universe_ids.len() >= 85
    {
        candidate_ids = universe_ids.clone();
    }

    let needle_len = match query.mode {
        SearchMode::MultiPattern => query
            .patterns
            .iter()
            .map(|p| p.len())
            .min()
            .unwrap_or(0),
        _ => query.pattern.len(),
    };

    let id_set: std::collections::HashSet<FileId> = candidate_ids.into_iter().collect();
    let files: Vec<&SnapFile> = if id_set.len() == universe_ids.len() {
        universe_files
            .into_iter()
            .filter(|f| needle_len == 0 || f.size as usize >= needle_len)
            .collect()
    } else {
        universe_files
            .into_iter()
            .filter(|f| id_set.contains(&f.id))
            .filter(|f| needle_len == 0 || f.size as usize >= needle_len)
            .collect()
    };

    // Build scanners once (not per file). Pattern bytes live for this call.
    let needle = query.pattern.as_bytes();
    let finder = match query.mode {
        SearchMode::Exact if !needle.is_empty() => Some(memmem::Finder::new(needle)),
        _ => None,
    };
    let ac = match query.mode {
        SearchMode::MultiPattern if !query.patterns.is_empty() => {
            AhoCorasick::new(&query.patterns).ok()
        }
        SearchMode::CaseInsensitive if !query.pattern.is_empty() => AhoCorasickBuilder::new()
            .ascii_case_insensitive(true)
            .build([&query.pattern])
            .ok(),
        _ => None,
    };
    let re = match query.mode {
        SearchMode::Regex => RegexBuilder::new(&query.pattern).unicode(true).build().ok(),
        _ => None,
    };

    let hit_cap = query.max_matches.unwrap_or(usize::MAX);
    let hit_count = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);

    let matches: Vec<SearchMatch> = pool.install(|| {
        files
            .par_iter()
            .flat_map_iter(|file| {
                if stop.load(Ordering::Relaxed) {
                    return Vec::new();
                }
                let content = load_content(snap, file, cache, limits);
                let content = match content {
                    Some(c) => c,
                    None => return Vec::new(),
                };
                let mut local = Vec::new();
                match query.mode {
                    SearchMode::Exact => {
                        if let Some(ref f) = finder {
                            scan_memmem_finder(&file.path, &content, f, &mut local);
                        }
                    }
                    SearchMode::CaseInsensitive => {
                        if let Some(ref a) = ac {
                            scan_aho_ac(&file.path, &content, a, &mut local);
                        }
                    }
                    SearchMode::Regex => {
                        if let Some(ref r) = re {
                            scan_regex_re(&file.path, &content, r, &mut local);
                        }
                    }
                    SearchMode::MultiPattern => {
                        if let Some(ref a) = ac {
                            scan_aho_ac(&file.path, &content, a, &mut local);
                        }
                    }
                }
                if hit_cap != usize::MAX && !local.is_empty() {
                    let prev = hit_count.fetch_add(local.len(), Ordering::Relaxed);
                    if prev >= hit_cap {
                        stop.store(true, Ordering::Relaxed);
                        return Vec::new();
                    }
                    if prev + local.len() > hit_cap {
                        local.truncate(hit_cap.saturating_sub(prev));
                        stop.store(true, Ordering::Relaxed);
                    }
                }
                local
            })
            .collect()
    });

    let mut matches = matches;
    if matches.len() > hit_cap {
        matches.truncate(hit_cap);
    }
    matches.par_sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    Ok(matches)
}

fn load_content(
    snap: &RepoSnapshot,
    file: &SnapFile,
    cache: &ContentCache,
    limits: &ResourceLimits,
) -> Option<Arc<str>> {
    if let Some(c) = snap.get_content(file.id) {
        return Some(c);
    }
    if let Some(c) = cache.get_content_path(&file.path) {
        if c.mtime == file.mtime || c.hash == file.content_hash {
            return Some(c.text);
        }
    }
    let text: Arc<str> = if file.size >= limits.mmap_threshold_bytes {
        read_mmap(&file.path)?
    } else {
        Arc::<str>::from(fs::read_to_string(&file.path).ok()?)
    };
    cache.put_content_path(
        &file.path,
        CachedContent {
            mtime: file.mtime,
            hash: file.content_hash,
            text: Arc::clone(&text),
        },
    );
    Some(text)
}

fn read_mmap(path: &Path) -> Option<Arc<str>> {
    let file = fs::File::open(path).ok()?;
    let mmap = unsafe { memmap2::Mmap::map(&file).ok()? };
    std::str::from_utf8(&mmap).ok().map(|s| Arc::<str>::from(s))
}

fn scan_memmem_finder(
    path: &Path,
    content: &str,
    finder: &memmem::Finder,
    out: &mut Vec<SearchMatch>,
) {
    for (i, line) in content.lines().enumerate() {
        if let Some(col) = finder.find(line.as_bytes()) {
            out.push(SearchMatch {
                path: path.to_path_buf(),
                line: i + 1,
                column: col + 1,
                text: line.to_string(),
            });
        }
    }
}

fn scan_regex_re(path: &Path, content: &str, re: &regex::Regex, out: &mut Vec<SearchMatch>) {
    for (i, line) in content.lines().enumerate() {
        if let Some(m) = re.find(line) {
            out.push(SearchMatch {
                path: path.to_path_buf(),
                line: i + 1,
                column: m.start() + 1,
                text: line.to_string(),
            });
        }
    }
}

fn scan_aho_ac(path: &Path, content: &str, ac: &AhoCorasick, out: &mut Vec<SearchMatch>) {
    for (i, line) in content.lines().enumerate() {
        if let Some(m) = ac.find(line) {
            out.push(SearchMatch {
                path: path.to_path_buf(),
                line: i + 1,
                column: m.start() + 1,
                text: line.to_string(),
            });
        }
    }
}

pub fn prepare_context_optimized(
    snap: &RepoSnapshot,
    trigrams: &TrigramIndex,
    focus: &str,
    max_tokens: usize,
    limits: &ResourceLimits,
    cache: &ContentCache,
    pool: &SharedPool,
) -> Result<crate::types::ContextBundle> {
    // Cap hits — context only needs unique files, not every occurrence.
    let query = SearchQuery::exact(focus).with_max(256);
    let hits = search_with_snapshot(snap, trigrams, &query, limits, cache, pool)?;
    let mut files = Vec::new();
    let mut symbols = vec![focus.to_string()];
    let mut bytes = 0u64;
    let mut tokens = 0usize;
    let mut seen = std::collections::HashSet::new();

    for hit in hits {
        if !seen.insert(hit.path.clone()) {
            continue;
        }
        let file = snap.by_path.get(&hit.path).and_then(|id| {
            snap.files.iter().find(|f| f.id == *id)
        });
        let content = match file {
            Some(f) => load_content(snap, f, cache, limits),
            None => cache
                .get_content_path(&hit.path)
                .map(|c| c.text)
                .or_else(|| fs::read_to_string(&hit.path).ok().map(Arc::<str>::from)),
        };
        let Some(content) = content else { continue };
        let est = content.len() / 4;
        if tokens + est > max_tokens {
            break;
        }
        tokens += est;
        bytes += content.len() as u64;
        files.push(hit.path.clone());
        for word in content.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if word.len() > 3 && word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                symbols.push(word.to_string());
            }
        }
    }
    symbols.sort();
    symbols.dedup();
    Ok(ContextBundle {
        files,
        symbols,
        estimated_tokens: tokens,
        bytes,
    })
}
