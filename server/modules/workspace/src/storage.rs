use crate::domain::{
    generate_workspace_id, next_project_id, ProjectRecord, ProjectScanConfig, WorkspaceInfo,
    WorkspaceSettings,
};
use codial_foundation::{
    is_within_root, normalize_path,
    sqlite::{
        bump_workspace_revision, init_meta_table,
        rusqlite::{params, Connection, OptionalExtension, Transaction},
    },
    CodialError, ProjectId, Result, Revision, WorkspaceId,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const CODIAL_DIR: &str = ".codial";
pub const STATE_DB_FILE: &str = "state.sqlite3";

pub fn state_db_path(root: &Path) -> PathBuf {
    root.join(CODIAL_DIR).join(STATE_DB_FILE)
}

/// Ensures we never overwrite a legacy `codial/workspace.json` or an unknown non-empty `.codial/`.
pub fn check_init_boundary(root: &Path) -> Result<()> {
    if !root.is_dir() {
        return Err(CodialError::invalid_input(format!(
            "工作区根目录不存在：{}",
            root.display()
        )));
    }
    if root.join("codial").join("workspace.json").exists() {
        return Err(CodialError::conflict(
            "检测到旧版 codial/workspace.json，请选择干净目录或先自行移走旧管理文件",
        ));
    }
    let dot_codial = root.join(CODIAL_DIR);
    if dot_codial.exists() {
        if !dot_codial.is_dir() {
            return Err(CodialError::conflict(
                "检测到同名 .codial 文件，请选择干净目录",
            ));
        }
        let db = state_db_path(root);
        if db.exists() {
            return Err(CodialError::conflict("该目录已是 Codial 工作区"));
        }
        let mut entries = fs::read_dir(&dot_codial)
            .map_err(|e| CodialError::internal(format!("无法读取 .codial 目录: {e}")))?;
        if entries.next().is_some() {
            return Err(CodialError::conflict(
                "检测到非空的未知 .codial/ 目录，请选择干净目录或先自行清理",
            ));
        }
    }
    Ok(())
}

pub fn init_tables(conn: &Connection) -> Result<()> {
    init_meta_table(conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workspace_info (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            workspace_id TEXT NOT NULL,
            name TEXT NOT NULL,
            revision INTEGER NOT NULL DEFAULT 1,
            project_seq INTEGER NOT NULL DEFAULT 0,
            settings_json TEXT NOT NULL DEFAULT '{}',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS workspace_projects (
            project_id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            rel_path TEXT NOT NULL,
            canonical_path TEXT NOT NULL UNIQUE,
            scan_json TEXT NOT NULL DEFAULT '{}',
            created_at TEXT NOT NULL
        );",
    )
    .map_err(|e| CodialError::internal(format!("failed to init workspace tables: {e}")))
}

pub fn init_workspace_in_tx(
    tx: &Transaction<'_>,
    root: &Path,
    name: &str,
    now: &str,
) -> Result<WorkspaceInfo> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CodialError::invalid_input("工作区名称不能为空"));
    }
    let workspace_id = generate_workspace_id(root, now);
    tx.execute(
        "INSERT INTO workspace_info (id, workspace_id, name, revision, project_seq, settings_json, created_at, updated_at)
         VALUES (1, ?1, ?2, 1, 0, '{}', ?3, ?3)",
        params![workspace_id.as_str(), trimmed, now],
    )
    .map_err(|e| CodialError::internal(format!("failed to insert workspace_info: {e}")))?;
    bump_workspace_revision(tx)?;
    Ok(WorkspaceInfo {
        workspace_id,
        name: trimmed.to_owned(),
        root: root.to_path_buf(),
        revision: Revision(1),
        created_at: now.to_owned(),
        updated_at: now.to_owned(),
    })
}

pub fn load_info(conn: &Connection, root: &Path) -> Result<WorkspaceInfo> {
    conn.query_row(
        "SELECT workspace_id, name, revision, created_at, updated_at FROM workspace_info WHERE id = 1",
        [],
        |r| {
            let ws_id: String = r.get(0)?;
            let name: String = r.get(1)?;
            let rev: i64 = r.get(2)?;
            let created_at: String = r.get(3)?;
            let updated_at: String = r.get(4)?;
            Ok(WorkspaceInfo {
                workspace_id: WorkspaceId::new(ws_id),
                name,
                root: root.to_path_buf(),
                revision: Revision(rev.max(0) as u64),
                created_at,
                updated_at,
            })
        },
    )
    .optional()
    .map_err(|e| CodialError::internal(format!("failed to read workspace_info: {e}")))?
    .ok_or_else(|| CodialError::not_found("工作区尚未初始化"))
}

