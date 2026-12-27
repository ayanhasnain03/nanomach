# KloudCode Performance Benchmark Lab

Production-quality Rust benchmarking suite that compares a **Normal** (traditional sequential) engine against an **Optimized** (parallel, cached, incremental) code-intelligence engine on identical synthetic datasets.

**Results are measured on your machine. Nothing is fabricated.**

## Hardware profile

Defaults target:

- AMD Ryzen 7 7435HS
- 16GB RAM
- Windows 11 SSD
- ~2GB Rust engine memory budget
- 4–8 index/search workers, ≤4 concurrent editors
- Edit `WriteMode::Draft` by default (atomic rename, no backup/fsync). Use `Safe` / `Durable` for stronger undo.

GPU is unused. All core work is CPU-bound.

## Quick start

Defaults use **small** (~1k files) so you can iterate quickly on a laptop.

```bash
# Generate dataset (small by default)
cargo run --release -- generate

# Full suite on small profile
cargo run --release -- benchmark --all

# Single categories
cargo run --release -- benchmark --category search
cargo run --release -- benchmark --category hashing
cargo run --release -- benchmark --category indexing
cargo run --release -- benchmark --category editing
cargo run --release -- benchmark --category concurrency

# Larger profiles when you need heavier stress
cargo run --release -- generate --profile large
cargo run --release -- benchmark --profile large --all --warmup 5 --runs 20

# Rebuild markdown/CSV/HTML from JSON
cargo run --release -- report
```

## Dataset profiles

| Profile | Files | Avg size |
|---------|------:|---------:|
| small   | 1,000 | 10 KB |
| medium  | 5,000 | 20 KB |
| large   | 10,000 | 30 KB |
| xl      | 25,000 | 40 KB |
| stress  | 50,000 | 50 KB |

Generation is deterministic (`seed = 0x4B4C4F5544000001` by default).

## Architecture

```
src/
  dataset/          Deterministic synthetic repo generator
  engines/normal/   Sequential walk/search/hash/index/parse/edit
  engines/optimized Snapshot + trigram candidates + shared pool,
                    precise per-path cache invalidation,
                    in-memory SymbolMap + SQLite WAL,
                    edit fast-path / per-path batch / txn journal,
                    FS watcher + agent scheduler / backpressure
  bench/            Runner, dashboard, category harness
  report/           JSON / Markdown / CSV / HTML
  monitor/          CPU/RAM sampling via sysinfo
```

Both engines share the `Engine` trait and must produce equivalent search hits and final edit contents (with correctness tests).

## Reliability

- Default: 3 warm-ups, 10 measured runs (small profile; raise with `--warmup` / `--runs`)
- For large/stress profiles prefer ≥5 warm-ups and ≥20 measured runs
- Alternating engine order
- Separate cold/warm cache tests (engine cache; OS page cache is **not** flushed)
- Process startup measured separately
- Environment capture (OS, cores, RAM, rustc)

## Reports

Written under `reports/`:

- `latest-summary.json` / `latest-summary.md`
- `search-comparison.csv`, `hashing-comparison.csv`, …
- `resource-usage.csv`
- `latest-report.html`

Metrics include wall time, P50/P95/P99, ops/s, MB/s, CPU%, peak RAM, correctness, speedup, time reduction %, and throughput improvement %.

## Tests

```bash
cargo test --release
```

## Notes

- Tree-sitter symbol extraction is **syntactic**, not LSP-backed reference accuracy.
- More threads are not always faster; worker caps are intentional on 16GB laptops.
- SIMD claims depend on CPU features exposed by `memchr` / `blake3` — measured, not assumed.
