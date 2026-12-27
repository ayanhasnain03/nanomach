use clap::{Parser, Subcommand, ValueEnum};

use crate::types::{Category, Profile};

#[derive(Debug, Parser)]
#[command(
    name = "kloudcode_bench",
    about = "KloudCode Performance Benchmark Lab — Normal vs Optimized engines",
    version
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Generate a deterministic synthetic repository dataset
    Generate {
        #[arg(long, value_enum, default_value = "small")]
        profile: ProfileArg,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long, default_value = "datasets")]
        out: String,
    },

    /// Run benchmarks comparing Normal vs Optimized engines
    Benchmark {
        #[arg(long, value_enum, default_value = "small")]
        profile: ProfileArg,
        /// Run all benchmark categories
        #[arg(long)]
        all: bool,
        #[arg(long, value_enum)]
        category: Option<CategoryArg>,
        #[arg(long, default_value_t = 3)]
        warmup: usize,
        #[arg(long, default_value_t = 10)]
        runs: usize,
        #[arg(long)]
        quiet: bool,
        #[arg(long, default_value = "datasets")]
        dataset_root: String,
        #[arg(long, default_value = "reports")]
        reports: String,
    },

    /// Regenerate human-readable reports from latest-summary.json
    Report {
        #[arg(long, default_value = "reports")]
        dir: String,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ProfileArg {
    Small,
    Medium,
    Large,
    Xl,
    Stress,
}

impl From<ProfileArg> for Profile {
    fn from(p: ProfileArg) -> Self {
        match p {
            ProfileArg::Small => Profile::Small,
            ProfileArg::Medium => Profile::Medium,
            ProfileArg::Large => Profile::Large,
            ProfileArg::Xl => Profile::Xl,
            ProfileArg::Stress => Profile::Stress,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CategoryArg {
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

impl From<CategoryArg> for Category {
    fn from(c: CategoryArg) -> Self {
        match c {
            CategoryArg::Discovery => Category::Discovery,
            CategoryArg::Search => Category::Search,
            CategoryArg::Hashing => Category::Hashing,
            CategoryArg::Indexing => Category::Indexing,
            CategoryArg::Intelligence => Category::Intelligence,
            CategoryArg::Cache => Category::Cache,
            CategoryArg::Editing => Category::Editing,
            CategoryArg::Context => Category::Context,
            CategoryArg::Concurrency => Category::Concurrency,
        }
    }
}
