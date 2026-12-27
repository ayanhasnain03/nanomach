//! Live workspace briefing — used by system prompts and `project_overview`.

use std::fs;
use std::path::{Path, PathBuf};

use super::root;

/// Compact live snapshot of the workspace so the model starts oriented.
pub fn project_briefing() -> String {
    let root = root();
    let mut sections: Vec<String> = Vec::new();

    sections.push(format!("# Live workspace\nroot: {}", root.display()));

    if let Some(manifest) = detect_manifests(&root) {
        sections.push(format!("# Project identity\n{manifest}"));
    }

    if let Some(readme) = read_capped(&root.join("README.md"), 2_500)
        .or_else(|| read_capped(&root.join("readme.md"), 2_500))
        .or_else(|| read_capped(&root.join("README"), 2_500))
    {
        sections.push(format!("# README excerpt\n{readme}"));
    }

    if let Some(tree) = top_level_listing(&root) {
        sections.push(format!("# Top-level\n{tree}"));
    }

    if let Some(src) = source_hint(&root) {
        sections.push(format!("# Source hints\n{src}"));
    }

    if let Some(git) = quick_git(&root) {
        sections.push(format!("# Git\n{git}"));
    }

    sections.push(
        "# Briefing note\nThis briefing is a starting map only. For deep answers, still use tools \
(project_overview, read_file, code_search) — do not invent beyond what you verify."
            .into(),
    );

    sections.join("\n\n")
}

/// Richer overview for the `project_overview` tool.
pub fn project_overview_report() -> String {
    let root = root();
    let mut out = String::with_capacity(8_000);

    out.push_str(&format!("project overview — {}\n\n", root.display()));

    if let Some(manifest) = detect_manifests(&root) {
        out.push_str("## identity\n");
        out.push_str(&manifest);
        out.push_str("\n\n");
    }

    if let Some(readme) = read_capped(&root.join("README.md"), 4_000)
        .or_else(|| read_capped(&root.join("readme.md"), 4_000))
    {
        out.push_str("## readme\n");
        out.push_str(&readme);
        out.push_str("\n\n");
    }

    if let Some(tree) = top_level_listing(&root) {
        out.push_str("## top-level\n");
        out.push_str(&tree);
        out.push_str("\n\n");
    }

    let candidates = key_files(&root);
    if !candidates.is_empty() {
        out.push_str("## key files (previews)\n");
        for path in candidates {
            let rel = path.strip_prefix(&root).unwrap_or(&path);
            match read_capped(&path, 1_800) {
                Some(body) => {
                    out.push_str(&format!("### {}\n{}\n\n", rel.display(), body));
                }
                None => {
                    out.push_str(&format!("### {}  (unreadable)\n\n", rel.display()));
                }
            }
        }
    }

    if let Some(src) = source_hint(&root) {
        out.push_str("## source layout\n");
        out.push_str(&src);
        out.push_str("\n\n");
    }

    if let Some(git) = quick_git(&root) {
        out.push_str("## git\n");
        out.push_str(&git);
        out.push('\n');
    }

    out.push_str(
        "\n## how to explain this to the user\n\
         Cover purpose, stack, architecture (modules + data/control flow), and where to look next. \
         Do not dump only a directory tree.\n",
    );

    out
}

