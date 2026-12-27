use console::style;
use std::time::Duration;

use crate::types::{ComparisonResult, EngineKind};

pub struct Dashboard {
    quiet: bool,
}

impl Dashboard {
    pub fn new(quiet: bool) -> Self {
        Self { quiet }
    }

    pub fn header(&self, profile: &str, categories: &[String]) {
        if self.quiet {
            return;
        }
        println!(
            "\n{}",
            style("═══ KloudCode Performance Benchmark Lab ═══").cyan().bold()
        );
        println!(
            "  Profile : {}  |  Categories: {}",
            style(profile).green(),
            categories.join(", ")
        );
        println!(
            "  Note    : Results are measured on this machine. No fabricated speedups.\n"
        );
    }

    pub fn begin_bench(&self, name: &str, engine: EngineKind, dataset_files: usize) {
        if self.quiet {
            return;
        }
        println!(
            "▶ {}  [{}]  dataset≈{} files",
            style(name).bold(),
            engine,
            dataset_files
        );
    }

    pub fn progress(
        &self,
        name: &str,
        engine: EngineKind,
        run: usize,
        total: usize,
        elapsed: Duration,
        files: u64,
        throughput: f64,
        cpu: f32,
        ram: u64,
        workers: usize,
    ) {
        if self.quiet {
            return;
        }
        print!(
            "\r  {name} | {engine} | {run}/{total} | {elapsed:.2?} | files={files} | {throughput:.1} MB/s | CPU {cpu:.0}% | RAM {:.1} MB | workers={workers}   ",
            ram as f64 / (1024.0 * 1024.0)
        );
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }

    pub fn end_line(&self) {
        if self.quiet {
            return;
        }
        println!();
    }

    pub fn side_by_side(&self, cmp: &ComparisonResult) {
        if self.quiet {
            return;
        }
        println!("\n  ┌─ Comparison: {} ─────────────────────────", cmp.name);
        println!(
            "  │ Normal    : {:>10.2?}   {:>8.1} MB/s   RAM {:.1} MB  ok={}",
            Duration::from_nanos(cmp.normal.wall_time_ns),
            cmp.normal.mb_per_sec,
            cmp.normal.peak_ram_bytes as f64 / (1024.0 * 1024.0),
            cmp.normal.correctness_ok
        );
        println!(
            "  │ Optimized : {:>10.2?}   {:>8.1} MB/s   RAM {:.1} MB  ok={}",
            Duration::from_nanos(cmp.optimized.wall_time_ns),
            cmp.optimized.mb_per_sec,
            cmp.optimized.peak_ram_bytes as f64 / (1024.0 * 1024.0),
            cmp.optimized.correctness_ok
        );
        let speed = if cmp.speedup >= 1.0 {
            style(format!("{:.2}x", cmp.speedup)).green()
        } else {
            style(format!("{:.2}x", cmp.speedup)).red()
        };
        println!(
            "  │ Speedup   : {}   time−{:.1}%   throughput+{:.1}%   winner={}{}",
            speed,
            cmp.time_reduction_pct,
            cmp.throughput_improvement_pct,
            cmp.winner,
            if cmp.regression {
                "  [REGRESSION]"
            } else {
                ""
            }
        );
        println!("  └──────────────────────────────────────────────\n");
    }
}
