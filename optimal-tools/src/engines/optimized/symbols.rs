//! In-memory symbol map — hot path for lookup; SQLite remains durable store.
//! Indexes: exact name, lowercased name, prefix-2, and name trigrams (substring).

use dashmap::DashMap;
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::trigram::{iter_trigrams, Trigram};
use crate::types::SymbolInfo;

#[derive(Debug, Default)]
pub struct SymbolMap {
    by_name: DashMap<String, Vec<SymbolInfo>>,
    /// Lowercased name → symbols (O(1) CI exact; substring uses trigram candidates).
    by_name_lower: DashMap<Arc<str>, Vec<SymbolInfo>>,
    /// First 2 bytes of lower name → lower keys (short / prefix-ish queries).
    prefix2: DashMap<[u8; 2], Vec<Arc<str>>>,
    /// Name trigrams → lower keys (substring without full scan when query ≥ 3).
    name_trigrams: DashMap<Trigram, Vec<Arc<str>>>,
    by_path: DashMap<PathBuf, Vec<SymbolInfo>>,
    generation: AtomicU64,
    /// Last successful SQLite stats cache for warm load microbench.
    pub last_db: RwLock<Option<(PathBuf, crate::types::IndexStats)>>,
}

impl SymbolMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn clear(&self) {
        self.by_name.clear();
        self.by_name_lower.clear();
        self.prefix2.clear();
        self.name_trigrams.clear();
        self.by_path.clear();
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    fn index_lower_name(&self, lower: &Arc<str>) {
        if lower.len() >= 2 {
            let b = lower.as_bytes();
            let key = [b[0], b[1]];
            let mut e = self.prefix2.entry(key).or_default();
            if !e.iter().any(|x| Arc::ptr_eq(x, lower) || x.as_ref() == lower.as_ref()) {
                e.push(Arc::clone(lower));
            }
        }
        for t in iter_trigrams(lower.as_bytes()) {
            let mut e = self.name_trigrams.entry(t).or_default();
            if !e.iter().any(|x| Arc::ptr_eq(x, lower) || x.as_ref() == lower.as_ref()) {
                e.push(Arc::clone(lower));
            }
        }
    }

    fn unindex_lower_name(&self, lower: &str) {
        if lower.len() >= 2 {
            let b = lower.as_bytes();
            let key = [b[0], b[1]];
            if let Some(mut e) = self.prefix2.get_mut(&key) {
                e.retain(|x| x.as_ref() != lower);
            }
        }
        for t in iter_trigrams(lower.as_bytes()) {
            if let Some(mut e) = self.name_trigrams.get_mut(&t) {
                e.retain(|x| x.as_ref() != lower);
            }
        }
    }

    fn push_name_indexes(&self, s: &SymbolInfo) {
        self.by_name
            .entry(s.name.clone())
            .or_default()
            .push(s.clone());
        let lower: Arc<str> = Arc::from(s.name.to_ascii_lowercase());
        self.by_name_lower
            .entry(Arc::clone(&lower))
            .or_default()
            .push(s.clone());
        self.index_lower_name(&lower);
    }

    fn retain_name_indexes_not_path(&self, name: &str, path: &Path) {
        if let Some(mut v) = self.by_name.get_mut(name) {
            v.retain(|x| x.path != path);
        }
        let lower = name.to_ascii_lowercase();
        let lower_key = Arc::<str>::from(lower.as_str());
        let emptied = if let Some(mut v) = self.by_name_lower.get_mut(&lower_key) {
            v.retain(|x| x.path != path);
            v.is_empty()
        } else {
            false
        };
        if emptied {
            self.by_name_lower.remove(&lower_key);
            self.unindex_lower_name(&lower);
        }
    }

