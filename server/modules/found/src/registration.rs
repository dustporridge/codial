//! Workspace configuration and compare-and-swap updates for the desktop, CLI and MCP.
use crate::config::WorkspaceConfig;
use anyhow::{ensure, Context, Result};
use codial_shared::sqlite::{
    open_ro, open_rw,
    rusqlite::{Connection, Transaction, TransactionBehavior},
};
use std::path::Path;

pub fn create(root: &Path, config: &WorkspaceConfig) -> Result<()> {
    config.validate()?;
    std::fs::create_dir_all(root)?;
    ensure!(
        !root.join("codial/workspace.json").try_exists()?,
        "检测到旧版工作区，请选择新的目录"
    );
    check_management_dirs(root)?;
    insert_config(root, config)
}

fn check_management_dirs(root: &Path) -> Result<()> {
    for name in [".codial", "codial"] {
        let path = root.join(name);
        if path.is_symlink() || path.try_exists()? {
            ensure!(plain_metadata(&path)?.is_dir(), "工作区管理路径必须为目录");
        }
    }
    let dir = root.join(".codial");
    if dir.try_exists()? {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            ensure!(
                entry.file_name() == ".spec.lock" && {
                    let meta = plain_metadata(&entry.path())?;
                    meta.is_file() && meta.len() == 0
                },
                "工作区管理目录包含未识别的数据，请检查 .codial 目录"
            );
        }
    }
    Ok(())
}

fn plain_metadata(path: &Path) -> Result<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    ensure!(!linked, "工作区管理路径不能使用链接");
    Ok(meta)
}

/// Only explicit desktop initialization may adopt a v1 registration.
/// The old stores remain untouched and subsequent opens use SQLite exclusively.
pub fn initialize(root: &Path, defaults: &WorkspaceConfig) -> Result<()> {
    let legacy = root.join("codial/workspace.json");
    if !legacy.try_exists()? {
        return create(root, defaults);
    }
    check_management_dirs(root)?;
    ensure!(
        plain_metadata(&legacy)?.is_file(),
        "旧版工作区配置必须为普通文件"
    );
    let raw = std::fs::read_to_string(legacy)?;
    let cfg: WorkspaceConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .context("旧版 codial/workspace.json 格式无效")?;
    ensure!(
        cfg.extra.get("version").and_then(serde_json::Value::as_u64) == Some(1),
        "不支持的工作区配置版本"
    );
    ensure!(!cfg.name.trim().is_empty(), "旧版工作区名称为空");
    cfg.validate()?;
    insert_config(root, &cfg)
}

fn insert_config(root: &Path, config: &WorkspaceConfig) -> Result<()> {
    std::fs::create_dir_all(root.join("codial"))?;
    let mut db = open_rw(&codial_shared::sqlite::state_path(root))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workspace_config(id INTEGER PRIMARY KEY CHECK(id=1),body TEXT NOT NULL)")?;
    ensure!(
        tx.execute(
            "INSERT OR IGNORE INTO workspace_config VALUES (1,?)",
            [serde_json::to_string(config)?]
        )? == 1,
        "工作区已经存在"
    );
    tx.commit()?;
    Ok(())
}
fn load(db: &Connection) -> Result<WorkspaceConfig> {
    let raw: String = db.query_row("SELECT body FROM workspace_config WHERE id=1", [], |row| {
        row.get(0)
    })?;
    Ok(serde_json::from_str(&raw)?)
}
pub fn read(root: &Path) -> Result<WorkspaceConfig> {
    load(&open_ro(&codial_shared::sqlite::state_path(root))?)
}
pub fn save_tx(
    tx: &Transaction<'_>,
    previous: &WorkspaceConfig,
    next: &WorkspaceConfig,
) -> Result<()> {
    ensure!(
        load(tx)? == *previous,
        "工作区配置已由其他进程更新，请重新加载"
    );
    if previous != next {
        next.validate()?;
        tx.execute(
            "UPDATE workspace_config SET body=? WHERE id=1",
            [serde_json::to_string(next)?],
        )?;
    }
    Ok(())
}
pub fn save(root: &Path, previous: &WorkspaceConfig, next: &WorkspaceConfig) -> Result<()> {
    let mut db = open_rw(&codial_shared::sqlite::state_path(root))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    save_tx(&tx, previous, next)?;
    tx.commit()?;
    Ok(())
}
