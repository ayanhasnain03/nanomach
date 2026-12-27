use std::time::{Duration, Instant};

use crate::types::{BenchMeasurement, EngineKind, LatencyStats, LatencySummary};

pub struct RunTimer {
    start: Instant,
}

impl RunTimer {
    pub fn start() -> Self {
        Self {
            start: Instant::now(),
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }
}

pub fn aggregate_latencies(samples: &[Duration]) -> LatencyStats {
    let mut stats = LatencyStats::default();
    for s in samples {
        stats.push(*s);
    }
    stats
}

pub fn build_measurement(
    name: &str,
    category: &str,
    engine: EngineKind,
    profile: &str,
    wall: Duration,
    latencies: &LatencyStats,
    bytes_processed: u64,
    files_processed: u64,
    peak_ram: u64,
    cpu: f32,
    errors: u64,
    correctness_ok: bool,
    cache_hit_ratio: Option<f64>,
    notes: Vec<String>,
) -> BenchMeasurement {
    let secs = wall.as_secs_f64().max(1e-9);
    let ops = if latencies.samples_ns.is_empty() {
        1.0 / secs
    } else {
        latencies.samples_ns.len() as f64 / secs
    };
    BenchMeasurement {
        name: name.into(),
        category: category.into(),
        engine,
        profile: profile.into(),
        wall_time_ns: wall.as_nanos() as u64,
        latency: LatencySummary::from(latencies),
        ops_per_sec: ops,
        files_per_sec: files_processed as f64 / secs,
        mb_per_sec: (bytes_processed as f64 / (1024.0 * 1024.0)) / secs,
        bytes_processed,
        files_processed,
        cache_hit_ratio,
        cpu_percent: cpu,
        peak_ram_bytes: peak_ram,
        error_count: errors,
        correctness_ok,
        notes,
    }
}

/// Alternate engine order to reduce systematic bias.
pub fn engine_order(run_idx: usize, alternate: bool) -> [EngineKind; 2] {
    if !alternate || run_idx % 2 == 0 {
        [EngineKind::Normal, EngineKind::Optimized]
    } else {
        [EngineKind::Optimized, EngineKind::Normal]
    }
}
