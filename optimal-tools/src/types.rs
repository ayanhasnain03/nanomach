use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// Dataset size profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Small,
    Medium,
    Large,
    Xl,
    Stress,
}

impl Profile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::Xl => "xl",
            Self::Stress => "stress",
        }
    }

    pub fn file_count(self) -> usize {
        match self {
            Self::Small => 1_000,
            Self::Medium => 5_000,
            Self::Large => 10_000,
            Self::Xl => 25_000,
            Self::Stress => 50_000,
        }
    }

    pub fn avg_file_size_bytes(self) -> usize {
        match self {
            Self::Small => 10 * 1024,
            Self::Medium => 20 * 1024,
            Self::Large => 30 * 1024,
            Self::Xl => 40 * 1024,
            Self::Stress => 50 * 1024,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            "xl" => Some(Self::Xl),
            "stress" => Some(Self::Stress),
            _ => None,
        }
    }

    pub fn all() -> &'static [Profile] {
        &[
            Self::Small,
            Self::Medium,
            Self::Large,
            Self::Xl,
            Self::Stress,
        ]
    }
}

impl std::fmt::Display for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Benchmark category selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Discovery,
    Search,
    Hashing,
    Indexing,
    Intelligence,
    Cache,
    Editing,
    Context,
    Concurrency,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Discovery => "discovery",
            Self::Search => "search",
            Self::Hashing => "hashing",
            Self::Indexing => "indexing",
            Self::Intelligence => "intelligence",
            Self::Cache => "cache",
            Self::Editing => "editing",
            Self::Context => "context",
            Self::Concurrency => "concurrency",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "discovery" => Some(Self::Discovery),
            "search" => Some(Self::Search),
            "hashing" => Some(Self::Hashing),
            "indexing" => Some(Self::Indexing),
            "intelligence" | "code" | "parse" => Some(Self::Intelligence),
            "cache" => Some(Self::Cache),
            "editing" | "edit" => Some(Self::Editing),
            "context" | "ai" => Some(Self::Context),
            "concurrency" | "concurrent" => Some(Self::Concurrency),
            _ => None,
        }
    }

    pub fn all() -> &'static [Category] {
        &[
            Self::Discovery,
            Self::Search,
            Self::Hashing,
            Self::Indexing,
            Self::Intelligence,
            Self::Cache,
            Self::Editing,
            Self::Context,
            Self::Concurrency,
        ]
    }
}

impl std::fmt::Display for Category {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Normal,
    Optimized,
}

impl EngineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Optimized => "optimized",
        }
    }
}

