use crate::bench::BenchSuiteResult;

pub fn render(suite: &BenchSuiteResult) -> String {
    let mut md = String::new();
    md.push_str("# KloudCode Benchmark Summary\n\n");
    md.push_str(&format!("- **Date**: {}\n", suite.env.timestamp));
    md.push_str(&format!("- **Profile**: {}\n", suite.profile));
    md.push_str(&format!(
        "- **Dataset**: {} files / {:.2} MB\n",
        suite.dataset_files,
        suite.dataset_bytes as f64 / (1024.0 * 1024.0)
    ));
    md.push_str(&format!(
        "- **Hardware**: {} / {} cores / {:.1} GB RAM\n",
        suite.env.arch,
        suite.env.cpu_cores,
        suite.env.total_memory_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    ));
    md.push_str(&format!("- **OS**: {}\n", suite.env.os));
    md.push_str(&format!("- **Rust**: {}\n", suite.env.rustc_version));
    md.push_str(&format!(
        "- **Config**: warmup={} measured={} seed={:#x} workers={}\n",
        suite.config.warmup_runs,
        suite.config.measured_runs,
        suite.config.seed,
        suite.config.max_workers
    ));
    md.push_str(&format!(
        "- **Suite wall time**: {:.2}s (startup {} ms)\n\n",
        suite.total_wall_secs, suite.startup_ms
    ));

    md.push_str("## Definitions\n\n");
    md.push_str("- **Speedup** = Normal Time / Optimized Time\n");
    md.push_str("- **Time Reduction (%)** = ((Normal − Optimized) / Normal) × 100\n");
    md.push_str("- **Throughput Improvement (%)** = ((Optimized − Normal) / Normal) × 100\n");
    md.push_str("- Cold OS-cache flushes are **not** performed; cold-cache figures are engine-cache cold unless noted.\n\n");

    md.push_str("## Results\n\n");
    md.push_str("| Benchmark | Speedup | Time−% | Throughput+% | Winner | Correct | Normal P50 | Optimized P50 |\n");
    md.push_str("|---|---:|---:|---:|---|---|---:|---:|\n");
    for c in &suite.comparisons {
        md.push_str(&format!(
            "| {} | {:.2}x | {:.1}% | {:.1}% | {} | {} | {:.2?} | {:.2?} |\n",
            c.name,
            c.speedup,
            c.time_reduction_pct,
            c.throughput_improvement_pct,
            c.winner,
            c.normal.correctness_ok && c.optimized.correctness_ok,
            std::time::Duration::from_nanos(c.normal.latency.median_ns),
            std::time::Duration::from_nanos(c.optimized.latency.median_ns),
        ));
    }
    md.push('\n');
    md
}
