mod cache_bench;
mod concurrency;
mod context;
mod discovery;
mod editing;
mod harness;
mod hashing;
mod indexing;
mod intelligence;
mod search;

use anyhow::Result;
use std::path::Path;

use crate::bench::dashboard::Dashboard;
use crate::config::BenchmarkConfig;
use crate::engines::traits::Engine;
use crate::types::{Category, ComparisonResult};

pub fn run_category(
    category: Category,
    root: &Path,
    config: &BenchmarkConfig,
    normal: &dyn Engine,
    optimized: &dyn Engine,
    dash: &Dashboard,
) -> Result<Vec<ComparisonResult>> {
    match category {
        Category::Discovery => discovery::run(root, config, normal, optimized, dash),
        Category::Search => search::run(root, config, normal, optimized, dash),
        Category::Hashing => hashing::run(root, config, normal, optimized, dash),
        Category::Indexing => indexing::run(root, config, normal, optimized, dash),
        Category::Intelligence => intelligence::run(root, config, normal, optimized, dash),
        Category::Cache => cache_bench::run(root, config, normal, optimized, dash),
        Category::Editing => editing::run(root, config, normal, optimized, dash),
        Category::Context => context::run(root, config, normal, optimized, dash),
        Category::Concurrency => concurrency::run(root, config, normal, optimized, dash),
    }
}