impl std::fmt::Display for EngineKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchMatch {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HashResult {
    pub path: PathBuf,
    pub algorithm: String,
    pub digest: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub is_binary: bool,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SymbolInfo {
    pub name: String,
    pub kind: String,
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditOp {
    pub path: PathBuf,
    pub find: String,
    pub replace: String,
    pub expected_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditResult {
    pub path: PathBuf,
    pub success: bool,
    pub conflict: bool,
    pub rolled_back: bool,
    pub bytes_written: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IndexStats {
    pub files_indexed: usize,
    pub symbols: usize,
    pub bytes_indexed: u64,
    pub incremental: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextBundle {
    pub files: Vec<PathBuf>,
    pub symbols: Vec<String>,
    pub estimated_tokens: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LatencyStats {
    pub samples_ns: Vec<u64>,
}

impl LatencyStats {
    pub fn push(&mut self, d: Duration) {
        self.samples_ns.push(d.as_nanos() as u64);
    }

    pub fn sort_samples(&mut self) {
        self.samples_ns.sort_unstable();
    }

    pub fn percentile(&self, p: f64) -> Duration {
        if self.samples_ns.is_empty() {
            return Duration::ZERO;
        }
        let mut sorted = self.samples_ns.clone();
        sorted.sort_unstable();
        let idx = ((p / 100.0) * (sorted.len() as f64 - 1.0)).round() as usize;
        Duration::from_nanos(sorted[idx.min(sorted.len() - 1)])
    }

    pub fn min(&self) -> Duration {
        self.samples_ns
            .iter()
            .copied()
            .min()
            .map(Duration::from_nanos)
            .unwrap_or(Duration::ZERO)
    }

    pub fn max(&self) -> Duration {
        self.samples_ns
            .iter()
            .copied()
            .max()
            .map(Duration::from_nanos)
            .unwrap_or(Duration::ZERO)
    }

    pub fn mean(&self) -> Duration {
        if self.samples_ns.is_empty() {
            return Duration::ZERO;
        }
        let sum: u128 = self.samples_ns.iter().map(|&x| x as u128).sum();
        Duration::from_nanos((sum / self.samples_ns.len() as u128) as u64)
    }

    pub fn median(&self) -> Duration {
        self.percentile(50.0)
    }

    pub fn p95(&self) -> Duration {
        self.percentile(95.0)
    }

    pub fn p99(&self) -> Duration {
        self.percentile(99.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceSample {
    pub cpu_percent: f32,
    pub ram_bytes: u64,
    pub peak_ram_bytes: u64,
    pub worker_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchMeasurement {
    pub name: String,
    pub category: String,
    pub engine: EngineKind,
    pub profile: String,
    pub wall_time_ns: u64,
    pub latency: LatencySummary,
    pub ops_per_sec: f64,
    pub files_per_sec: f64,
    pub mb_per_sec: f64,
    pub bytes_processed: u64,
    pub files_processed: u64,
    pub cache_hit_ratio: Option<f64>,
    pub cpu_percent: f32,
    pub peak_ram_bytes: u64,
    pub error_count: u64,
    pub correctness_ok: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatencySummary {
    pub median_ns: u64,
    pub p95_ns: u64,
    pub p99_ns: u64,
    pub min_ns: u64,
    pub max_ns: u64,
    pub mean_ns: u64,
    pub samples: usize,
}

impl From<&LatencyStats> for LatencySummary {
    fn from(s: &LatencyStats) -> Self {
        Self {
            median_ns: s.median().as_nanos() as u64,
            p95_ns: s.p95().as_nanos() as u64,
            p99_ns: s.p99().as_nanos() as u64,
            min_ns: s.min().as_nanos() as u64,
            max_ns: s.max().as_nanos() as u64,
            mean_ns: s.mean().as_nanos() as u64,
            samples: s.samples_ns.len(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonResult {
    pub name: String,
    pub category: String,
    pub profile: String,
    pub normal: BenchMeasurement,
    pub optimized: BenchMeasurement,
    pub speedup: f64,
    pub time_reduction_pct: f64,
    pub throughput_improvement_pct: f64,
    pub winner: String,
    pub regression: bool,
}

impl ComparisonResult {
    pub fn from_pair(normal: BenchMeasurement, optimized: BenchMeasurement) -> Self {
        let n_t = normal.wall_time_ns as f64;
        let o_t = optimized.wall_time_ns as f64;
        let speedup = if o_t > 0.0 { n_t / o_t } else { 0.0 };
        let time_reduction_pct = if n_t > 0.0 {
            ((n_t - o_t) / n_t) * 100.0
        } else {
            0.0
        };
        let n_tp = normal.ops_per_sec.max(normal.mb_per_sec);
        let o_tp = optimized.ops_per_sec.max(optimized.mb_per_sec);
        let throughput_improvement_pct = if n_tp > 0.0 {
            ((o_tp - n_tp) / n_tp) * 100.0
        } else {
            0.0
        };
        let regression = o_t > n_t * 1.05; // >5% slower
        let winner = if (n_t - o_t).abs() / n_t.max(1.0) < 0.02 {
            "tie".to_string()
        } else if o_t < n_t {
            "optimized".to_string()
        } else {
            "normal".to_string()
        };
        Self {
            name: normal.name.clone(),
            category: normal.category.clone(),
            profile: normal.profile.clone(),
            normal,
            optimized,
            speedup,
            time_reduction_pct,
            throughput_improvement_pct,
            winner,
            regression,
        }
    }
}
