# KloudCode Benchmark Summary

- **Date**: 2026-11-02T02:47:33.399679500+00:00
- **Profile**: small
- **Dataset**: 1030 files / 10.06 MB
- **Hardware**: x86_64 / 16 cores / 15.8 GB RAM
- **OS**: windows
- **Rust**: rustc 1.99.0 (b940084d7 2026-09-28)
- **Config**: warmup=3 measured=10 seed=0x4b4c4f5544000001 workers=8
- **Suite wall time**: 1058.59s (startup 3 ms)

## Definitions

- **Speedup** = Normal Time / Optimized Time
- **Time Reduction (%)** = ((Normal − Optimized) / Normal) × 100
- **Throughput Improvement (%)** = ((Optimized − Normal) / Normal) × 100
- Cold OS-cache flushes are **not** performed; cold-cache figures are engine-cache cold unless noted.

## Results

| Benchmark | Speedup | Time−% | Throughput+% | Winner | Correct | Normal P50 | Optimized P50 |
|---|---:|---:|---:|---|---|---:|---:|
| discovery_full | 790.51x | 99.9% | 78797.4% | optimized | true | 246.59ms | 261.80µs |
| discovery_ext_filter | 1008.63x | 99.9% | 100763.3% | optimized | true | 168.60ms | 173.70µs |
| search_exact | 3.12x | 68.0% | 212.5% | optimized | true | 422.22ms | 134.05ms |
| search_case_insensitive | 3.77x | 73.5% | 277.1% | optimized | true | 502.95ms | 134.32ms |
| search_regex | 464.14x | 99.8% | 46313.8% | optimized | true | 1.96s | 3.98ms |
| search_multi_pattern | 5.61x | 82.2% | 217.7% | optimized | true | 1.09s | 222.90ms |
| search_rare | 87.14x | 98.9% | 8614.1% | optimized | true | 821.40ms | 8.68ms |
| search_frequent | 3.90x | 74.4% | 290.2% | optimized | true | 1.07s | 234.39ms |
| hash_sha256 | 2.92x | 65.8% | 192.4% | optimized | true | 165.21ms | 66.15ms |
| hash_blake3 | 3.18x | 68.6% | 218.2% | optimized | true | 167.73ms | 49.63ms |
| hash_xxh3 | 2.99x | 66.6% | 199.3% | optimized | true | 160.46ms | 50.25ms |
| index_cold_full | 91.03x | 98.9% | 9002.6% | optimized | true | 11.09s | 117.59ms |
| index_warm_load | 672.23x | 99.9% | 67123.3% | optimized | true | 1.54ms | 2.20µs |
| incr_1 | 446.75x | 99.8% | 44575.6% | optimized | true | 10.35s | 20.86ms |
| incr_100 | 47.74x | 97.9% | 4673.8% | optimized | true | 11.59s | 227.02ms |
| incr_1000 | 5.65x | 82.3% | 465.5% | optimized | true | 11.84s | 2.21s |
| parse_symbols_full | 2.92x | 65.7% | 191.9% | optimized | true | 411.49ms | 144.43ms |
| symbol_lookup | 49662.52x | 100.0% | 4966151.9% | optimized | true | 1.73s | 37.10µs |
| cache_cold_search | 26.98x | 96.3% | 2597.8% | optimized | true | 348.17ms | 14.57ms |
| cache_warm_repeated | 1.10x | 9.2% | 10.1% | optimized | true | 19.79ms | 13.33ms |
| edit_1 | 1.10x | 9.3% | 10.3% | optimized | true | 29.18ms | 27.21ms |
| edit_10 | 1.09x | 7.9% | 8.6% | optimized | true | 92.42ms | 86.89ms |
| edit_50 | 1.02x | 1.6% | 1.6% | tie | true | 674.54ms | 605.05ms |
| edit_100 | 1.16x | 13.7% | 15.9% | optimized | true | 1.00s | 846.72ms |
| edit_500 | 1.39x | 28.0% | 38.9% | optimized | true | 6.83s | 4.68s |
| context_prepare | 100.44x | 99.0% | 9944.2% | optimized | true | 572.63ms | 5.28ms |
| concurrent_agents_1 | 14.67x | 93.2% | 1366.8% | optimized | true | 246.75ms | 17.67ms |
| concurrent_agents_2 | 13.45x | 92.6% | 1244.7% | optimized | true | 255.54ms | 18.67ms |
| concurrent_agents_4 | 19.05x | 94.7% | 1804.7% | optimized | true | 532.58ms | 22.33ms |
| concurrent_agents_8 | 22.42x | 95.5% | 2141.6% | optimized | true | 681.45ms | 32.50ms |
| concurrent_agents_16 | 18.99x | 94.7% | 1799.3% | optimized | true | 925.50ms | 50.66ms |



