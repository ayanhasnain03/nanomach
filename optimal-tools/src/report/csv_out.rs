use anyhow::Result;
use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::bench::BenchSuiteResult;

pub fn write_category_csvs(suite: &BenchSuiteResult, dir: &Path) -> Result<()> {
    write_filtered(suite, dir, "search", "search-comparison.csv")?;
    write_filtered(suite, dir, "hashing", "hashing-comparison.csv")?;
    write_filtered(suite, dir, "indexing", "indexing-comparison.csv")?;
    write_filtered(suite, dir, "editing", "editing-comparison.csv")?;
    write_filtered(suite, dir, "concurrency", "concurrency-comparison.csv")?;
    write_resources(suite, dir)?;
    Ok(())
}

fn write_filtered(suite: &BenchSuiteResult, dir: &Path, category: &str, file: &str) -> Result<()> {
    let path = dir.join(file);
    let mut f = File::create(&path)?;
    writeln!(
        f,
        "name,category,profile,normal_ns,optimized_ns,speedup,time_reduction_pct,throughput_improvement_pct,normal_mb_s,optimized_mb_s,normal_p50_ns,optimized_p50_ns,normal_p95_ns,optimized_p95_ns,normal_p99_ns,optimized_p99_ns,normal_peak_ram,optimized_peak_ram,correctness_ok,winner,regression"
    )?;
    for c in suite.comparisons.iter().filter(|c| c.category == category) {
        writeln!(
            f,
            "{},{},{},{},{},{:.4},{:.2},{:.2},{:.4},{:.4},{},{},{},{},{},{},{},{},{},{},{}",
            csv_escape(&c.name),
            c.category,
            c.profile,
            c.normal.wall_time_ns,
            c.optimized.wall_time_ns,
            c.speedup,
            c.time_reduction_pct,
            c.throughput_improvement_pct,
            c.normal.mb_per_sec,
            c.optimized.mb_per_sec,
            c.normal.latency.median_ns,
            c.optimized.latency.median_ns,
            c.normal.latency.p95_ns,
            c.optimized.latency.p95_ns,
            c.normal.latency.p99_ns,
            c.optimized.latency.p99_ns,
            c.normal.peak_ram_bytes,
            c.optimized.peak_ram_bytes,
            c.normal.correctness_ok && c.optimized.correctness_ok,
            c.winner,
            c.regression
        )?;
    }
    Ok(())
}

fn write_resources(suite: &BenchSuiteResult, dir: &Path) -> Result<()> {
    let path = dir.join("resource-usage.csv");
    let mut f = File::create(path)?;
    writeln!(
        f,
        "name,engine,cpu_percent,peak_ram_bytes,files_processed,bytes_processed,mb_per_sec,error_count"
    )?;
    for c in &suite.comparisons {
        for m in [&c.normal, &c.optimized] {
            writeln!(
                f,
                "{},{},{:.2},{},{},{},{:.4},{}",
                csv_escape(&m.name),
                m.engine,
                m.cpu_percent,
                m.peak_ram_bytes,
                m.files_processed,
                m.bytes_processed,
                m.mb_per_sec,
                m.error_count
            )?;
        }
    }
    Ok(())
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
