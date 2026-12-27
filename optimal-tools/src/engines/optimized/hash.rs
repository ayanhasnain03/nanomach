use anyhow::Result;
use blake3::Hasher as Blake3Hasher;
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

use super::pool::SharedPool;
use crate::config::ResourceLimits;
use crate::engines::traits::HashAlgo;
use crate::types::HashResult;

pub fn hash_parallel(
    files: &[PathBuf],
    algo: HashAlgo,
    limits: &ResourceLimits,
    pool: &SharedPool,
) -> Result<Vec<HashResult>> {
    let mut out: Vec<HashResult> = pool.install(|| {
        files
            .par_iter()
            .filter_map(|path| hash_one(path, algo, limits).ok())
            .collect()
    });
    out.par_sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn hash_one(path: &Path, algo: HashAlgo, limits: &ResourceLimits) -> Result<HashResult> {
    let meta = fs::metadata(path)?;
    let data = if meta.len() >= limits.mmap_threshold_bytes {
        let file = fs::File::open(path)?;
        let mmap = unsafe { memmap2::Mmap::map(&file)? };
        hash_bytes(&mmap, algo)?
    } else {
        let bytes = fs::read(path)?;
        hash_bytes(&bytes, algo)?
    };
    Ok(HashResult {
        path: path.to_path_buf(),
        algorithm: algo.as_str().to_string(),
        digest: data.0,
        bytes: data.1,
    })
}

fn hash_bytes(data: &[u8], algo: HashAlgo) -> Result<(String, u64)> {
    let digest = match algo {
        HashAlgo::Sha256 => {
            let mut h = Sha256::new();
            h.update(data);
            hex::encode(h.finalize())
        }
        HashAlgo::Default | HashAlgo::Blake3 => {
            if data.len() > 128 * 1024 {
                let mut hasher = Blake3Hasher::new();
                hasher.update_rayon(data);
                hasher.finalize().to_hex().to_string()
            } else {
                blake3::hash(data).to_hex().to_string()
            }
        }
        HashAlgo::Xxh3 => {
            let h = xxhash_rust::xxh3::xxh3_128(data);
            format!("{h:032x}")
        }
    };
    Ok((digest, data.len() as u64))
}