    pub fn insert_many(&self, symbols: Vec<SymbolInfo>) {
        let mut grouped: HashMap<PathBuf, Vec<SymbolInfo>> = HashMap::new();
        for s in symbols {
            self.push_name_indexes(&s);
            grouped.entry(s.path.clone()).or_default().push(s);
        }
        for (path, syms) in grouped {
            self.by_path.insert(path, syms);
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn replace_path(&self, path: &Path, symbols: Vec<SymbolInfo>) {
        if let Some((_, old)) = self.by_path.remove(path) {
            for s in old {
                self.retain_name_indexes_not_path(&s.name, path);
            }
        }
        for s in &symbols {
            self.push_name_indexes(s);
        }
        if !symbols.is_empty() {
            self.by_path.insert(path.to_path_buf(), symbols);
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn remove_path(&self, path: &Path) {
        if let Some((_, old)) = self.by_path.remove(path) {
            for s in old {
                self.retain_name_indexes_not_path(&s.name, path);
            }
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn lookup(&self, name: &str) -> Vec<SymbolInfo> {
        self.by_name
            .get(name)
            .map(|v| v.clone())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Candidate lowercased names for a substring needle (trigram or prefix2).
    fn candidate_lowers(&self, needle: &str) -> Option<Vec<Arc<str>>> {
        let bytes = needle.as_bytes();
        if bytes.len() >= 3 {
            let mut grams: Vec<Trigram> = iter_trigrams(bytes).collect();
            if grams.is_empty() {
                return None;
            }
            grams.sort_by_key(|g| self.name_trigrams.get(g).map(|v| v.len()).unwrap_or(0));
            grams.dedup();

            let mut acc: Option<HashSet<Arc<str>>> = None;
            for g in grams {
                let Some(post) = self.name_trigrams.get(&g) else {
                    return Some(Vec::new());
                };
                let set: HashSet<Arc<str>> = post.iter().cloned().collect();
                acc = Some(match acc {
                    None => set,
                    Some(prev) => prev.intersection(&set).cloned().collect(),
                });
                if acc.as_ref().is_some_and(|s| s.is_empty()) {
                    return Some(Vec::new());
                }
            }
            return Some(acc.unwrap_or_default().into_iter().collect());
        }
        if bytes.len() == 2 {
            let key = [bytes[0], bytes[1]];
            return Some(
                self.prefix2
                    .get(&key)
                    .map(|v| v.clone())
                    .unwrap_or_default(),
            );
        }
        None
    }

    /// Exact match first, then case-insensitive exact (lower index), then substring
    /// via name trigrams / prefix2 (falls back to full lower scan only for 1-char).
    pub fn search(&self, query: &str, max: usize) -> Vec<SymbolInfo> {
        if max == 0 || query.is_empty() {
            return Vec::new();
        }

        let mut out = self.lookup(query);
        if out.len() >= max {
            out.truncate(max);
            return out;
        }

        let needle = query.to_ascii_lowercase();
        let mut seen: HashSet<(PathBuf, usize, String)> = out
            .iter()
            .map(|s| (s.path.clone(), s.line, s.name.clone()))
            .collect();

        let push = |out: &mut Vec<SymbolInfo>,
                    seen: &mut HashSet<(PathBuf, usize, String)>,
                    s: &SymbolInfo,
                    max: usize|
         -> bool {
            if out.len() >= max {
                return false;
            }
            let key = (s.path.clone(), s.line, s.name.clone());
            if seen.insert(key) {
                out.push(s.clone());
            }
            out.len() < max
        };

        let needle_arc = Arc::<str>::from(needle.as_str());
        // Case-insensitive exact via lower index (O(1)).
        if let Some(v) = self.by_name_lower.get(&needle_arc) {
            for s in v.iter() {
                if !push(&mut out, &mut seen, s, max) {
                    return out;
                }
            }
        }

        // Substring via trigram / prefix candidates (or full scan for 1-char).
        let candidates = self.candidate_lowers(&needle);
        match candidates {
            Some(names) => {
                for name in names {
                    if out.len() >= max {
                        break;
                    }
                    if name.as_ref() == needle.as_str() || !name.contains(&needle) {
                        continue;
                    }
                    if let Some(v) = self.by_name_lower.get(&name) {
                        for s in v.iter() {
                            if !push(&mut out, &mut seen, s, max) {
                                return out;
                            }
                        }
                    }
                }
            }
            None => {
                // 1-char (or empty trigrams): scan lower keys.
                for entry in self.by_name_lower.iter() {
                    if out.len() >= max {
                        break;
                    }
                    let key = entry.key();
                    if key.as_ref() == needle.as_str() || !key.contains(&needle) {
                        continue;
                    }
                    for s in entry.value().iter() {
                        if !push(&mut out, &mut seen, s, max) {
                            return out;
                        }
                    }
                }
            }
        }

        out
    }

    pub fn cache_db_stats(&self, db_path: &Path, stats: crate::types::IndexStats) {
        *self.last_db.write() = Some((db_path.to_path_buf(), stats));
    }

    pub fn warm_db_stats(&self, db_path: &Path) -> Option<crate::types::IndexStats> {
        let guard = self.last_db.read();
        match guard.as_ref() {
            Some((p, s)) if p == db_path => Some(s.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(name: &str, path: &str, line: usize) -> SymbolInfo {
        SymbolInfo {
            name: name.into(),
            kind: "function".into(),
            path: PathBuf::from(path),
            line,
            column: 1,
        }
    }

    #[test]
    fn search_exact_beats_substring_and_respects_max() {
        let map = SymbolMap::new();
        map.insert_many(vec![
            sym("parse", "a.rs", 1),
            sym("parse_symbols", "b.rs", 2),
            sym("Parse", "c.rs", 3),
        ]);
        let hits = map.search("parse", 10);
        assert_eq!(hits[0].name, "parse");
        assert!(hits.iter().any(|s| s.name == "parse_symbols"));
        assert!(hits.iter().any(|s| s.name == "Parse"));
        assert_eq!(map.search("parse", 1).len(), 1);
    }

    #[test]
    fn search_substring_without_exact() {
        let map = SymbolMap::new();
        map.insert_many(vec![sym("find_me_please", "t.rs", 4)]);
        let hits = map.search("find_me", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "find_me_please");
    }

    #[test]
    fn search_ci_exact_via_lower_index() {
        let map = SymbolMap::new();
        map.insert_many(vec![sym("CodeSymbols", "x.rs", 1)]);
        let hits = map.search("codesymbols", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "CodeSymbols");
    }

    #[test]
    fn search_mid_string_via_trigrams() {
        let map = SymbolMap::new();
        map.insert_many(vec![
            sym("please_find_me_now", "a.rs", 1),
            sym("unrelated", "b.rs", 2),
            sym("find", "c.rs", 3),
        ]);
        let hits = map.search("find_me", 10);
        assert!(hits.iter().any(|s| s.name == "please_find_me_now"));
        assert!(!hits.iter().any(|s| s.name == "unrelated"));
    }

    #[test]
    fn replace_path_drops_old_trigram_entries() {
        let map = SymbolMap::new();
        map.insert_many(vec![sym("old_symbol_name", "a.rs", 1)]);
        map.replace_path(Path::new("a.rs"), vec![sym("new_symbol_name", "a.rs", 2)]);
        assert!(map.search("old_symbol", 5).is_empty());
        assert_eq!(map.search("new_symbol", 5).len(), 1);
    }
}
