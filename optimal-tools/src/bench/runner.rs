use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::time::Instant;

use super::categories;
use super::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::dataset;
use crate::engines::normal::NormalEngine;
use crate::engines::optimized::OptimizedEngine;
use crate::engines::traits::Engine;
use crate::monitor::EnvCapture;
use crate::types::{Category, ComparisonResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchSuiteResult {
    pub profile: String,
    pub categories: Vec<String>,
    pub comparisons: Vec<ComparisonResult>,
    pub env: EnvCapture,
    pub config: BenchConfigSnapshot,
    pub dataset_files: usize,
    pub dataset_bytes: u64,
    pub total_wall_secs: f64,
    pub startup_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchConfigSnapshot {
    pub warmup_runs: usize,
    pub measured_runs: usize,
    pub seed: u64,
    pub max_workers: usize,
    pub max_cache_bytes: u64,
    pub max_engine_memory_bytes: u64,
}

pub fn run_benchmarks(config: &BenchmarkConfig) -> Result<BenchSuiteResult> {
    let startup = Instant::now();
    let dash = Dashboard::new(config.quiet);

    // Generate / reuse dataset
    let meta = dataset::generate_dataset(&config.dataset_root, config.profile, Some(config.seed))
        .context("dataset generation")?;
    let root = meta.root.clone();

    fs::create_dir_all(&config.work_root)?;
    fs::create_dir_all(&config.reports_dir)?;

    let normal = NormalEngine::new(config.limits.clone());
    let optimized = OptimizedEngine::new(config.limits.clone());

    // Bound rayon global pool (ignore error if already initialized)
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(config.limits.max_worker_threads)
        .build_global();

    let cats: Vec<String> = config.categories.iter().map(|c| c.to_string()).collect();
    dash.header(config.profile.as_str(), &cats);

    let startup_ms = startup.elapsed().as_millis() as u64;
    let suite_start = Instant::now();
    let mut comparisons = Vec::new();

    for cat in &config.categories {
        dash.end_line();
        let results = categories::run_category(
            *cat,
            &root,
            config,
            &normal as &dyn Engine,
            &optimized as &dyn Engine,
            &dash,
        )
        .with_context(|| format!("category {cat}"))?;
        comparisons.extend(results);
    }

    let env = if config.capture_env {
        EnvCapture::capture()
    } else {
        EnvCapture {
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            cpu_cores: num_cpus::get(),
            total_memory_bytes: 0,
            rustc_version: "skipped".into(),
            hostname: "skipped".into(),
            timestamp: chrono::Utc::now().to_rfc3339(),
        }
    };

    Ok(BenchSuiteResult {
        profile: config.profile.as_str().into(),
        categories: cats,
        comparisons,
        env,
        config: BenchConfigSnapshot {
            warmup_runs: config.warmup_runs,
            measured_runs: config.measured_runs,
            seed: config.seed,
            max_workers: config.limits.max_worker_threads,
            max_cache_bytes: config.limits.max_cache_bytes,
            max_engine_memory_bytes: config.limits.max_engine_memory_bytes,
        },
        dataset_files: meta.file_count,
        dataset_bytes: meta.total_bytes,
        total_wall_secs: suite_start.elapsed().as_secs_f64(),
        startup_ms,
    })
}

pub fn default_categories_or(all: bool, category: Option<Category>) -> Vec<Category> {
    if let Some(c) = category {
        vec![c]
    } else if all {
        Category::all().to_vec()
    } else {
        // Sensible default subset for quicker runs
        vec![
            Category::Discovery,
            Category::Search,
            Category::Hashing,
            Category::Indexing,
            Category::Editing,
            Category::Concurrency,
        ]
    }
}
