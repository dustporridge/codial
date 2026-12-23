use crate::{CodialError, Result, Revision};
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};
use std::{path::Path, time::Duration};

pub use rusqlite;

/// Single location used by all workspace stores. Global settings stay outside it.
pub const STATE_FILE: &str = "state.sqlite3";
pub fn state_path(root: &Path) -> std::path::PathBuf {
    root.join(".codial").join(STATE_FILE)
}

fn check_location(path: &Path) -> Result<()> {
    if path.file_name() != Some(std::ffi::OsStr::new(STATE_FILE)) {
        return Ok(());
    }
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    for entry in [
        dir.to_path_buf(),
        path.to_path_buf(),
        dir.join("state.sqlite3-wal"),
        dir.join("state.sqlite3-shm"),
        dir.join("state.sqlite3-journal"),
    ] {
        match std::fs::symlink_metadata(&entry) {
            Ok(meta) => {
                #[cfg(windows)]
                let redirected =
                    std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
                #[cfg(not(windows))]
                let redirected = meta.is_symlink();
                if redirected {
                    return Err(CodialError::invalid_input("工作区数据库路径不能使用链接"));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(CodialError::internal(e.to_string())),
        }
    }
    Ok(())
}

/// Opens a writable SQLite database with WAL journal mode, foreign keys, and busy timeout.
pub fn open_rw(path: &Path) -> Result<Connection> {
    check_location(path)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            CodialError::internal(format!("failed to create db dir {}: {e}", parent.display()))
        })?;
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )
    .map_err(|e| CodialError::internal(format!("failed to open sqlite {}: {e}", path.display())))?;
    configure_connection(&conn, false)?;
    Ok(conn)
}

/// Opens an existing SQLite database in read-only mode. Fails if the file does not exist.
pub fn open_ro(path: &Path) -> Result<Connection> {
    check_location(path)?;
    if !path.exists() {
        return Err(CodialError::not_found(format!(
            "workspace database does not exist: {}",
            path.display()
        )));
    }
    let conn =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| {
            CodialError::internal(format!(
                "failed to open readonly sqlite {}: {e}",
                path.display()
            ))
        })?;
    configure_connection(&conn, true)?;
    Ok(conn)
}

/// Opens an in-memory SQLite database for tests.
pub fn open_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()
        .map_err(|e| CodialError::internal(format!("failed to open in-memory sqlite: {e}")))?;
    configure_connection(&conn, false)?;
    Ok(conn)
}

fn configure_connection(conn: &Connection, readonly: bool) -> Result<()> {
    conn.busy_timeout(Duration::from_millis(5_000))
        .map_err(|e| CodialError::internal(format!("sqlite busy_timeout failed: {e}")))?;
    if !readonly {
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| CodialError::internal(format!("sqlite WAL failed: {e}")))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|e| CodialError::internal(format!("sqlite synchronous failed: {e}")))?;
    }
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| CodialError::internal(format!("sqlite foreign_keys failed: {e}")))?;
    Ok(())
}

/// Runs a short IMMEDIATE transaction (prevents writer starvation across HTTP/MCP processes).
pub fn in_tx<T, F>(conn: &mut Connection, f: F) -> Result<T>
where
    F: FnOnce(&Transaction<'_>) -> Result<T>,
{
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| CodialError::internal(format!("failed to begin transaction: {e}")))?;
    let val = f(&tx)?;
    tx.commit()
        .map_err(|e| CodialError::internal(format!("failed to commit transaction: {e}")))?;
    Ok(val)
}

/// Initializes the shared workspace metadata table holding monotonic workspace revision.
pub fn init_meta_table(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workspace_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        INSERT OR IGNORE INTO workspace_meta (key, value) VALUES ('workspace_revision', '0');",
    )
    .map_err(|e| CodialError::internal(format!("failed to init workspace_meta: {e}")))
}

/// Reads the current workspace-level change sequence number.
pub fn current_workspace_revision(conn: &Connection) -> Result<Revision> {
    let raw: String = conn
        .query_row(
            "SELECT value FROM workspace_meta WHERE key = 'workspace_revision'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| CodialError::internal(format!("failed to read workspace_revision: {e}")))?;
    let n = raw.parse::<u64>().unwrap_or(0);
    Ok(Revision(n))
}

/// Increments the workspace-level change sequence number inside an active transaction.
pub fn bump_workspace_revision(tx: &Transaction<'_>) -> Result<Revision> {
    let cur = current_workspace_revision(tx)?;
    let next = cur.next();
    tx.execute(
        "UPDATE workspace_meta SET value = ?1 WHERE key = 'workspace_revision'",
        [next.value().to_string()],
    )
    .map_err(|e| CodialError::internal(format!("failed to bump workspace_revision: {e}")))?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_meta_revision_and_ro_check() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("state.sqlite3");
        assert!(matches!(open_ro(&db), Err(CodialError::NotFound(_))));

        let mut conn = open_rw(&db).unwrap();
        init_meta_table(&conn).unwrap();
        assert_eq!(current_workspace_revision(&conn).unwrap(), Revision(0));

        let rev = in_tx(&mut conn, bump_workspace_revision).unwrap();
        assert_eq!(rev, Revision(1));

        let ro = open_ro(&db).unwrap();
        assert_eq!(current_workspace_revision(&ro).unwrap(), Revision(1));
    }
}
