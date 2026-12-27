use anyhow::{Context, Result};
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use super::profiles::DatasetProfileSpec;
use crate::config::KLOUD_SEED;
use crate::types::Profile;

const LANGS: &[&str] = &["ts", "js", "rs", "py", "json", "md", "toml"];
const IDENTIFIERS: &[&str] = &[
    "KloudEngine",
    "indexRepository",
    "searchPattern",
    "hashContent",
    "parseSymbols",
    "applyPatch",
    "ContextAssembler",
    "WorkerPool",
    "CacheLayer",
    "IncrementalIndexer",
    "validateEdit",
    "TokenEstimator",
    "FileWatcher",
    "QueryRouter",
    "SymbolTable",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetMeta {
    pub profile: String,
    pub seed: u64,
    pub root: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
    pub text_files: usize,
    pub binary_files: usize,
    pub ignored_files: usize,
    pub duplicate_groups: usize,
    pub search_patterns: Vec<String>,
}

pub fn generate_dataset(root: &Path, profile: Profile, seed: Option<u64>) -> Result<DatasetMeta> {
    let seed = seed.unwrap_or(KLOUD_SEED);
    let spec = DatasetProfileSpec::for_profile(profile);
    let dest = root.join(profile.as_str());

    if dest.exists() {
        // Idempotent: if meta matches, reuse.
        let meta_path = dest.join(".kloudcode_meta.json");
        if meta_path.exists() {
            if let Ok(raw) = fs::read_to_string(&meta_path) {
                if let Ok(existing) = serde_json::from_str::<DatasetMeta>(&raw) {
                    if existing.seed == seed && existing.profile == profile.as_str() {
                        return Ok(existing);
                    }
                }
            }
        }
        fs::remove_dir_all(&dest).with_context(|| format!("clear old dataset at {}", dest.display()))?;
    }

    fs::create_dir_all(&dest)?;
    write_gitignore(&dest)?;

    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut total_bytes = 0u64;
    let mut text_files = 0usize;
    let mut binary_files = 0usize;
    let mut ignored_files = 0usize;
    let mut written = 0usize;

    // Nested directory layout
    let tops = ["src", "lib", "pkg", "apps", "tools", "docs", "config", "scripts"];
    let mids = ["core", "util", "api", "ui", "db", "net", "auth", "bench"];

    // Primary text files
    let primary_target = spec
        .files
        .saturating_sub(spec.binary_file_count)
        .saturating_sub(spec.ignored_dir_files)
        .saturating_sub(spec.large_file_count);

    for i in 0..primary_target {
        let top = tops[i % tops.len()];
        let mid = mids[(i / tops.len()) % mids.len()];
        let lang = LANGS[i % LANGS.len()];
        let dir = dest.join(top).join(mid).join(format!("mod_{:03}", i % 50));
        fs::create_dir_all(&dir)?;
        let name = format!("file_{:05}.{}", i, lang);
        let path = dir.join(&name);
        let target_size = jitter_size(&mut rng, spec.avg_bytes);
        let with_error = i < spec.syntax_error_files;
        let content = generate_content(&mut rng, lang, i, target_size, with_error);
        total_bytes += write_bytes(&path, &content)?;
        text_files += 1;
        written += 1;
    }

    // Large files
    for i in 0..spec.large_file_count {
        let dir = dest.join("src").join("large");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("large_{:03}.ts", i));
        let size = spec.avg_bytes * 20;
        let content = generate_content(&mut rng, "ts", 10_000 + i, size, false);
        total_bytes += write_bytes(&path, &content)?;
        text_files += 1;
        written += 1;
    }

    // Binary files
    for i in 0..spec.binary_file_count {
        let dir = dest.join("assets").join("bin");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("blob_{:03}.bin", i));
        let mut buf = vec![0u8; 4096 + (i % 2048)];
        rng.fill(&mut buf[..]);
        // Ensure high-entropy binary signature
        buf[0] = 0x00;
        buf[1] = 0xFF;
        total_bytes += write_bytes(&path, &buf)?;
        binary_files += 1;
        written += 1;
    }

    // Ignored directories (node_modules, target, .git-like)
    let ignored_dirs = ["node_modules/pkg", "target/debug", ".cache/tmp", "dist/build"];
    for (i, idir) in ignored_dirs.iter().enumerate() {
        let count = (spec.ignored_dir_files / ignored_dirs.len()).max(1);
        for j in 0..count {
            if ignored_files >= spec.ignored_dir_files {
                break;
            }
            let dir = dest.join(idir);
            fs::create_dir_all(&dir)?;
            let path = dir.join(format!("ignored_{}_{}.js", i, j));
            let content = format!("// ignored generated\nexport const x{} = {};\n", j, i);
            total_bytes += write_bytes(&path, content.as_bytes())?;
            ignored_files += 1;
            written += 1;
        }
    }

    // Duplicate content groups
    for g in 0..spec.duplicate_groups {
        let payload = generate_content(&mut rng, "rs", 50_000 + g, spec.avg_bytes / 2, false);
        for copy in 0..3 {
            let dir = dest.join("dupes").join(format!("group_{:03}", g));
            fs::create_dir_all(&dir)?;
            let path = dir.join(format!("copy_{}.rs", copy));
            total_bytes += write_bytes(&path, &payload)?;
            text_files += 1;
            written += 1;
        }
    }

    // Shared search patterns file for benchmarks
    let patterns: Vec<String> = IDENTIFIERS
        .choose_multiple(&mut rng, 8)
        .cloned()
        .map(str::to_string)
        .collect();
    let patterns_path = dest.join(".kloudcode_patterns.json");
    fs::write(&patterns_path, serde_json::to_string_pretty(&patterns)?)?;

    // Pad to requested file count if short
    while written < spec.files {
        let dir = dest.join("pad").join(format!("b{:02}", written % 20));
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("pad_{:05}.py", written));
        let content = generate_content(&mut rng, "py", written, spec.avg_bytes / 2, false);
        total_bytes += write_bytes(&path, &content)?;
        text_files += 1;
        written += 1;
    }

    let meta = DatasetMeta {
        profile: profile.as_str().to_string(),
        seed,
        root: dest.clone(),
        file_count: written,
        total_bytes,
        text_files,
        binary_files,
        ignored_files,
        duplicate_groups: spec.duplicate_groups,
        search_patterns: patterns,
    };
    fs::write(
        dest.join(".kloudcode_meta.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;
    Ok(meta)
}

fn write_gitignore(root: &Path) -> Result<()> {
    let gi = root.join(".gitignore");
    let mut f = File::create(&gi)?;
    writeln!(f, "node_modules/")?;
    writeln!(f, "target/")?;
    writeln!(f, ".cache/")?;
    writeln!(f, "dist/")?;
    writeln!(f, "*.bin")?;
    Ok(())
}

fn jitter_size(rng: &mut ChaCha8Rng, avg: usize) -> usize {
    let lo = (avg as f64 * 0.5) as usize;
    let hi = (avg as f64 * 1.5) as usize;
    rng.gen_range(lo.max(256)..=hi.max(512))
}

fn write_bytes(path: &Path, data: &[u8]) -> Result<u64> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, data)?;
    Ok(data.len() as u64)
}

