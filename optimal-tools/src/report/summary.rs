use crate::bench::BenchSuiteResult;

pub fn final_insights(suite: &BenchSuiteResult) -> String {
    let mut md = String::from("## Final Insights (measured)\n\n");

    // 1. Fastest per operation
    md.push_str("### 1. Fastest engine per operation\n\n");
    for c in &suite.comparisons {
        md.push_str(&format!("- `{}`: **{}** ({:.2}x)\n", c.name, c.winner, c.speedup));
    }

    // 2. Biggest improvement
    md.push_str("\n### 2. Biggest performance improvement\n\n");
    if let Some(best) = suite
        .comparisons
        .iter()
        .filter(|c| c.speedup.is_finite())
        .max_by(|a, b| a.speedup.partial_cmp(&b.speedup).unwrap())
    {
        md.push_str(&format!(
            "- `{}`: {:.2}x speedup, {:.1}% time reduction\n",
            best.name, best.speedup, best.time_reduction_pct
        ));
    } else {
        md.push_str("- No comparisons available.\n");
    }

    // 3. Little/no improvement
    md.push_str("\n### 3. Operations with little or no improvement\n\n");
    let flat: Vec<_> = suite
        .comparisons
        .iter()
        .filter(|c| c.speedup < 1.1 && !c.regression)
        .collect();
    if flat.is_empty() {
        md.push_str("- None under 1.1x without regression.\n");
    } else {
        for c in flat {
            md.push_str(&format!("- `{}`: {:.2}x\n", c.name, c.speedup));
        }
    }

    // 4. Memory bottlenecks
    md.push_str("\n### 4. Memory bottlenecks\n\n");
    let mut by_ram: Vec<_> = suite.comparisons.iter().collect();
    by_ram.sort_by(|a, b| {
        let ar = a.normal.peak_ram_bytes.max(a.optimized.peak_ram_bytes);
        let br = b.normal.peak_ram_bytes.max(b.optimized.peak_ram_bytes);
        br.cmp(&ar)
    });
    for c in by_ram.iter().take(5) {
        md.push_str(&format!(
            "- `{}`: normal={:.1} MB, optimized={:.1} MB\n",
            c.name,
            c.normal.peak_ram_bytes as f64 / (1024.0 * 1024.0),
            c.optimized.peak_ram_bytes as f64 / (1024.0 * 1024.0)
        ));
    }

    // 5. CPU
    md.push_str("\n### 5. CPU bottlenecks\n\n");
    let mut by_cpu: Vec<_> = suite.comparisons.iter().collect();
    by_cpu.sort_by(|a, b| {
        a.optimized
            .cpu_percent
            .partial_cmp(&b.optimized.cpu_percent)
            .unwrap()
            .reverse()
    });
    for c in by_cpu.iter().take(5) {
        md.push_str(&format!(
            "- `{}`: normal CPU≈{:.0}%, optimized CPU≈{:.0}%\n",
            c.name, c.normal.cpu_percent, c.optimized.cpu_percent
        ));
    }

    // 6. Disk (proxy via low CPU + moderate throughput on IO-heavy benches)
    md.push_str("\n### 6. Disk bottlenecks (heuristic)\n\n");
    md.push_str(
        "- IO-heavy benches (discovery/indexing/hashing) with high wall time and modest CPU may be disk-bound. Review `resource-usage.csv`.\n",
    );
    for c in suite
        .comparisons
        .iter()
        .filter(|c| matches!(c.category.as_str(), "discovery" | "indexing" | "hashing"))
        .take(5)
    {
        md.push_str(&format!(
            "- `{}`: {:.1} MB/s optimized @ {:.0}% CPU\n",
            c.name, c.optimized.mb_per_sec, c.optimized.cpu_percent
        ));
    }

    // 7. Regressions
    md.push_str("\n### 7. Regressions\n\n");
    let regs: Vec<_> = suite.comparisons.iter().filter(|c| c.regression).collect();
    if regs.is_empty() {
        md.push_str("- No regressions (>5% slower) detected in this run.\n");
    } else {
        for c in regs {
            md.push_str(&format!(
                "- `{}`: optimized slower ({:.2}x)\n",
                c.name, c.speedup
            ));
        }
    }

    // 8. Recommendations
    md.push_str("\n### 8. Recommended optimizations\n\n");
    md.push_str("- Prefer BLAKE3/XXH3 over SHA-256 when cryptographic strength is not required.\n");
    md.push_str("- Keep incremental indexing for edit-heavy workflows; avoid full rebuilds.\n");
    md.push_str("- Bound worker counts on 16GB laptops — more threads is not always faster.\n");
    md.push_str("- Use content caches for repeated identical queries; invalidate on edits.\n");
    md.push_str("- Treat Tree-sitter symbol extraction as syntactic, not LSP-grade references.\n");
    md.push_str(
        "- Re-run with `--profile stress` only when disk budget allows; results above are measured, not estimated.\n",
    );

    md
}
