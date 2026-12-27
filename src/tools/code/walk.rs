use std::path::{Path, PathBuf};

use super::lang::detect_language;
use crate::tools::optimal::engine;
use crate::tools::paths::display_path;
use crate::tools::traits::ToolError;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    "__pycache__",
    ".venv",
    "venv",
    "vendor",
    ".idea",
    ".vscode",
    "coverage",
];

pub fn is_source_file(path: &Path) -> bool {
    detect_language(path).is_some()
}

pub fn should_skip_dir(name: &str) -> bool {
    SKIP_DIRS.iter().any(|d| *d == name)
}

/// Collect source files via OptimizedEngine discovery (git-aware, parallel).
pub fn collect_source_files(root: &Path, max_files: usize) -> Result<Vec<PathBuf>, ToolError> {
    if !root.exists() {
        return Err(ToolError::msg(format!(
            "path not found: {}",
            display_path(root)
        )));
    }

    if root.is_file() {
        return if is_source_file(root) {
            Ok(vec![root.to_path_buf()])
        } else {
            Ok(Vec::new())
        };
    }

    let entries = engine::discover_filtered(root, engine::SOURCE_EXTS)?;
    let mut files: Vec<PathBuf> = entries
        .into_iter()
        .filter(|e| !e.is_binary && is_source_file(&e.path))
        .map(|e| e.path)
        .take(max_files)
        .collect();

    // Fallback for tiny / non-git trees where ignore walker returns nothing unexpected.
    if files.is_empty() {
        files = walkdir_fallback(root, max_files)?;
    }

    Ok(files)
}

fn walkdir_fallback(root: &Path, max_files: usize) -> Result<Vec<PathBuf>, ToolError> {
    use walkdir::WalkDir;

    let mut files = Vec::new();
    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy();
                !should_skip_dir(&name)
            } else {
                true
            }
        });

    for entry in walker {
        let entry = entry.map_err(|e| ToolError::msg(format!("walk: {e}")))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if is_source_file(path) {
            files.push(path.to_path_buf());
            if files.len() >= max_files {
                break;
            }
        }
    }
    Ok(files)
}
