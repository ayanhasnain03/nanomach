//! Warm SymbolMap find_symbols microbench.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use kloudcode_bench::engines::optimized::OptimizedEngine;
use kloudcode_bench::ResourceLimits;
use std::path::PathBuf;

fn warm_find_symbols(c: &mut Criterion) {
    let eng = OptimizedEngine::new(ResourceLimits::default());
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    // Cold warm-up once outside the timed loop.
    let _ = eng.find_symbols(&root, "find_symbols", 8);

    c.bench_function("warm_find_symbols", |b| {
        b.iter(|| {
            let hits = eng
                .find_symbols(black_box(&root), black_box("find_symbols"), black_box(8))
                .unwrap_or_default();
            black_box(hits);
        })
    });
}

criterion_group!(benches, warm_find_symbols);
criterion_main!(benches);
