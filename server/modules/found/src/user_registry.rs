use crate::index::Index;
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub fn home() -> Result<PathBuf> {
    match std::env::var_os("CODIAL_HOME").filter(|s| !s.is_empty()) {
        Some(p) => Ok(std::path::absolute(p)?),
        None => Ok(std::env::home_dir()
            .context("未找到用户主目录")?
            .join(".codial")),
    }
}

pub fn workspaces_dir() -> Result<PathBuf> {
    Ok(home()?.join("workspaces"))
}

pub fn default_projects_dir() -> Result<PathBuf> {
    Ok(std::env::home_dir()
        .context("未找到用户主目录")?
        .join("CodialProjects"))
}

pub fn resolve_default_project_dir(index: &Index) -> Result<PathBuf> {
    if let Some(dir) = index
        .default_project_dir
        .as_ref()
        .filter(|p| !p.as_os_str().is_empty())
    {
        return Ok(dir.clone());
    }
    default_projects_dir()
}

pub fn current_default_project_dir() -> Result<PathBuf> {
    let index = load()?;
    resolve_default_project_dir(&index)
}

pub fn remember_default_project_dir(dir: &Path) -> Result<()> {
    let abs = std::path::absolute(dir)?;
    let previous = load()?;
    if previous.default_project_dir.as_deref() == Some(abs.as_path()) {
        return Ok(());
    }
    let mut next = previous.clone();
    next.default_project_dir = Some(abs);
    save(&previous, &next)
}

fn read(path: &Path) -> Result<Index> {
    if !path.try_exists()? {
        return Ok(Index::default());
    }
    let Ok(index) = serde_json::from_slice::<Index>(&fs::read(path)?) else {
        return Ok(Index::default());
    };
    if index.version != 2 {
        return Ok(Index::default());
    }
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
