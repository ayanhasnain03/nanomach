use anyhow::Result;
use std::path::Path;

use super::harness::{run_paired, WorkloadOutcome};
use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::{Engine, SearchQuery};
use crate::types::ComparisonResult;

fn load_patterns(root: &Path) -> Vec<String> {
    let p = root.join(".kloudcode_patterns.json");
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            vec![
                "KloudEngine".into(),
                "searchPattern".into(),
                "hashContent".into(),
            ]
        })
}

pub fn run(
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    let patterns = load_patterns(root);
    let frequent = patterns.first().cloned().unwrap_or_else(|| "searchPattern".into());
    let rare = "RARE_TOKEN_XYZZY_KLOUD".to_string();
    let mut out = Vec::new();

    // Clear engine memo/cache before search benches for fair cold start of first test
    normal.clear_cache();
    optimized.clear_cache();

    out.push(run_paired(
        "search_exact",
        "search",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let q = SearchQuery::exact(&frequent);
            let hits = eng.search(root, &q)?;
            Ok(WorkloadOutcome {
                bytes: hits.iter().map(|h| h.text.len() as u64).sum(),
                files: hits.len() as u64,
                errors: 0,
                correctness_ok: true,
                cache_hit_ratio: None,
                notes: vec![],
            })
        },
    )?);

    // Dedicated correctness check (not timed)
    {
        let q = SearchQuery::exact(&frequent);
        let n = normalize_hits(normal.search(root, &q)?);
        let o = normalize_hits(optimized.search(root, &q)?);
        let ok = n == o;
        if let Some(c) = out.last_mut() {
            c.normal.correctness_ok = ok;
            c.optimized.correctness_ok = ok;
            if !ok {
                c.normal.notes.push(format!(
                    "exact search mismatch: normal={} optimized={}",
                    n.len(),
                    o.len()
                ));
            }
        }
    }

    out.push(run_paired(
        "search_case_insensitive",
        "search",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let q = SearchQuery::case_insensitive(frequent.to_ascii_lowercase());
            let hits = eng.search(root, &q)?;
            Ok(WorkloadOutcome::ok(
                hits.iter().map(|h| h.text.len() as u64).sum(),
                hits.len() as u64,
            ))
        },
    )?);

    out.push(run_paired(
        "search_regex",
        "search",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let q = SearchQuery::regex(r"fn\s+\w+_helper|function\s+\w+Helper|def\s+\w+_helper");
            let hits = eng.search(root, &q)?;
            Ok(WorkloadOutcome::ok(
                hits.iter().map(|h| h.text.len() as u64).sum(),
                hits.len() as u64,
            ))
        },
    )?);

    out.push(run_paired(
        "search_multi_pattern",
        "search",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let q = SearchQuery::multi(patterns.clone());
            let hits = eng.search(root, &q)?;
            Ok(WorkloadOutcome::ok(
                hits.iter().map(|h| h.text.len() as u64).sum(),
                hits.len() as u64,
            ))
        },
    )?);

    out.push(run_paired(
        "search_rare",
        "search",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let q = SearchQuery::exact(&rare);
            let hits = eng.search(root, &q)?;
            Ok(WorkloadOutcome::ok(
                hits.iter().map(|h| h.text.len() as u64).sum(),
                hits.len() as u64,
            ))
        },
    )?);

    out.push(run_paired(
        "search_frequent",
        "search",
        config,
        config.profile.file_count(),
        dash,
        normal,
        optimized,
        |_k, eng| {
            eng.clear_cache();
            let q = SearchQuery::exact("searchPattern");
            let hits = eng.search(root, &q)?;
            Ok(WorkloadOutcome::ok(
                hits.iter().map(|h| h.text.len() as u64).sum(),
                hits.len() as u64,
            ))
        },
    )?);

    Ok(out)
}

fn normalize_hits(
    mut hits: Vec<crate::types::SearchMatch>,
) -> Vec<(std::path::PathBuf, usize, usize, String)> {
    hits.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
    hits.into_iter()
        .map(|h| (h.path, h.line, h.column, h.text))
        .collect()
}
