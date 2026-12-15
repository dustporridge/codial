use anyhow::{ensure, Context, Result};
use codial_domain::registry::Index;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub(super) fn home() -> Result<PathBuf> {
    match std::env::var_os("CODIAL_HOME").filter(|s| !s.is_empty()) {
        Some(p) => Ok(std::path::absolute(p)?),
        None => Ok(std::env::home_dir()
            .context("未找到用户主目录")?
            .join(".codial")),
    }
}
pub fn base() -> Result<PathBuf> {
    if std::env::var_os("CODIAL_HOME").is_some() {
        Ok(home()?.join("workspaces"))
    } else {
        Ok(std::env::home_dir()
            .context("未找到用户主目录")?
            .join("Codial-Workspaces"))
    }
}
fn read(path: &Path) -> Result<Index> {
    if !path.try_exists()? {
        return Ok(Index::default());
    }
    let index: Index = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(index.version == 1, "工作区注册表版本不兼容");
    Ok(index)
}
pub fn load() -> Result<Index> {
    read(&home()?.join("workspaces.json"))
}
pub fn save(previous: &Index, next: &Index) -> Result<()> {
    let folder = home()?;
    fs::create_dir_all(&folder)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join("workspaces.lock"))?;
    lock.try_lock().context("注册表正在更新")?;
    let file = folder.join("workspaces.json");
    ensure!(read(&file)? == *previous, "注册表已变化，请刷新后重试");
    let mut tmp = NamedTempFile::new_in(folder)?;
    serde_json::to_writer_pretty(&mut tmp, next)?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}
