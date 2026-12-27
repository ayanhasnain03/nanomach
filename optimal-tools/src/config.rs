use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::types::{Category, Profile};

/// Edit durability vs speed tradeoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WriteMode {
    /// Atomic temp+rename only — no backup, no fsync. Fastest (bench default).
    #[default]
    Draft,
    /// Sidecar undo backup + atomic rename, no fsync.
    Safe,
    /// Backup + compact journal + sync_data on commit.
    Durable,
}

impl WriteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Safe => "safe",
            Self::Durable => "durable",
        }
    }

    pub fn wants_backup(self) -> bool {
        !matches!(self, Self::Draft)
    }

    pub fn wants_fsync(self) -> bool {
        matches!(self, Self::Durable)
    }

    pub fn wants_journal(self) -> bool {
        matches!(self, Self::Durable)
    }
}

/// Resource limits tuned for a 16GB Ryzen 7 laptop.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceLimits {
    pub max_worker_threads: usize,
    pub max_search_workers: usize,
    pub max_index_workers: usize,
    pub max_parser_workers: usize,
    pub max_concurrent_edits: usize,
    pub max_validation_jobs: usize,
    pub max_queued_tasks: usize,
    pub max_cache_bytes: u64,
    pub max_index_memory_bytes: u64,
    pub max_engine_memory_bytes: u64,
    pub max_file_size_bytes: u64,
    pub mmap_threshold_bytes: u64,
    pub cancellation_timeout_ms: u64,
    pub memory_pressure_threshold: f64,
    pub write_mode: WriteMode,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        LaptopProfile::default().limits()
    }
}

/// Default laptop profile for AMD Ryzen 7 7435HS / 16GB RAM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaptopProfile {
    pub name: String,
    pub cpu_cores: usize,
    pub ram_gb: usize,
}

impl Default for LaptopProfile {
    fn default() -> Self {
        Self {
            name: "ryzen7-7435hs-16gb".into(),
            cpu_cores: num_cpus::get(),
            ram_gb: 16,
        }
    }
}

impl LaptopProfile {
    pub fn limits(&self) -> ResourceLimits {
        let cores = self.cpu_cores.max(2);
        // Leave headroom for OS + Bun/TS tooling on 16GB machine.
        // Spec initial laptop profile: 4–8 index/search workers.
        let index_workers = cores.clamp(4, 8);
        let search_workers = cores.clamp(4, 8);
        ResourceLimits {
            max_worker_threads: cores.clamp(4, 8),
            max_search_workers: search_workers,
            max_index_workers: index_workers,
            max_parser_workers: cores.clamp(2, 4),
            // NTFS contends hard past ~4 parallel writers of small files.
            max_concurrent_edits: 4,
            max_validation_jobs: cores.clamp(2, 4),
            max_queued_tasks: 256,
            max_cache_bytes: 512 * 1024 * 1024, // 512 MiB
            max_index_memory_bytes: 768 * 1024 * 1024,
            max_engine_memory_bytes: 2 * 1024 * 1024 * 1024, // ~2 GiB budget
            max_file_size_bytes: 32 * 1024 * 1024,
            mmap_threshold_bytes: 256 * 1024,
            cancellation_timeout_ms: 120_000,
            memory_pressure_threshold: 0.85,
            write_mode: WriteMode::Draft,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkConfig {
    pub profile: Profile,
    pub categories: Vec<Category>,
    pub dataset_root: PathBuf,
    pub work_root: PathBuf,
    pub reports_dir: PathBuf,
    pub warmup_runs: usize,
    pub measured_runs: usize,
    pub noisy_extra_runs: usize,
    pub seed: u64,
    pub limits: ResourceLimits,
    pub alternate_engines: bool,
    pub quiet: bool,
    pub capture_env: bool,
}

impl Default for BenchmarkConfig {
    fn default() -> Self {
        Self {
            // Small by default: ~1k files — fast to generate, run, and analyze on a laptop.
            profile: Profile::Small,
            categories: Category::all().to_vec(),
            dataset_root: PathBuf::from("datasets"),
            work_root: PathBuf::from("bench_work"),
            reports_dir: PathBuf::from("reports"),
            warmup_runs: 3,
            measured_runs: 10,
            noisy_extra_runs: 5,
            seed: KLOUD_SEED,
            limits: ResourceLimits::default(),
            alternate_engines: true,
            quiet: false,
            capture_env: true,
        }
    }
}

/// Fixed seed constant (ASCII "KLOUD" packed).
pub const KLOUD_SEED: u64 = 0x4B_4C_4F_55_44_00_00_01;

impl BenchmarkConfig {
    pub fn dataset_path(&self) -> PathBuf {
        self.dataset_root.join(self.profile.as_str())
    }

    pub fn for_profile(profile: Profile) -> Self {
        Self {
            profile,
            ..Default::default()
        }
    }

    pub fn with_category(mut self, cat: Category) -> Self {
        self.categories = vec![cat];
        self
    }

    pub fn estimate_dataset_bytes(&self) -> u64 {
        let files = self.profile.file_count() as u64;
        let avg = self.profile.avg_file_size_bytes() as u64;
        // +20% overhead for large/binary/dup extras
        (files * avg * 120) / 100
    }

    pub fn fits_disk_budget(&self, available_bytes: u64) -> bool {
        // Keep dataset under 40% of available disk and under 8GB absolute.
        let needed = self.estimate_dataset_bytes();
        needed < available_bytes.saturating_mul(40) / 100 && needed < 8 * 1024 * 1024 * 1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laptop_limits_are_bounded() {
        let lim = ResourceLimits::default();
        assert!(lim.max_worker_threads >= 4);
        assert!(lim.max_concurrent_edits <= 4);
        assert_eq!(lim.write_mode, WriteMode::Draft);
        assert_eq!(lim.max_engine_memory_bytes, 2 * 1024 * 1024 * 1024);
    }
}
