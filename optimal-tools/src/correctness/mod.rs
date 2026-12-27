//! Correctness helpers shared by integration tests and benches.

use crate::types::SearchMatch;
use std::path::PathBuf;

pub fn normalize_search_hits(mut hits: Vec<SearchMatch>) -> Vec<(PathBuf, usize, usize)> {
    hits.sort_by(|a, b| (&a.path, a.line, a.column, &a.text).cmp(&(&b.path, b.line, b.column, &b.text)));
    hits.into_iter()
        .map(|h| (h.path, h.line, h.column))
        .collect()
}

pub fn search_equivalent(a: Vec<SearchMatch>, b: Vec<SearchMatch>) -> bool {
    normalize_search_hits(a) == normalize_search_hits(b)
}
