use std::path::Path;

use crate::tools::optimal::engine;
use crate::tools::paths::display_path;
use crate::tools::traits::ToolError;

pub fn search_files(root: &Path, pattern: &str, max: usize) -> Result<String, ToolError> {
    // Cap engine work at `max` — avoids scanning the whole corpus when the tool
    // only displays a page of hits.
    let cap = Some(max.saturating_mul(2).max(max));
    let hits = engine::search_regex_capped(root, pattern, cap).or_else(|err| {
        if err.to_string().contains("regex") || err.to_string().contains("syntax") {
            engine::search_exact_capped(root, pattern, cap)
        } else {
            Err(err)
        }
    })?;

    let scanned_note = "optimized";
    if hits.is_empty() {
        return Ok(format!(
            "no matches for `{pattern}` in {} ({scanned_note})",
            display_path(root)
        ));
    }

    let total = hits.len();
    let mut out = format!(
        "{} match(es) for `{pattern}` ({scanned_note})\n",
        total.min(max)
    );
    for h in hits.into_iter().take(max) {
        let trimmed = truncate_line(&h.text, 160);
        out.push_str(&format!(
            "{}:{}: {trimmed}\n",
            display_path(&h.path),
            h.line
        ));
    }
    if total > max {
        out.push_str(&format!("… truncated ({total} total)\n"));
    }
    Ok(out)
}

fn truncate_line(line: &str, max: usize) -> String {
    let trimmed = line.trim_end();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let mut s: String = trimmed.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}
