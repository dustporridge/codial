pub mod agent;
pub mod collaboration;
pub mod commands;
pub mod model;
pub mod store;

use anyhow::{ensure, Result};
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

const LIMIT: u64 = 512 * 1024;

pub fn digest(s: &str) -> String {
    blake3::hash(s.as_bytes()).to_hex()[..32].to_owned()
}

pub fn safe(p: &Path) -> Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            ensure!(!m.is_symlink(), "文档路径不能使用链接");
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(m.file_attributes() & 0x400 == 0, "不支持重解析点");
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub fn read(p: &Path) -> Result<Option<String>> {
    safe(p)?;
    if !p.try_exists()? {
        return Ok(None);
    }
    ensure!(fs::metadata(p)?.len() <= LIMIT, "文档超过 512 KiB");
    Ok(Some(fs::read_to_string(p)?))
}

pub fn store_checked(p: &Path, body: &str, expected: &str) -> Result<()> {
    ensure!(body.len() <= LIMIT as usize, "文档过大");
    let dir = p.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut f = NamedTempFile::new_in(dir)?;
    f.write_all(body.as_bytes())?;
    f.as_file().sync_all()?;
    let prev = read(p)?;
    ensure!(
        prev.as_deref().map(digest).unwrap_or_default() == expected,
        "文档已变化，请保留草稿并重新加载"
    );
    f.persist(p)?;
    Ok(())
}
