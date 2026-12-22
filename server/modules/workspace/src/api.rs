use crate::{
    domain::{
        validate_empty_project_name, CreateEmptyProjectInput, ProjectRecord, RegisterProjectInput,
        WorkspaceContext, WorkspaceInfo, WorkspaceSettings,
    },
    storage::{
        check_init_boundary, init_tables, init_workspace_in_tx, list_projects, load_info,
        load_settings, register_project_in_tx, remove_project_in_tx, rename_in_tx, state_db_path,
        update_settings_in_tx,
    },
};
use codial_foundation::{
    normalize_path,
    sqlite::{in_tx, open_ro, open_rw, rusqlite::Transaction},
    CodialError, ProjectId, Result, Revision,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Public service for workspace lifecycle, project identity registration, and settings.
#[derive(Debug, Clone)]
pub struct WorkspaceService {
    ctx: WorkspaceContext,
}

impl WorkspaceService {
    /// Explicitly initializes a brand-new workspace at `root/.codial/state.sqlite3`.
    pub fn init(root: impl AsRef<Path>, name: Option<&str>) -> Result<(Self, WorkspaceInfo)> {
        let root_path = root.as_ref();
        check_init_boundary(root_path)?;
        let canon_root = fs::canonicalize(root_path).unwrap_or_else(|_| normalize_path(root_path));
        let fallback = canon_root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_owned());
        let label = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&fallback);

        let db_path = state_db_path(&canon_root);
        let mut conn = open_rw(&db_path)?;
        init_tables(&conn)?;
        let now = now_rfc3339();
        let info = in_tx(&mut conn, |tx| {
            init_workspace_in_tx(tx, &canon_root, label, &now)
        })?;
        let ctx = WorkspaceContext {
            workspace_id: info.workspace_id.clone(),
            root: canon_root,
            db_path,
            readonly: false,
        };
        Ok((Self { ctx }, info))
    }

    /// Opens an existing workspace in read-write or read-only mode.
    /// Read-only open fails if `.codial/state.sqlite3` does not exist and never creates files.
    pub fn open(root: impl AsRef<Path>, readonly: bool) -> Result<(Self, WorkspaceInfo)> {
        let root_path = root.as_ref();
        if !root_path.is_dir() {
            return Err(CodialError::not_found(format!(
                "工作区目录不存在：{}",
                root_path.display()
            )));
        }
        let canon_root = fs::canonicalize(root_path).unwrap_or_else(|_| normalize_path(root_path));
        let db_path = state_db_path(&canon_root);
        if !db_path.exists() {
            if canon_root.join("codial").join("workspace.json").exists() {
                return Err(CodialError::conflict(
                    "检测到旧版工作区格式，请在干净目录新建工作区并重新导入工程",
                ));
            }
            return Err(CodialError::not_found(format!(
                "未找到工作区数据库：{}",
                db_path.display()
            )));
        }
        let conn = if readonly {
            open_ro(&db_path)?
        } else {
            open_rw(&db_path)?
        };
        let info = load_info(&conn, &canon_root)?;
        let ctx = WorkspaceContext {
            workspace_id: info.workspace_id.clone(),
            root: canon_root,
            db_path,
            readonly,
        };
        Ok((Self { ctx }, info))
    }

    pub fn context(&self) -> &WorkspaceContext {
        &self.ctx
    }

    fn require_writable(&self) -> Result<()> {
        if self.ctx.readonly {
            return Err(CodialError::read_only("当前工作区为只读模式"));
        }
        Ok(())
    }

    pub fn info(&self) -> Result<WorkspaceInfo> {
        let conn = open_ro(&self.ctx.db_path)?;
        load_info(&conn, &self.ctx.root)
    }

    pub fn settings(&self) -> Result<WorkspaceSettings> {
        let conn = open_ro(&self.ctx.db_path)?;
        load_settings(&conn)
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>> {
        let conn = open_ro(&self.ctx.db_path)?;
        list_projects(&conn, &self.ctx.root)
    }

    pub fn register_project(
        &self,
        input: RegisterProjectInput,
    ) -> Result<(ProjectRecord, Revision)> {
        self.require_writable()?;
        let mut conn = open_rw(&self.ctx.db_path)?;
        let now = now_rfc3339();
        in_tx(&mut conn, |tx| {
            register_project_in_tx(
                tx,
                &self.ctx.root,
                &input.path,
                input.name.as_deref(),
                input.stacks,
                input.expected_revision,
                &now,
            )
        })
    }

    /// Transaction-scoped project registration for cross-module workflows.
    pub fn register_project_tx(
        &self,
        tx: &Transaction<'_>,
        input: RegisterProjectInput,
    ) -> Result<(ProjectRecord, Revision)> {
        self.require_writable()?;
        let now = now_rfc3339();
        register_project_in_tx(
            tx,
            &self.ctx.root,
            &input.path,
            input.name.as_deref(),
            input.stacks,
            input.expected_revision,
            &now,
        )
    }

    /// Creates a new empty subdirectory under workspace root and registers it atomically.
    pub fn create_empty_project(
        &self,
        input: CreateEmptyProjectInput,
    ) -> Result<(ProjectRecord, Revision)> {
        self.require_writable()?;
        let dir_name = validate_empty_project_name(&input.name)?;
        let target: PathBuf = self.ctx.root.join(dir_name);
        fs::create_dir(&target).map_err(|e| {
            CodialError::conflict(format!(
                "无法新建目录 {}，已有目录请使用「导入工程」: {e}",
                target.display()
            ))
        })?;
        let res = self.register_project(RegisterProjectInput {
            path: target.clone(),
            name: Some(dir_name.to_owned()),
            stacks: Vec::new(),
            expected_revision: input.expected_revision,
        });
        if res.is_err() {
            // Only remove the empty directory we just created; never touch non-empty user data.
            let _ = fs::remove_dir(&target);
        }
        res
    }

    /// Removes a project registration from SQLite without deleting any source files on disk.
    pub fn remove_project(
        &self,
        project_id: &ProjectId,
        expected_revision: Revision,
    ) -> Result<Revision> {
        self.require_writable()?;
        let mut conn = open_rw(&self.ctx.db_path)?;
        let now = now_rfc3339();
        in_tx(&mut conn, |tx| {
            remove_project_in_tx(tx, project_id, expected_revision, &now)
        })
    }

    /// Transaction-scoped project removal for cross-module workflows.
    pub fn remove_project_tx(
        &self,
        tx: &Transaction<'_>,
        project_id: &ProjectId,
        expected_revision: Revision,
    ) -> Result<Revision> {
        self.require_writable()?;
        let now = now_rfc3339();
        remove_project_in_tx(tx, project_id, expected_revision, &now)
    }

    pub fn rename(&self, new_name: &str, expected_revision: Revision) -> Result<Revision> {
        self.require_writable()?;
        let mut conn = open_rw(&self.ctx.db_path)?;
        let now = now_rfc3339();
        in_tx(&mut conn, |tx| {
            rename_in_tx(tx, new_name, expected_revision, &now)
        })
    }

    pub fn update_settings(
        &self,
        settings: &WorkspaceSettings,
        expected_revision: Revision,
    ) -> Result<Revision> {
        self.require_writable()?;
        let mut conn = open_rw(&self.ctx.db_path)?;
        let now = now_rfc3339();
        in_tx(&mut conn, |tx| {
            update_settings_in_tx(tx, settings, expected_revision, &now)
        })
    }
}
