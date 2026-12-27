use anyhow::Result;
use std::time::{Duration, Instant};

use crate::bench::dashboard::Dashboard;
use crate::bench::stats::{build_measurement, engine_order};
use crate::config::BenchmarkConfig;
use crate::engines::traits::Engine;
use crate::monitor::ResourceMonitor;
use crate::types::{ComparisonResult, EngineKind, LatencyStats};

pub struct WorkloadOutcome {
    pub bytes: u64,
    pub files: u64,
    pub errors: u64,
    pub correctness_ok: bool,
    pub cache_hit_ratio: Option<f64>,
    pub notes: Vec<String>,
}

impl WorkloadOutcome {
    pub fn ok(bytes: u64, files: u64) -> Self {
        Self {
            bytes,
            files,
            errors: 0,
            correctness_ok: true,
            cache_hit_ratio: None,
            notes: vec![],
        }
    }
}

pub fn run_paired<F>(
    name: &str,
    category: &str,
    config: &BenchmarkConfig,
    dataset_files: usize,
    dash: &Dashboard,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    mut workload: F,
) -> Result<ComparisonResult>
where
    F: FnMut(EngineKind, &dyn Engine) -> Result<WorkloadOutcome>,
{
    let warmup = config.warmup_runs;
    let measured = config.measured_runs;

    // Warmup (not recorded)
    for i in 0..warmup {
        for eng in engine_order(i, config.alternate_engines) {
            let e: &dyn Engine = match eng {
                EngineKind::Normal => normal,
                EngineKind::Optimized => optimized,
            };
            let _ = workload(eng, e);
        }
    }

    let mut normal_lat = LatencyStats::default();
    let mut opt_lat = LatencyStats::default();
    let mut normal_wall = Duration::ZERO;
    let mut opt_wall = Duration::ZERO;
    let mut normal_out = WorkloadOutcome::ok(0, 0);
    let mut opt_out = WorkloadOutcome::ok(0, 0);
    let mut normal_peak = 0u64;
    let mut opt_peak = 0u64;
    let mut normal_cpu = 0.0f32;
    let mut opt_cpu = 0.0f32;

    for i in 0..measured {
        for eng in engine_order(i, config.alternate_engines) {
            let e: &dyn Engine = match eng {
                EngineKind::Normal => normal,
                EngineKind::Optimized => optimized,
            };
            dash.begin_bench(name, eng, dataset_files);
            let mon = ResourceMonitor::start();
            let t0 = Instant::now();
            let outcome = workload(eng, e)?;
            let elapsed = t0.elapsed();
            let sample = mon.stop();
            dash.progress(
                name,
                eng,
                i + 1,
                measured,
                elapsed,
                outcome.files,
                (outcome.bytes as f64 / (1024.0 * 1024.0)) / elapsed.as_secs_f64().max(1e-9),
                sample.cpu_percent,
                sample.peak_ram_bytes,
                e.limits().max_worker_threads,
            );
            match eng {
                EngineKind::Normal => {
                    normal_lat.push(elapsed);
                    normal_wall += elapsed;
                    normal_out = outcome;
                    normal_peak = normal_peak.max(sample.peak_ram_bytes);
                    normal_cpu = sample.cpu_percent;
                }
                EngineKind::Optimized => {
                    opt_lat.push(elapsed);
                    opt_wall += elapsed;
                    opt_out = outcome;
                    opt_peak = opt_peak.max(sample.peak_ram_bytes);
                    opt_cpu = sample.cpu_percent;
                }
            }
        }
        dash.end_line();
    }

    // Use median wall as representative (sum/n ≈ mean; report mean wall of measured runs)
    let n_mean = if measured > 0 {
        normal_wall / measured as u32
    } else {
        Duration::ZERO
    };
    let o_mean = if measured > 0 {
        opt_wall / measured as u32
    } else {
        Duration::ZERO
    };

    let profile = config.profile.as_str();
    let normal_m = build_measurement(
        name,
        category,
        EngineKind::Normal,
        profile,
        n_mean,
        &normal_lat,
        normal_out.bytes,
        normal_out.files,
        normal_peak,
        normal_cpu,
        normal_out.errors,
        normal_out.correctness_ok,
        normal_out.cache_hit_ratio,
        normal_out.notes,
    );
    let opt_m = build_measurement(
        name,
        category,
        EngineKind::Optimized,
        profile,
        o_mean,
        &opt_lat,
        opt_out.bytes,
        opt_out.files,
        opt_peak,
        opt_cpu,
        opt_out.errors,
        opt_out.correctness_ok,
        opt_out.cache_hit_ratio,
        opt_out.notes,
    );

    let cmp = ComparisonResult::from_pair(normal_m, opt_m);
    dash.side_by_side(&cmp);
    Ok(cmp)
}