pub fn load_settings(conn: &Connection) -> Result<WorkspaceSettings> {
    let raw: String = conn
        .query_row(
            "SELECT settings_json FROM workspace_info WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| CodialError::internal(format!("failed to read workspace settings: {e}")))?;
    serde_json::from_str(&raw)
        .map_err(|e| CodialError::internal(format!("invalid workspace settings json: {e}")))
}

pub fn list_projects(conn: &Connection, root: &Path) -> Result<Vec<ProjectRecord>> {
    let mut stmt = conn
        .prepare(
            "SELECT project_id, name, rel_path, scan_json, created_at
             FROM workspace_projects
             ORDER BY created_at ASC, project_id ASC",
        )
        .map_err(|e| CodialError::internal(format!("failed to query projects: {e}")))?;
    let rows = stmt
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let name: String = r.get(1)?;
            let rel_path: String = r.get(2)?;
            let scan_json: String = r.get(3)?;
            let created_at: String = r.get(4)?;
            Ok((id, name, rel_path, scan_json, created_at))
        })
        .map_err(|e| CodialError::internal(format!("failed to iterate projects: {e}")))?;

    let mut out = Vec::new();
    for row in rows {
        let (id, name, rel_path, scan_json, created_at) =
            row.map_err(|e| CodialError::internal(format!("failed to decode project row: {e}")))?;
        let path = PathBuf::from(&rel_path);
        let absolute_path = if path.is_absolute() {
            path.clone()
        } else {
            root.join(&path)
        };
        let scan: ProjectScanConfig = serde_json::from_str(&scan_json).unwrap_or_default();
        out.push(ProjectRecord {
            id: ProjectId::new(id),
            name,
            path,
            exists: absolute_path.is_dir(),
            absolute_path,
            scan,
            created_at,
        });
    }
    Ok(out)
}