fn generate_content(
    rng: &mut ChaCha8Rng,
    lang: &str,
    idx: usize,
    target_bytes: usize,
    syntax_error: bool,
) -> Vec<u8> {
    let id = IDENTIFIERS[idx % IDENTIFIERS.len()];
    let other = IDENTIFIERS[(idx / 3) % IDENTIFIERS.len()];
    let mut body = String::with_capacity(target_bytes + 256);

    match lang {
        "ts" | "js" => {
            body.push_str(&format!(
                "// module {idx}\nimport {{ {other} }} from './deps';\nexport class {id} {{\n  constructor(private value: number) {{}}\n  run(): number {{\n    return this.value + {idx};\n  }}\n}}\nexport function {id}Helper(x: number): number {{\n  return x * {idx};\n}}\n"
            ));
            if syntax_error {
                body.push_str("export function broken( {{\n");
            }
        }
        "rs" => {
            body.push_str(&format!(
                "// module {idx}\npub struct {id} {{ pub value: i64 }}\nimpl {id} {{\n  pub fn run(&self) -> i64 {{ self.value + {idx} }}\n}}\npub fn {id}_helper(x: i64) -> i64 {{ x * {idx} }}\nuse crate::{other};\n"
            ));
            if syntax_error {
                body.push_str("fn broken( {{\n");
            }
        }
        "py" => {
            body.push_str(&format!(
                "# module {idx}\nfrom .{other} import helper\n\nclass {id}:\n    def __init__(self, value: int):\n        self.value = value\n    def run(self) -> int:\n        return self.value + {idx}\n\ndef {id}_helper(x: int) -> int:\n    return x * {idx}\n"
            ));
            if syntax_error {
                body.push_str("def broken(\n");
            }
        }
        "json" => {
            body.push_str(&format!(
                "{{\n  \"name\": \"{id}\",\n  \"index\": {idx},\n  \"deps\": [\"{other}\"],\n  \"flags\": {{ \"enabled\": true }}\n"
            ));
            // Close after padding
        }
        "md" => {
            body.push_str(&format!(
                "# {id}\n\nDocument {idx} describing `{other}` and `{id}`.\n\n## Usage\n\nCall `{id}Helper` after indexing.\n\n"
            ));
        }
        "toml" => {
            body.push_str(&format!(
                "[package]\nname = \"{id}\"\nversion = \"0.1.{idx}\"\n\n[deps]\n{other} = \"1.0\"\n\n"
            ));
        }
        _ => {
            body.push_str(&format!("# {id} {idx}\n"));
        }
    }

    // Pad with deterministic filler referencing identifiers (for frequent-pattern search)
    let filler_line = format!("// marker {id} {other} searchPattern hashContent\n");
    while body.len() < target_bytes {
        body.push_str(&filler_line);
        if lang == "json" && body.len() + 32 >= target_bytes {
            break;
        }
        // occasional rare token
        if rng.gen_bool(0.02) {
            body.push_str("RARE_TOKEN_XYZZY_KLOUD\n");
        }
    }

    if lang == "json" {
        if !body.trim_end().ends_with('}') {
            body.push_str("}\n");
        }
        if syntax_error {
            body.push_str(",\n");
        }
    }

    // Trim to approximate target
    if body.len() > target_bytes + 64 {
        body.truncate(target_bytes);
        body.push('\n');
    }

    body.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn deterministic_generation() {
        let dir = tempdir().unwrap();
        let a = generate_dataset(dir.path(), Profile::Small, Some(42)).unwrap();
        let dir2 = tempdir().unwrap();
        let b = generate_dataset(dir2.path(), Profile::Small, Some(42)).unwrap();
        assert_eq!(a.file_count, b.file_count);
        assert_eq!(a.total_bytes, b.total_bytes);
        assert_eq!(a.search_patterns, b.search_patterns);
    }
}
