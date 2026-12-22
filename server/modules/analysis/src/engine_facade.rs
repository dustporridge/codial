use anyhow::Result;
pub use codial_engine::model::{Analysis, CodeUnit, ProfileSelection, ProjectIndex};
pub use codial_engine::scan::{self, cache_current, signature, UnitCache};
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

/// Lightweight poll stamp for incremental file watching.
pub fn source_stamp(root: &Path) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    for entry in scan::source_files(root) {
        let entry = entry?;
        if !entry.file_type().is_file()
            || !matches!(
                entry.path().extension().and_then(|s| s.to_str()),
                Some("java" | "xml" | "ts" | "tsx" | "js" | "jsx" | "vue" | "py")
            )
        {
            continue;
        }
        let meta = entry.metadata()?;
        hash.update(entry.path().as_os_str().as_encoded_bytes());
        hash.update(&meta.len().to_le_bytes());
        hash.update(
            &meta
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
    }
    Ok(hash.finalize().to_hex().to_string())
}
