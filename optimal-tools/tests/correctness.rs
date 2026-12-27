use kloudcode_bench::config::ResourceLimits;
use kloudcode_bench::correctness::search_equivalent;
use kloudcode_bench::dataset::generate_dataset;
use kloudcode_bench::engines::normal::NormalEngine;
use kloudcode_bench::engines::optimized::OptimizedEngine;
use kloudcode_bench::engines::traits::{Engine, HashAlgo, SearchQuery};
use kloudcode_bench::types::{EditOp, Profile};
use sha2::{Digest, Sha256};
use std::fs;
use tempfile::tempdir;

fn engines() -> (NormalEngine, OptimizedEngine) {
    let lim = ResourceLimits::default();
    (NormalEngine::new(lim.clone()), OptimizedEngine::new(lim))
}

#[test]
fn search_result_equivalence() {
    let dir = tempdir().unwrap();
    let meta = generate_dataset(dir.path(), Profile::Small, Some(7)).unwrap();
    let (n, o) = engines();
    let q = SearchQuery::exact("KloudEngine");
    let a = n.search(&meta.root, &q).unwrap();
    let b = o.search(&meta.root, &q).unwrap();
    assert!(
        search_equivalent(a, b),
        "exact search hits must match across engines"
    );
}

#[test]
fn hash_sha256_equivalence() {
    let dir = tempdir().unwrap();
    let meta = generate_dataset(dir.path(), Profile::Small, Some(9)).unwrap();
    let (n, o) = engines();
    let files: Vec<_> = n
        .discover(&meta.root)
        .unwrap()
        .into_iter()
        .filter(|f| !f.is_binary)
        .map(|f| f.path)
        .take(30)
        .collect();
    let a = n.hash_files(&files, HashAlgo::Sha256).unwrap();
    let b = o.hash_files(&files, HashAlgo::Sha256).unwrap();
    assert_eq!(a, b);
}

#[test]
fn binary_and_ignored_excluded() {
    let dir = tempdir().unwrap();
    let meta = generate_dataset(dir.path(), Profile::Small, Some(11)).unwrap();
    let (n, o) = engines();
    let a = n.discover(&meta.root).unwrap();
    let b = o.discover(&meta.root).unwrap();
    assert!(a.iter().all(|f| {
        !f.path.components().any(|c| {
            let s = c.as_os_str().to_string_lossy();
            s == "node_modules" || s == "target"
        })
    }));
    // Optimized uses gitignore — should also exclude
    assert!(b.iter().all(|f| {
        !f.path.components().any(|c| {
            let s = c.as_os_str().to_string_lossy();
            s == "node_modules" || s == "target"
        })
    }));
    assert!(a.iter().any(|f| f.is_binary) || meta.binary_files == 0);
}

#[test]
fn edit_conflict_and_rollback() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("t.rs");
    fs::write(&file, "fn hello() {}\n").unwrap();
    let (n, _) = engines();
    let op = EditOp {
        path: file.clone(),
        find: "hello".into(),
        replace: "world".into(),
        expected_hash: Some("bad".into()),
    };
    let res = n.apply_edits(&[op]).unwrap();
    assert!(res[0].conflict);
    assert_eq!(fs::read_to_string(&file).unwrap(), "fn hello() {}\n");
}

#[test]
fn edit_success_atomic() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("t.rs");
    let content = "fn hello() {}\n";
    fs::write(&file, content).unwrap();
    let mut h = Sha256::new();
    h.update(content.as_bytes());
    let hash = hex::encode(h.finalize());
    let (n, o) = engines();
    let op = EditOp {
        path: file.clone(),
        find: "hello".into(),
        replace: "world".into(),
        expected_hash: Some(hash),
    };
    let res = o.apply_edits(&[op.clone()]).unwrap();
    assert!(res[0].success);
    assert!(fs::read_to_string(&file).unwrap().contains("world"));

    // Restore and test normal
    fs::write(&file, content).unwrap();
    let res = n.apply_edits(&[op]).unwrap();
    assert!(res[0].success);
}

#[test]
fn index_consistency_and_incremental() {
    let dir = tempdir().unwrap();
    let meta = generate_dataset(dir.path(), Profile::Small, Some(13)).unwrap();
    let (_n, o) = engines();
    let db = dir.path().join("idx.db");
    let stats = o.index_full(&meta.root, &db).unwrap();
    assert!(stats.files_indexed > 0);
    let loaded = o.index_load(&db).unwrap();
    assert_eq!(stats.files_indexed, loaded.files_indexed);

    let files: Vec<_> = o
        .discover_filtered(&meta.root, &["rs"])
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .take(3)
        .collect();
    for f in &files {
        let mut c = fs::read_to_string(f).unwrap();
        c.push_str("\n// x\n");
        fs::write(f, c).unwrap();
    }
    let incr = o
        .index_incremental(&meta.root, &db, &files, &[])
        .unwrap();
    assert!(incr.incremental);
}

#[test]
fn concurrent_edit_same_file_serialized() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("c.rs");
    fs::write(&file, "aa bb cc\n").unwrap();
    let (_, o) = engines();
    let ops = vec![
        EditOp {
            path: file.clone(),
            find: "aa".into(),
            replace: "AA".into(),
            expected_hash: None,
        },
        EditOp {
            path: file.clone(),
            find: "bb".into(),
            replace: "BB".into(),
            expected_hash: None,
        },
    ];
    let res = o.apply_edits(&ops).unwrap();
    // First should succeed; second may fail if content changed and find missing,
    // but must not corrupt via concurrent overwrite.
    assert!(res[0].success);
    let final_content = fs::read_to_string(&file).unwrap();
    assert!(final_content.contains("AA"));
    // File remains valid UTF-8 text
    assert!(!final_content.is_empty());
}

/// CI gate: warm SymbolMap find_symbols must stay well under 1ms (target ≪ 100µs).
#[test]
fn warm_find_symbols_gate() {
    use std::time::Instant;
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("lib.rs"),
        "pub fn gate_target_symbol() {}\npub fn other_helper() {}\n",
    )
    .unwrap();
    let (_, o) = engines();
    // Cold hydrate
    let cold = o.find_symbols(root, "gate_target_symbol", 8).unwrap();
    assert!(!cold.is_empty());
    // Warm samples
    let mut samples = Vec::new();
    for _ in 0..20 {
        let t0 = Instant::now();
        let hits = o.find_symbols(root, "gate_target_symbol", 8).unwrap();
        samples.push(t0.elapsed());
        assert!(!hits.is_empty());
    }
    samples.sort();
    let p50 = samples[samples.len() / 2];
    assert!(
        p50.as_micros() < 1_000,
        "warm find_symbols P50 must be < 1ms, got {p50:?}"
    );
}

#[test]
fn symbol_map_trigram_substring() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("a.rs"),
        "pub fn please_find_me_now() {}\npub fn unrelated_name() {}\n",
    )
    .unwrap();
    let (_, o) = engines();
    let hits = o.find_symbols(root, "find_me", 10).unwrap();
    assert!(
        hits.iter().any(|s| s.name.contains("find_me")),
        "trigram substring should hit please_find_me_now: {hits:?}"
    );
}
