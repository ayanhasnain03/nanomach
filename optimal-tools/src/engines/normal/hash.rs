use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

use crate::engines::traits::HashAlgo;
use crate::types::HashResult;

pub fn hash_sequential(files: &[PathBuf], algo: HashAlgo) -> Result<Vec<HashResult>> {
    let mut out = Vec::with_capacity(files.len());
    for path in files {
        let data = match fs::read(path) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let digest = match algo {
            HashAlgo::Default | HashAlgo::Sha256 => {
                let mut h = Sha256::new();
                h.update(&data);
                hex::encode(h.finalize())
            }
            HashAlgo::Blake3 => blake3::hash(&data).to_hex().to_string(),
            HashAlgo::Xxh3 => {
                let h = xxhash_rust::xxh3::xxh3_128(&data);
                format!("{h:032x}")
            }
        };
        out.push(HashResult {
            path: path.clone(),
            algorithm: algo.as_str().to_string(),
            digest,
            bytes: data.len() as u64,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}