fn detect_manifests(root: &Path) -> Option<String> {
    let mut parts = Vec::new();

    if let Some(cargo) = read_capped(&root.join("Cargo.toml"), 2_000) {
        let name = toml_string(&cargo, "name");
        let desc = toml_string(&cargo, "description");
        let ver = toml_string(&cargo, "version");
        parts.push(format!(
            "kind: Rust (Cargo)\nname: {}\nversion: {}\ndescription: {}\n--- Cargo.toml ---\n{}",
            name.unwrap_or_else(|| "(unknown)".into()),
            ver.unwrap_or_else(|| "(unknown)".into()),
            desc.unwrap_or_else(|| "(none)".into()),
            cargo
        ));
    }

    if let Some(pkg) = read_capped(&root.join("package.json"), 2_000) {
        parts.push(format!("kind: Node (package.json)\n{pkg}"));
    }

    if let Some(py) = read_capped(&root.join("pyproject.toml"), 1_500) {
        parts.push(format!("kind: Python (pyproject.toml)\n{py}"));
    } else if root.join("requirements.txt").is_file() {
        if let Some(req) = read_capped(&root.join("requirements.txt"), 800) {
            parts.push(format!("kind: Python (requirements.txt)\n{req}"));
        }
    }

    if let Some(gomod) = read_capped(&root.join("go.mod"), 800) {
        parts.push(format!("kind: Go\n{gomod}"));
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

fn toml_string(src: &str, key: &str) -> Option<String> {
    let needle = format!("{key} =");
    for line in src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix(&needle) {
            let v = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn top_level_listing(root: &Path) -> Option<String> {
    let rd = fs::read_dir(root).ok()?;
    let mut entries: Vec<(String, &'static str)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name != ".github" {
            continue;
        }
        if matches!(
            name.as_str(),
            "target" | "node_modules" | "dist" | "build" | "__pycache__" | ".git"
        ) {
            continue;
        }
        let kind = match entry.file_type() {
            Ok(t) if t.is_dir() => "dir",
            Ok(t) if t.is_file() => "file",
            _ => "other",
        };
        entries.push((name, kind));
    }
    entries.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    if entries.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (name, kind) in entries.into_iter().take(60) {
        out.push_str(kind);
        out.push('\t');
        out.push_str(&name);
        out.push('\n');
    }
    Some(out)
}

fn source_hint(root: &Path) -> Option<String> {
    let mut chunks = Vec::new();
    for rel in ["src", "lib", "app", "crates", "packages", "optimal-tools/src"] {
        let dir = root.join(rel);
        if !dir.is_dir() {
            continue;
        }
        if let Some(listing) = shallow_dir(&dir, 40) {
            chunks.push(format!("{rel}/\n{listing}"));
        }
    }
    if chunks.is_empty() {
        None
    } else {
        Some(chunks.join("\n"))
    }
}

fn shallow_dir(dir: &Path, limit: usize) -> Option<String> {
    let rd = fs::read_dir(dir).ok()?;
    let mut names: Vec<(String, &'static str)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let kind = match entry.file_type() {
            Ok(t) if t.is_dir() => "dir",
            Ok(t) if t.is_file() => "file",
            _ => "other",
        };
        names.push((name, kind));
    }
    names.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    if names.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (name, kind) in names.into_iter().take(limit) {
        out.push_str("  ");
        out.push_str(kind);
        out.push('\t');
        out.push_str(&name);
        out.push('\n');
    }
    Some(out)
}

fn key_files(root: &Path) -> Vec<PathBuf> {
    const CANDIDATES: &[&str] = &[
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "go.mod",
        "src/main.rs",
        "src/lib.rs",
        "src/app/mod.rs",
        "src/agent/mod.rs",
        "src/agent/runtime.rs",
        "src/tools/mod.rs",
        "src/index.ts",
        "src/main.ts",
        "src/main.py",
        "main.py",
        "app.py",
        "index.js",
        "index.ts",
    ];
    let mut out = Vec::new();
    for rel in CANDIDATES {
        let p = root.join(rel);
        if p.is_file() {
            out.push(p);
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

fn quick_git(root: &Path) -> Option<String> {
    let head = root.join(".git").join("HEAD");
    let head_txt = fs::read_to_string(head).ok()?;
    let branch = head_txt
        .trim()
        .strip_prefix("ref: refs/heads/")
        .unwrap_or(head_txt.trim());
    Some(format!("branch: {branch}"))
}

fn read_capped(path: &Path, max_chars: usize) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut s: String = trimmed.chars().take(max_chars).collect();
    if trimmed.chars().count() > max_chars {
        s.push_str("\n…(truncated)");
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_string_reads_name() {
        let src = "[package]\nname = \"ai-computer-agent\"\nversion = \"0.1.0\"\n";
        assert_eq!(
            toml_string(src, "name").as_deref(),
            Some("ai-computer-agent")
        );
    }

    #[test]
    fn overview_mentions_root() {
        let _ = crate::workspace::init();
        let report = project_overview_report();
        assert!(report.contains("project overview"));
    }
}
