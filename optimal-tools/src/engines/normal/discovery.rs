use anyhow::Result;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

use crate::types::FileEntry;

pub fn discover_walkdir(root: &Path, extensions: Option<&[&str]>) -> Result<Vec<FileEntry>> {
    let mut out = Vec::new();
    for entry in WalkDir::new(root).follow_links(false).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if !entry.file_type().is_file() {
            continue;
        }
        // Skip ignored dirs by path segment
        if path.components().any(|c| {
            let s = c.as_os_str().to_string_lossy();
            s == "node_modules" || s == "target" || s == ".cache" || s == "dist" || s == ".git"
        }) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(filter) = extensions {
            if !filter.iter().any(|f| f.eq_ignore_ascii_case(&ext)) {
                continue;
            }
        }
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_binary = ext == "bin" || looks_binary(path);
        out.push(FileEntry {
            path: path.to_path_buf(),
            size: meta.len(),
            is_binary,
            extension: ext,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn looks_binary(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let sample = &bytes[..bytes.len().min(512)];
    sample.iter().filter(|&&b| b == 0).count() > 0
        || sample.iter().filter(|&&b| b < 9 && b != b'\n' && b != b'\r' && b != b'\t').count() > 8
}
