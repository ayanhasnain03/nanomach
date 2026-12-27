mod csv_out;
mod html;
mod markdown;
mod summary;

use anyhow::Result;
use std::fs;
use std::path::Path;

use crate::bench::BenchSuiteResult;

pub fn write_all(suite: &BenchSuiteResult, reports_dir: &Path) -> Result<()> {
    fs::create_dir_all(reports_dir)?;

    let json_path = reports_dir.join("latest-summary.json");
    fs::write(&json_path, serde_json::to_string_pretty(suite)?)?;

    let md = markdown::render(suite);
    fs::write(reports_dir.join("latest-summary.md"), md)?;

    csv_out::write_category_csvs(suite, reports_dir)?;
    html::write_optional(suite, reports_dir)?;

    let final_md = summary::final_insights(suite);
    let mut existing = fs::read_to_string(reports_dir.join("latest-summary.md")).unwrap_or_default();
    existing.push_str("\n\n");
    existing.push_str(&final_md);
    fs::write(reports_dir.join("latest-summary.md"), existing)?;

    Ok(())
}

pub fn regenerate_from_latest(reports_dir: &Path) -> Result<BenchSuiteResult> {
    let raw = fs::read_to_string(reports_dir.join("latest-summary.json"))?;
    let suite: BenchSuiteResult = serde_json::from_str(&raw)?;
    write_all(&suite, reports_dir)?;
    Ok(suite)
}
