pub mod digest;
pub mod facts;
pub mod query;
pub mod scans;

use crate::{model::ProfileSelection, scan};
use anyhow::Result;
use serde::Deserialize;
use std::path::Path;

#[derive(Default, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScanOptions {
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<String>,
    pub profiles: Option<ProfileSelection>,
}

/// A content manifest is durable across restarts and insensitive to file times.
pub fn source_stamp(root: &Path) -> Result<String> {
    stamp(root, true)
}

/// Cheap trigger between periodic content checks.
pub fn metadata_stamp(root: &Path) -> Result<String> {
    stamp(root, false)
}

fn stamp(root: &Path, content: bool) -> Result<String> {
    let mut paths = Vec::new();
    for entry in scan::source_files(root) {
        let entry = entry?;
        if entry.file_type().is_file() && crate::analysis::registry::watches(root, entry.path()) {
            paths.push(entry.into_path());
        }
    }
    paths.sort_unstable();
    let mut hash = blake3::Hasher::new();
    for path in paths {
        let name = path.strip_prefix(root)?.as_os_str().as_encoded_bytes();
        hash.update(&(name.len() as u64).to_le_bytes());
        hash.update(name);
        if content {
            let mut file = std::fs::File::open(path)?;
            let mut bytes = blake3::Hasher::new();
            std::io::copy(&mut file, &mut bytes)?;
            hash.update(bytes.finalize().as_bytes());
        } else {
            let meta = path.metadata()?;
            hash.update(&meta.len().to_le_bytes());
            hash.update(&meta.modified()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos().to_le_bytes());
        }
    }
    Ok(hash.finalize().to_hex().to_string())
}
