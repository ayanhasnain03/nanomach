use anyhow::Result;
use ignore::WalkBuilder;
use rayon::prelude::*;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use crate::config::ResourceLimits;
use crate::types::FileEntry;

const TEXT_EXTS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "c", "cc", "cpp", "h",
    "hpp", "cs", "rb", "php", "swift", "md", "txt", "toml", "yaml", "yml", "json", "html", "css",
    "sql", "sh",
];

pub fn discover_parallel(
    root: &Path,
    extensions: Option<&[&str]>,
    limits: &ResourceLimits,
) -> Result<Vec<FileEntry>> {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .ignore(true)
        .parents(true)
        .require_git(false)
        .threads(limits.max_index_workers);

    let exts: Option<Vec<String>> =
        extensions.map(|e| e.iter().map(|s| s.to_ascii_lowercase()).collect());

    struct LocalBuf<'a> {
        buf: Vec<FileEntry>,
        shards: &'a Mutex<Vec<Vec<FileEntry>>>,
    }
    impl Drop for LocalBuf<'_> {
        fn drop(&mut self) {
            if !self.buf.is_empty() {
                self.shards
                    .lock()
                    .unwrap()
                    .push(std::mem::take(&mut self.buf));
            }
        }
    }

    let shards: Mutex<Vec<Vec<FileEntry>>> = Mutex::new(Vec::new());

    builder.build_parallel().run(|| {
        let shards = &shards;
        let exts = &exts;
        let max_size = limits.max_file_size_bytes;
        let mut local = LocalBuf {
            buf: Vec::new(),
            shards,
        };
        Box::new(move |result| {
            let entry = match result {
                Ok(e) => e,
                Err(_) => return ignore::WalkState::Continue,
            };
            if !entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
                return ignore::WalkState::Continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if let Some(filter) = exts {
                if !filter.iter().any(|f| f == &ext) {
                    return ignore::WalkState::Continue;
                }
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => return ignore::WalkState::Continue,
            };
            if meta.len() > max_size {
                return ignore::WalkState::Continue;
            }
            let is_binary = if ext == "bin" {
                true
            } else if TEXT_EXTS.iter().any(|t| *t == ext) {
                false
            } else {
                looks_binary_quick(path)
            };
            local.buf.push(FileEntry {
                path: path.to_path_buf(),
                size: meta.len(),
                is_binary,
                extension: ext,
            });
            if local.buf.len() >= 256 {
                shards.lock().unwrap().push(std::mem::take(&mut local.buf));
            }
            ignore::WalkState::Continue
        })
    });

    let mut out: Vec<FileEntry> = shards.into_inner().unwrap().into_iter().flatten().collect();
    out.par_sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn looks_binary_quick(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    use std::io::Read;
    let mut buf = [0u8; 512];
    let mut file = file;
    let n = file.read(&mut buf).unwrap_or(0);
    buf[..n].contains(&0)
}