fn check_and_bump_revision(
    tx: &Transaction<'_>,
    expected: Revision,
    now: &str,
) -> Result<Revision> {
    let cur: i64 = tx
        .query_row(
            "SELECT revision FROM workspace_info WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| CodialError::internal(format!("failed to read revision: {e}")))?;
    let current = Revision(cur.max(0) as u64);
    if current != expected {
        return Err(CodialError::conflict(format!(
            "工作区配置版本冲突：期望 {}，当前 {}",
            expected.value(),
            current.value()
        )));
    }
    let next = current.next();
    let updated = tx
        .execute(
            "UPDATE workspace_info SET revision = ?1, updated_at = ?2 WHERE id = 1 AND revision = ?3",
            params![next.value() as i64, now, expected.value() as i64],
        )
        .map_err(|e| CodialError::internal(format!("failed to bump revision: {e}")))?;
    if updated != 1 {
        return Err(CodialError::conflict("工作区配置已被其他进程修改，请重试"));
    }
    bump_workspace_revision(tx)?;
    Ok(next)
}

pub fn register_project_in_tx(
    tx: &Transaction<'_>,
    root: &Path,
    project_path: &Path,
    name: Option<&str>,
    stacks: Vec<String>,
    expected_revision: Revision,
    now: &str,
) -> Result<(ProjectRecord, Revision)> {
    if project_path.as_os_str().is_empty() {
        return Err(CodialError::invalid_input("工程目录路径不能为空"));
    }
    if !project_path.is_dir() {
        return Err(CodialError::invalid_input(format!(
            "工程目录不存在：{}",
            project_path.display()
        )));
    }
    let canonical = fs::canonicalize(project_path)
        .map_err(|e| CodialError::invalid_input(format!("无法规范化工程路径: {e}")))?;
    let canonical_str = canonical.to_string_lossy().to_string();

    // Reject registering `.codial` or `.git` itself
    let dot_codial = root.join(CODIAL_DIR);
    if is_within_root(&dot_codial, &canonical) {
        return Err(CodialError::invalid_input("不能将 .codial 目录登记为工程"));
    }

    let dup: Option<String> = tx
        .query_row(
            "SELECT project_id FROM workspace_projects WHERE canonical_path = ?1",
            [&canonical_str],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to check duplicate path: {e}")))?;
    if dup.is_some() {
        return Err(CodialError::conflict("该工程目录已登记"));
    }

    let next_rev = check_and_bump_revision(tx, expected_revision, now)?;

    let seq: i64 = tx
        .query_row(
            "SELECT project_seq FROM workspace_info WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| CodialError::internal(format!("failed to read project_seq: {e}")))?;
    let next_seq = (seq.max(0) as u64) + 1;
    tx.execute(
        "UPDATE workspace_info SET project_seq = ?1 WHERE id = 1",
        [next_seq as i64],
    )
    .map_err(|e| CodialError::internal(format!("failed to update project_seq: {e}")))?;

    let base_name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "project".to_owned());
    let display_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&base_name)
        .to_owned();
    let project_id = next_project_id(&display_name, next_seq);

    let norm_root = fs::canonicalize(root).unwrap_or_else(|_| normalize_path(root));
    let mut stored_path = canonical
        .strip_prefix(&norm_root)
        .unwrap_or(&canonical)
        .to_path_buf();
    if stored_path.as_os_str().is_empty() {
        stored_path.push(".");
    }

    let scan = ProjectScanConfig { stacks };
    let scan_json = serde_json::to_string(&scan)
        .map_err(|e| CodialError::internal(format!("failed to serialize scan config: {e}")))?;

    tx.execute(
        "INSERT INTO workspace_projects (project_id, name, rel_path, canonical_path, scan_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            project_id.as_str(),
            display_name,
            stored_path.to_string_lossy().as_ref(),
            canonical_str,
            scan_json,
            now
        ],
    )
    .map_err(|e| CodialError::internal(format!("failed to insert project: {e}")))?;

    Ok((
        ProjectRecord {
            id: project_id,
            name: display_name,
            path: stored_path,
            absolute_path: canonical,
            exists: true,
            scan,
            created_at: now.to_owned(),
        },
        next_rev,
    ))
}

pub fn remove_project_in_tx(
    tx: &Transaction<'_>,
    project_id: &ProjectId,
    expected_revision: Revision,
    now: &str,
) -> Result<Revision> {
    let exists: Option<String> = tx
        .query_row(
            "SELECT project_id FROM workspace_projects WHERE project_id = ?1",
            [project_id.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CodialError::internal(format!("failed to lookup project: {e}")))?;
    if exists.is_none() {
        return Err(CodialError::not_found(format!("工程不存在：{project_id}")));
    }
    let next_rev = check_and_bump_revision(tx, expected_revision, now)?;
    tx.execute(
        "DELETE FROM workspace_projects WHERE project_id = ?1",
        [project_id.as_str()],
    )
    .map_err(|e| CodialError::internal(format!("failed to delete project: {e}")))?;
    Ok(next_rev)
}

pub fn rename_in_tx(
    tx: &Transaction<'_>,
    new_name: &str,
    expected_revision: Revision,
    now: &str,
) -> Result<Revision> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(CodialError::invalid_input("工作区名称不能为空"));
    }
    let next_rev = check_and_bump_revision(tx, expected_revision, now)?;
    tx.execute(
        "UPDATE workspace_info SET name = ?1 WHERE id = 1",
        [trimmed],
    )
    .map_err(|e| CodialError::internal(format!("failed to rename workspace: {e}")))?;
    Ok(next_rev)
}

pub fn update_settings_in_tx(
    tx: &Transaction<'_>,
    settings: &WorkspaceSettings,
    expected_revision: Revision,
    now: &str,
) -> Result<Revision> {
    let next_rev = check_and_bump_revision(tx, expected_revision, now)?;
    let raw = serde_json::to_string(settings)
        .map_err(|e| CodialError::internal(format!("failed to serialize settings: {e}")))?;
    tx.execute(
        "UPDATE workspace_info SET settings_json = ?1 WHERE id = 1",
        [raw],
    )
    .map_err(|e| CodialError::internal(format!("failed to save settings: {e}")))?;
    Ok(next_rev)
}
