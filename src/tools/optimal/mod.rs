//! Natasha bridge to the KloudCode OptimizedEngine.
//!
//! Reuses the benchmarked parallel/cached engines for discovery, search,
//! hashing, indexing, symbols, edits, and context preparation.

pub mod engine;
mod tools;

pub use tools::register;
