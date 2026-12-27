use anyhow::{bail, Context, Result};
use clap::Parser;
use kloudcode_bench::bench::runner::{default_categories_or, run_benchmarks};
use kloudcode_bench::cli::{Cli, Commands};
use kloudcode_bench::config::BenchmarkConfig;
use kloudcode_bench::dataset;
use kloudcode_bench::report;
use kloudcode_bench::types::Category;
use std::path::PathBuf;

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Generate { profile, seed, out } => {
            let profile = profile.into();
            let meta = dataset::generate_dataset(PathBuf::from(out).as_path(), profile, seed)?;
            println!(
                "Generated profile={} files={} bytes={} root={}",
                meta.profile,
                meta.file_count,
                meta.total_bytes,
                meta.root.display()
            );
        }
        Commands::Benchmark {
            profile,
            all,
            category,
            warmup,
            runs,
            quiet,
            dataset_root,
            reports,
        } => {
            let profile = profile.into();
            let category = category.map(Into::into);
            if !all && category.is_none() {
                // Default: run the common subset (not literally empty)
            }
            let categories = default_categories_or(all, category);
            if categories.is_empty() {
                bail!("no categories selected; pass --all or --category <name>");
            }

            // Adaptive runs: short benches keep 20; allow override
            let mut config = BenchmarkConfig::for_profile(profile);
            config.categories = categories;
            config.warmup_runs = warmup.max(1);
            config.measured_runs = runs.max(1);
            config.quiet = quiet;
            config.dataset_root = PathBuf::from(dataset_root);
            config.reports_dir = PathBuf::from(reports);
            config.work_root = PathBuf::from("bench_work");

            // For full --all on large+ profiles, bump noisy ops via config already.
            if matches!(
                profile,
                kloudcode_bench::types::Profile::Xl | kloudcode_bench::types::Profile::Stress
            ) && all
            {
                // Keep measured runs but warn about duration
                if !quiet {
                    eprintln!(
                        "Note: XL/Stress + --all can take a long time on 16GB laptops. \
                         Dataset stays within configured disk/memory limits."
                    );
                }
            }

            let suite = run_benchmarks(&config).context("benchmark suite")?;
            report::write_all(&suite, &config.reports_dir)?;
            println!(
                "\nWrote reports to {} ({} comparisons, {:.1}s)",
                config.reports_dir.display(),
                suite.comparisons.len(),
                suite.total_wall_secs
            );
        }
        Commands::Report { dir } => {
            let suite = report::regenerate_from_latest(PathBuf::from(&dir).as_path())?;
            println!(
                "Regenerated reports in {} from latest-summary.json ({} comparisons)",
                dir,
                suite.comparisons.len()
            );
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn _ensure_category_parse() {
    let _ = Category::parse("search");
}
