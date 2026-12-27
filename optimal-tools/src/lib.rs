//! KloudCode Performance Benchmark Lab
//!
//! Compares a traditional (Normal) engine against an Optimized Rust code-intelligence
//! engine across discovery, search, hashing, indexing, editing, and concurrency.

pub mod bench;
pub mod cli;
pub mod config;
pub mod correctness;
pub mod dataset;
pub mod engines;
pub mod monitor;
pub mod report;
pub mod types;

pub use config::{BenchmarkConfig, LaptopProfile, ResourceLimits, WriteMode};
pub use types::*;
