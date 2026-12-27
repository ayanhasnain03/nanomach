use anyhow::Result;
use regex::RegexBuilder;
use std::fs;
use std::path::Path;

use super::discovery;
use crate::engines::traits::{SearchMode, SearchQuery};
use crate::types::{ContextBundle, SearchMatch};

pub fn search_sequential(root: &Path, query: &SearchQuery) -> Result<Vec<SearchMatch>> {
    let files = if query.extensions.is_empty() {
        discovery::discover_walkdir(root, None)?
    } else {
        let ext_refs: Vec<&str> = query.extensions.iter().map(|s| s.as_str()).collect();
        discovery::discover_walkdir(root, Some(&ext_refs))?
    };

    let mut matches = Vec::new();
    let hit_cap = query.max_matches.unwrap_or(usize::MAX);
    for file in files {
        if matches.len() >= hit_cap {
            break;
        }
        if file.is_binary {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file.path) else {
            continue;
        };
        match query.mode {
            SearchMode::Exact => {
                scan_exact(&file.path, &content, &query.pattern, false, &mut matches)
            }
            SearchMode::CaseInsensitive => {
                scan_exact(&file.path, &content, &query.pattern, true, &mut matches)
            }
            SearchMode::Regex => scan_regex(&file.path, &content, &query.pattern, &mut matches)?,
            SearchMode::MultiPattern => {
                for p in &query.patterns {
                    scan_exact(&file.path, &content, p, false, &mut matches);
                }
            }
        }
        if matches.len() > hit_cap {
            matches.truncate(hit_cap);
        }
    }
    matches.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    Ok(matches)
}

fn scan_exact(
    path: &Path,
    content: &str,
    pattern: &str,
    case_insensitive: bool,
    out: &mut Vec<SearchMatch>,
) {
    for (i, line) in content.lines().enumerate() {
        let found = if case_insensitive {
            line.to_ascii_lowercase()
                .find(&pattern.to_ascii_lowercase())
        } else {
            line.find(pattern)
        };
        if let Some(col) = found {
            out.push(SearchMatch {
                path: path.to_path_buf(),
                line: i + 1,
                column: col + 1,
                text: line.to_string(),
            });
        }
    }
}

fn scan_regex(
    path: &Path,
    content: &str,
    pattern: &str,
    out: &mut Vec<SearchMatch>,
) -> Result<()> {
    let re = RegexBuilder::new(pattern).build()?;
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
    Ok(())
}

pub fn prepare_context_simple(
    root: &Path,
    focus: &str,
    max_tokens: usize,
) -> Result<ContextBundle> {
    let query = SearchQuery::exact(focus);
    let hits = search_sequential(root, &query)?;
    let mut files = Vec::new();
    let mut symbols = vec![focus.to_string()];
    let mut bytes = 0u64;
    let mut tokens = 0usize;
    let mut seen = std::collections::HashSet::new();

    for hit in hits {
        if !seen.insert(hit.path.clone()) {
            continue;
        }
        let Ok(content) = fs::read_to_string(&hit.path) else {
            continue;
        };
        let est = content.len() / 4;
        if tokens + est > max_tokens {
            break;
        }
        tokens += est;
        bytes += content.len() as u64;
        files.push(hit.path);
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