## Final Insights (measured)

### 1. Fastest engine per operation

- `discovery_full`: **optimized** (790.51x)
- `discovery_ext_filter`: **optimized** (1008.63x)
- `search_exact`: **optimized** (3.12x)
- `search_case_insensitive`: **optimized** (3.77x)
- `search_regex`: **optimized** (464.14x)
- `search_multi_pattern`: **optimized** (5.61x)
- `search_rare`: **optimized** (87.14x)
- `search_frequent`: **optimized** (3.90x)
- `hash_sha256`: **optimized** (2.92x)
- `hash_blake3`: **optimized** (3.18x)
- `hash_xxh3`: **optimized** (2.99x)
- `index_cold_full`: **optimized** (91.03x)
- `index_warm_load`: **optimized** (672.23x)
- `incr_1`: **optimized** (446.75x)
- `incr_100`: **optimized** (47.74x)
- `incr_1000`: **optimized** (5.65x)
- `parse_symbols_full`: **optimized** (2.92x)
- `symbol_lookup`: **optimized** (49662.52x)
- `cache_cold_search`: **optimized** (26.98x)
- `cache_warm_repeated`: **optimized** (1.10x)
- `edit_1`: **optimized** (1.10x)
- `edit_10`: **optimized** (1.09x)
- `edit_50`: **tie** (1.02x)
- `edit_100`: **optimized** (1.16x)
- `edit_500`: **optimized** (1.39x)
- `context_prepare`: **optimized** (100.44x)
- `concurrent_agents_1`: **optimized** (14.67x)
- `concurrent_agents_2`: **optimized** (13.45x)
- `concurrent_agents_4`: **optimized** (19.05x)
- `concurrent_agents_8`: **optimized** (22.42x)
- `concurrent_agents_16`: **optimized** (18.99x)

### 2. Biggest performance improvement

- `symbol_lookup`: 49662.52x speedup, 100.0% time reduction

### 3. Operations with little or no improvement

- `edit_10`: 1.09x
- `edit_50`: 1.02x

### 4. Memory bottlenecks

- `search_multi_pattern`: normal=282.0 MB, optimized=287.0 MB
- `search_frequent`: normal=247.2 MB, optimized=261.7 MB
- `search_case_insensitive`: normal=241.1 MB, optimized=231.9 MB
- `symbol_lookup`: normal=235.2 MB, optimized=0.0 MB
- `parse_symbols_full`: normal=235.1 MB, optimized=235.2 MB

### 5. CPU bottlenecks

- `edit_500`: normal CPU≈107%, optimized CPU≈164%
- `search_frequent`: normal CPU≈107%, optimized CPU≈122%
- `incr_1000`: normal CPU≈46%, optimized CPU≈107%
- `incr_100`: normal CPU≈86%, optimized CPU≈91%
- `edit_50`: normal CPU≈36%, optimized CPU≈15%

### 6. Disk bottlenecks (heuristic)

- IO-heavy benches (discovery/indexing/hashing) with high wall time and modest CPU may be disk-bound. Review `resource-usage.csv`.
- `discovery_full`: 31535.9 MB/s optimized @ 0% CPU
- `discovery_ext_filter`: 35645.8 MB/s optimized @ 0% CPU
- `hash_sha256`: 173.6 MB/s optimized @ 0% CPU
- `hash_blake3`: 192.5 MB/s optimized @ 0% CPU
- `hash_xxh3`: 189.2 MB/s optimized @ 0% CPU

### 7. Regressions

- No regressions (>5% slower) detected in this run.

### 8. Recommended optimizations

- Prefer BLAKE3/XXH3 over SHA-256 when cryptographic strength is not required.
- Keep incremental indexing for edit-heavy workflows; avoid full rebuilds.
- Bound worker counts on 16GB laptops — more threads is not always faster.
- Use content caches for repeated identical queries; invalidate on edits.
- Treat Tree-sitter symbol extraction as syntactic, not LSP-grade references.
- Re-run with `--profile stress` only when disk budget allows; results above are measured, not estimated.
