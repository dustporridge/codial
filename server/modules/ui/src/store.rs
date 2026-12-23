use crate::model::*;
use chrono::Utc;
use codial_shared::{
    sqlite::{
        bump_workspace_revision, in_tx, init_meta_table, open_ro, open_rw, rusqlite::params,
        rusqlite::Connection, state_path,
    },
    CodialError, Result,
};
use std::path::{Path, PathBuf};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS ui_designs (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'page',
    source_type TEXT NOT NULL DEFAULT 'prototype',
    project_id TEXT,
    target_unit_id TEXT,
    target_unit_name TEXT,
    external_url TEXT,
    status TEXT NOT NULL DEFAULT 'draft',
    current_revision INTEGER NOT NULL DEFAULT 0,
    spec_id TEXT,
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS ui_design_revisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    design_id TEXT NOT NULL REFERENCES ui_designs(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    source_type TEXT NOT NULL DEFAULT 'prototype',
    html TEXT NOT NULL DEFAULT '',
    image_data_url TEXT NOT NULL DEFAULT '',
    external_url TEXT NOT NULL DEFAULT '',
    note TEXT NOT NULL DEFAULT '',
    created_by TEXT NOT NULL DEFAULT 'user',
    created_at TEXT NOT NULL,
    UNIQUE(design_id, version)
);

CREATE TABLE IF NOT EXISTS ui_design_pins (
    id TEXT PRIMARY KEY,
    design_id TEXT NOT NULL REFERENCES ui_designs(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    x REAL NOT NULL,
    y REAL NOT NULL,
    selector TEXT NOT NULL DEFAULT '',
    comment TEXT NOT NULL,
    resolved INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ui_designs_project ON ui_designs(project_id);
CREATE INDEX IF NOT EXISTS idx_ui_pins_design ON ui_design_pins(design_id);

CREATE TABLE IF NOT EXISTS ui_component_props (
    project_id TEXT NOT NULL,
    file TEXT NOT NULL,
    props_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project_id, file)
);
";

#[derive(Debug, Clone)]
pub struct UiDesignStore {
    db_path: PathBuf,
}

impl UiDesignStore {
    pub fn for_workspace(root: &Path) -> Self {
        Self {
            db_path: state_path(root),
        }
    }

    pub fn from_db_path(db_path: PathBuf) -> Self {
        Self { db_path }
    }

    fn open_rw_ready(&self) -> Result<Connection> {
        let conn = open_rw(&self.db_path)?;
        init_meta_table(&conn)?;
        conn.execute_batch(SCHEMA)
            .map_err(|e| CodialError::internal(format!("failed to init ui_designs schema: {e}")))?;
        Ok(conn)
    }

    fn open_ro_optional(&self) -> Result<Option<Connection>> {
        if !self.db_path.exists() {
            return Ok(None);
        }
        let conn = open_ro(&self.db_path)?;
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ui_designs')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CodialError::internal(format!("failed to probe ui_designs table: {e}")))?;
        Ok(exists.then_some(conn))
    }

    pub fn list(&self, project_id: Option<&str>) -> Result<Vec<UiDesignSummary>> {
        let Some(conn) = self.open_ro_optional()? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        let sql = "
            SELECT
                d.id, d.title, d.kind, d.source_type, d.project_id,
                d.target_unit_id, d.target_unit_name, d.external_url,
                d.status, d.current_revision, d.spec_id, d.description,
                d.created_at, d.updated_at,
                (SELECT COUNT(*) FROM ui_design_pins p WHERE p.design_id = d.id AND p.resolved = 0) AS open_pins,
                (SELECT COUNT(*) FROM ui_design_pins p WHERE p.design_id = d.id) AS total_pins
            FROM ui_designs d
            WHERE (?1 IS NULL OR d.project_id = ?1)
            ORDER BY d.updated_at DESC, d.id ASC
        ";
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| CodialError::internal(format!("prepare list ui_designs: {e}")))?;
        let rows = stmt
            .query_map([project_id], map_summary_row)
            .map_err(|e| CodialError::internal(format!("query list ui_designs: {e}")))?;
        for row in rows {
            out.push(row.map_err(|e| CodialError::internal(format!("read ui_design row: {e}")))?);
        }
        Ok(out)
    }

    pub fn get(&self, id: &str, version: Option<i64>) -> Result<UiDesignDetail> {
        let Some(conn) = self.open_ro_optional()? else {
            return Err(CodialError::not_found(format!("UI 设计不存在：{id}")));
        };
        let design = load_summary(&conn, id)?;
        let revisions = load_revision_summaries(&conn, id)?;
        let target_ver = version.unwrap_or(design.current_revision);
        let current = if target_ver > 0 {
            load_revision(&conn, id, target_ver)?
        } else {
            None
        };
        let pins = load_pins(&conn, id)?;
        Ok(UiDesignDetail {
            design,
            current,
            revisions,
            pins,
        })
    }

    pub fn create(&self, input: CreateUiDesignInput) -> Result<UiDesignDetail> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(CodialError::invalid_input("UI 设计标题不能为空"));
        }
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        let id = in_tx(&mut conn, |tx| {
            let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => sanitize_id(raw)?,
                None => next_design_id(tx)?,
            };
            let exists: bool = tx
                .query_row("SELECT EXISTS(SELECT 1 FROM ui_designs WHERE id = ?1)", [&id], |r| r.get(0))
                .map_err(|e| CodialError::internal(format!("check ui_design id: {e}")))?;
            if exists {
                return Err(CodialError::conflict(format!("UI 设计 ID 已存在：{id}")));
            }
            let has_initial = input
                .initial_html
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || input
                    .initial_image_data_url
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                || input
                    .external_url
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            let initial_rev = if has_initial { 1 } else { 0 };
            tx.execute(
                "INSERT INTO ui_designs (
                    id, title, kind, source_type, project_id, target_unit_id, target_unit_name,
                    external_url, status, current_revision, spec_id, description, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    &id,
                    title,
                    input.kind.as_str(),
                    input.source_type.as_str(),
                    clean_opt(input.project_id),
                    clean_opt(input.target_unit_id),
                    clean_opt(input.target_unit_name),
                    clean_opt(input.external_url.clone()),
                    UiDesignStatus::Draft.as_str(),
                    initial_rev,
                    clean_opt(input.spec_id),
                    input.description.trim(),
                    &now,
                    &now,
                ],
            )
            .map_err(|e| CodialError::internal(format!("insert ui_design: {e}")))?;

            if has_initial {
                tx.execute(
                    "INSERT INTO ui_design_revisions (
                        design_id, version, source_type, html, image_data_url, external_url, note, created_by, created_at
                     ) VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        &id,
                        input.source_type.as_str(),
                        input.initial_html.unwrap_or_default(),
                        input.initial_image_data_url.unwrap_or_default(),
                        input.external_url.unwrap_or_default(),
                        input.initial_note.unwrap_or_else(|| "初始版本".to_string()),
                        input.created_by.unwrap_or_else(|| "user".to_string()),
                        &now,
                    ],
                )
                .map_err(|e| CodialError::internal(format!("insert initial ui revision: {e}")))?;
            }
            bump_workspace_revision(tx)?;
            Ok(id)
        })?;
        self.get(&id, None)
    }

    pub fn update(&self, id: &str, input: UpdateUiDesignInput) -> Result<UiDesignDetail> {
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        in_tx(&mut conn, |tx| {
            let mut cur = load_summary(tx, id)?;
            if let Some(title) = input.title {
                let t = title.trim();
                if t.is_empty() {
                    return Err(CodialError::invalid_input("UI 设计标题不能为空"));
                }
                cur.title = t.to_string();
            }
            if let Some(kind) = input.kind {
                cur.kind = kind;
            }
            if let Some(source_type) = input.source_type {
                cur.source_type = source_type;
            }
            if let Some(project_id) = input.project_id {
                cur.project_id = clean_opt(project_id);
            }
            if let Some(unit_id) = input.target_unit_id {
                cur.target_unit_id = clean_opt(unit_id);
            }
            if let Some(unit_name) = input.target_unit_name {
                cur.target_unit_name = clean_opt(unit_name);
            }
            if let Some(url) = input.external_url {
                cur.external_url = clean_opt(url);
            }
            if let Some(status) = input.status {
                cur.status = status;
            }
            if let Some(spec_id) = input.spec_id {
                cur.spec_id = clean_opt(spec_id);
            }
            if let Some(desc) = input.description {
                cur.description = desc.trim().to_string();
            }
            tx.execute(
                "UPDATE ui_designs SET
                    title = ?2, kind = ?3, source_type = ?4, project_id = ?5,
                    target_unit_id = ?6, target_unit_name = ?7, external_url = ?8,
                    status = ?9, spec_id = ?10, description = ?11, updated_at = ?12
                 WHERE id = ?1",
                params![
                    id,
                    &cur.title,
                    cur.kind.as_str(),
                    cur.source_type.as_str(),
                    &cur.project_id,
                    &cur.target_unit_id,
                    &cur.target_unit_name,
                    &cur.external_url,
                    cur.status.as_str(),
                    &cur.spec_id,
                    &cur.description,
                    &now,
                ],
            )
            .map_err(|e| CodialError::internal(format!("update ui_design: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(())
        })?;
        self.get(id, None)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let mut conn = self.open_rw_ready()?;
        in_tx(&mut conn, |tx| {
            let changed = tx
                .execute("DELETE FROM ui_designs WHERE id = ?1", [id])
                .map_err(|e| CodialError::internal(format!("delete ui_design: {e}")))?;
            if changed == 0 {
                return Err(CodialError::not_found(format!("UI 设计不存在：{id}")));
            }
            bump_workspace_revision(tx)?;
            Ok(())
        })
    }

    pub fn save_revision(&self, id: &str, input: SaveUiRevisionInput) -> Result<UiDesignDetail> {
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        in_tx(&mut conn, |tx| {
            let cur = load_summary(tx, id)?;
            let next_ver = cur.current_revision + 1;
            let source_type = input.source_type.unwrap_or(cur.source_type);
            let ext_url = if !input.external_url.trim().is_empty() {
                input.external_url.trim().to_string()
            } else {
                cur.external_url.clone().unwrap_or_default()
            };
            tx.execute(
                "INSERT INTO ui_design_revisions (
                    design_id, version, source_type, html, image_data_url, external_url, note, created_by, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    next_ver,
                    source_type.as_str(),
                    &input.html,
                    &input.image_data_url,
                    &ext_url,
                    input.note.trim(),
                    input.created_by.as_deref().unwrap_or("user"),
                    &now,
                ],
            )
            .map_err(|e| CodialError::internal(format!("insert ui revision: {e}")))?;
            let updated_ext = (!ext_url.is_empty()).then_some(ext_url);
            tx.execute(
                "UPDATE ui_designs SET
                    source_type = ?2, external_url = ?3, current_revision = ?4, updated_at = ?5
                 WHERE id = ?1",
                params![id, source_type.as_str(), updated_ext, next_ver, &now],
            )
            .map_err(|e| CodialError::internal(format!("bump ui design revision: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(())
        })?;
        self.get(id, None)
    }

    pub fn add_pin(&self, design_id: &str, input: CreateUiPinInput) -> Result<UiDesignPin> {
        let comment = input.comment.trim();
        if comment.is_empty() {
            return Err(CodialError::invalid_input("批注内容不能为空"));
        }
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        in_tx(&mut conn, |tx| {
            let cur = load_summary(tx, design_id)?;
            let revision = input.revision.unwrap_or(cur.current_revision);
            let pin_id = next_pin_id(tx)?;
            let x = input.x.clamp(0.0, 100.0);
            let y = input.y.clamp(0.0, 100.0);
            let selector = input.selector.trim().to_string();
            tx.execute(
                "INSERT INTO ui_design_pins (
                    id, design_id, revision, x, y, selector, comment, resolved, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
                params![&pin_id, design_id, revision, x, y, &selector, comment, &now],
            )
            .map_err(|e| CodialError::internal(format!("insert ui pin: {e}")))?;
            tx.execute(
                "UPDATE ui_designs SET updated_at = ?2 WHERE id = ?1",
                params![design_id, &now],
            )
            .map_err(|e| CodialError::internal(format!("touch ui_design on pin: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(UiDesignPin {
                id: pin_id,
                design_id: design_id.to_string(),
                revision,
                x,
                y,
                selector,
                comment: comment.to_string(),
                resolved: false,
                created_at: now,
            })
        })
    }

    pub fn update_pin(
        &self,
        design_id: &str,
        pin_id: &str,
        input: UpdateUiPinInput,
    ) -> Result<UiDesignPin> {
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        in_tx(&mut conn, |tx| {
            let mut pin = load_pin(tx, design_id, pin_id)?;
            if let Some(comment) = input.comment {
                let c = comment.trim();
                if c.is_empty() {
                    return Err(CodialError::invalid_input("批注内容不能为空"));
                }
                pin.comment = c.to_string();
            }
            if let Some(resolved) = input.resolved {
                pin.resolved = resolved;
            }
            tx.execute(
                "UPDATE ui_design_pins SET comment = ?3, resolved = ?4 WHERE design_id = ?1 AND id = ?2",
                params![design_id, pin_id, &pin.comment, i64::from(pin.resolved)],
            )
            .map_err(|e| CodialError::internal(format!("update ui pin: {e}")))?;
            tx.execute(
                "UPDATE ui_designs SET updated_at = ?2 WHERE id = ?1",
                params![design_id, &now],
            )
            .map_err(|e| CodialError::internal(format!("touch ui_design on pin update: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(pin)
        })
    }

    pub fn delete_pin(&self, design_id: &str, pin_id: &str) -> Result<()> {
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        in_tx(&mut conn, |tx| {
            let changed = tx
                .execute(
                    "DELETE FROM ui_design_pins WHERE design_id = ?1 AND id = ?2",
                    params![design_id, pin_id],
                )
                .map_err(|e| CodialError::internal(format!("delete ui pin: {e}")))?;
            if changed == 0 {
                return Err(CodialError::not_found(format!("批注不存在：{pin_id}")));
            }
            tx.execute(
                "UPDATE ui_designs SET updated_at = ?2 WHERE id = ?1",
                params![design_id, &now],
            )
            .map_err(|e| CodialError::internal(format!("touch ui_design on pin delete: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(())
        })
    }

    pub fn get_component_props(
        &self,
        project_id: &str,
        file: &str,
    ) -> Result<Option<serde_json::Value>> {
        let Some(conn) = self.open_ro_optional()? else {
            return Ok(None);
        };
        let has_table: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ui_component_props')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CodialError::internal(format!("probe ui_component_props: {e}")))?;
        if !has_table {
            return Ok(None);
        }
        let norm = normalize_file_key(file);
        match conn.query_row(
            "SELECT props_json FROM ui_component_props WHERE project_id = ?1 AND file = ?2",
            params![project_id, &norm],
            |r| r.get::<_, String>(0),
        ) {
            Ok(raw) => {
                let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
                    CodialError::internal(format!("parse saved component props: {e}"))
                })?;
                Ok(Some(parsed))
            }
            Err(codial_shared::sqlite::rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(CodialError::internal(format!(
                "load component props: {e}"
            ))),
        }
    }

    pub fn save_component_props(
        &self,
        project_id: &str,
        file: &str,
        props: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        if !props.is_object() {
            return Err(CodialError::invalid_input("组件 Props 必须是 JSON 对象"));
        }
        let mut conn = self.open_rw_ready()?;
        let now = Utc::now().to_rfc3339();
        let norm = normalize_file_key(file);
        let raw = serde_json::to_string(props)
            .map_err(|e| CodialError::internal(format!("serialize component props: {e}")))?;
        in_tx(&mut conn, |tx| {
            tx.execute(
                "INSERT INTO ui_component_props (project_id, file, props_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(project_id, file) DO UPDATE SET
                   props_json = excluded.props_json,
                   updated_at = excluded.updated_at",
                params![project_id, &norm, &raw, &now],
            )
            .map_err(|e| CodialError::internal(format!("save component props: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(())
        })?;
        Ok(props.clone())
    }

    pub fn delete_component_props(&self, project_id: &str, file: &str) -> Result<()> {
        let mut conn = self.open_rw_ready()?;
        let norm = normalize_file_key(file);
        in_tx(&mut conn, |tx| {
            tx.execute(
                "DELETE FROM ui_component_props WHERE project_id = ?1 AND file = ?2",
                params![project_id, &norm],
            )
            .map_err(|e| CodialError::internal(format!("delete component props: {e}")))?;
            bump_workspace_revision(tx)?;
            Ok(())
        })
    }
}

fn normalize_file_key(file: &str) -> String {
    file.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

fn clean_opt(v: Option<String>) -> Option<String> {
    v.and_then(|s| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn sanitize_id(raw: &str) -> Result<String> {
    let valid = raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if !valid || raw.len() > 64 {
        return Err(CodialError::invalid_input(
            "UI 设计 ID 仅允许字母、数字、连字符和下划线（最多 64 字符）",
        ));
    }
    Ok(raw.to_string())
}

fn next_design_id(conn: &Connection) -> Result<String> {
    let mut seq = 1u64;
    let mut stmt = conn
        .prepare("SELECT id FROM ui_designs WHERE id LIKE 'ui-%'")
        .map_err(|e| CodialError::internal(format!("prepare next_design_id: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("query next_design_id: {e}")))?;
    for id in rows.flatten() {
        if let Some(n) = id.strip_prefix("ui-").and_then(|s| s.parse::<u64>().ok()) {
            seq = seq.max(n + 1);
        }
    }
    Ok(format!("ui-{seq:03}"))
}

fn next_pin_id(conn: &Connection) -> Result<String> {
    let mut seq = 1u64;
    let mut stmt = conn
        .prepare("SELECT id FROM ui_design_pins WHERE id LIKE 'pin-%'")
        .map_err(|e| CodialError::internal(format!("prepare next_pin_id: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| CodialError::internal(format!("query next_pin_id: {e}")))?;
    for id in rows.flatten() {
        if let Some(n) = id.strip_prefix("pin-").and_then(|s| s.parse::<u64>().ok()) {
            seq = seq.max(n + 1);
        }
    }
    Ok(format!("pin-{seq:04}"))
}

fn map_summary_row(r: &codial_shared::sqlite::rusqlite::Row<'_>) -> codial_shared::sqlite::rusqlite::Result<UiDesignSummary> {
    let kind_raw: String = r.get(2)?;
    let source_raw: String = r.get(3)?;
    let status_raw: String = r.get(8)?;
    Ok(UiDesignSummary {
        id: r.get(0)?,
        title: r.get(1)?,
        kind: UiDesignKind::parse(&kind_raw),
        source_type: UiSourceType::parse(&source_raw),
        project_id: r.get(4)?,
        target_unit_id: r.get(5)?,
        target_unit_name: r.get(6)?,
        external_url: r.get(7)?,
        status: UiDesignStatus::parse(&status_raw),
        current_revision: r.get(9)?,
        spec_id: r.get(10)?,
        description: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
        open_pin_count: r.get(14)?,
        total_pin_count: r.get(15)?,
    })
}

fn load_summary(conn: &Connection, id: &str) -> Result<UiDesignSummary> {
    let sql = "
        SELECT
            d.id, d.title, d.kind, d.source_type, d.project_id,
            d.target_unit_id, d.target_unit_name, d.external_url,
            d.status, d.current_revision, d.spec_id, d.description,
            d.created_at, d.updated_at,
            (SELECT COUNT(*) FROM ui_design_pins p WHERE p.design_id = d.id AND p.resolved = 0) AS open_pins,
            (SELECT COUNT(*) FROM ui_design_pins p WHERE p.design_id = d.id) AS total_pins
        FROM ui_designs d
        WHERE d.id = ?1
    ";
    match conn.query_row(sql, [id], map_summary_row) {
        Ok(item) => Ok(item),
        Err(codial_shared::sqlite::rusqlite::Error::QueryReturnedNoRows) => {
            Err(CodialError::not_found(format!("UI 设计不存在：{id}")))
        }
        Err(e) => Err(CodialError::internal(format!("load ui_design {id}: {e}"))),
    }
}

fn load_revision_summaries(conn: &Connection, id: &str) -> Result<Vec<UiDesignRevisionSummary>> {
    let mut stmt = conn
        .prepare(
            "SELECT version, source_type, note, created_by, created_at,
                    length(trim(html)) > 0, length(trim(image_data_url)) > 0, length(trim(external_url)) > 0
             FROM ui_design_revisions
             WHERE design_id = ?1
             ORDER BY version DESC",
        )
        .map_err(|e| CodialError::internal(format!("prepare revisions: {e}")))?;
    let rows = stmt
        .query_map([id], |r| {
            let src_raw: String = r.get(1)?;
            Ok(UiDesignRevisionSummary {
                version: r.get(0)?,
                source_type: UiSourceType::parse(&src_raw),
                note: r.get(2)?,
                created_by: r.get(3)?,
                created_at: r.get(4)?,
                has_html: r.get::<_, i64>(5)? != 0,
                has_image: r.get::<_, i64>(6)? != 0,
                has_external_url: r.get::<_, i64>(7)? != 0,
            })
        })
        .map_err(|e| CodialError::internal(format!("query revisions: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| CodialError::internal(format!("read revision summary: {e}")))?);
    }
    Ok(out)
}

fn load_revision(conn: &Connection, id: &str, version: i64) -> Result<Option<UiDesignRevision>> {
    match conn.query_row(
        "SELECT version, source_type, html, image_data_url, external_url, note, created_by, created_at
         FROM ui_design_revisions
         WHERE design_id = ?1 AND version = ?2",
        params![id, version],
        |r| {
            let src_raw: String = r.get(1)?;
            Ok(UiDesignRevision {
                version: r.get(0)?,
                source_type: UiSourceType::parse(&src_raw),
                html: r.get(2)?,
                image_data_url: r.get(3)?,
                external_url: r.get(4)?,
                note: r.get(5)?,
                created_by: r.get(6)?,
                created_at: r.get(7)?,
            })
        },
    ) {
        Ok(rev) => Ok(Some(rev)),
        Err(codial_shared::sqlite::rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(CodialError::internal(format!("load revision: {e}"))),
    }
}

fn load_pins(conn: &Connection, design_id: &str) -> Result<Vec<UiDesignPin>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, design_id, revision, x, y, selector, comment, resolved, created_at
             FROM ui_design_pins
             WHERE design_id = ?1
             ORDER BY resolved ASC, created_at ASC",
        )
        .map_err(|e| CodialError::internal(format!("prepare pins: {e}")))?;
    let rows = stmt
        .query_map([design_id], |r| {
            Ok(UiDesignPin {
                id: r.get(0)?,
                design_id: r.get(1)?,
                revision: r.get(2)?,
                x: r.get(3)?,
                y: r.get(4)?,
                selector: r.get(5)?,
                comment: r.get(6)?,
                resolved: r.get::<_, i64>(7)? != 0,
                created_at: r.get(8)?,
            })
        })
        .map_err(|e| CodialError::internal(format!("query pins: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| CodialError::internal(format!("read pin: {e}")))?);
    }
    Ok(out)
}

fn load_pin(conn: &Connection, design_id: &str, pin_id: &str) -> Result<UiDesignPin> {
    match conn.query_row(
        "SELECT id, design_id, revision, x, y, selector, comment, resolved, created_at
         FROM ui_design_pins
         WHERE design_id = ?1 AND id = ?2",
        params![design_id, pin_id],
        |r| {
            Ok(UiDesignPin {
                id: r.get(0)?,
                design_id: r.get(1)?,
                revision: r.get(2)?,
                x: r.get(3)?,
                y: r.get(4)?,
                selector: r.get(5)?,
                comment: r.get(6)?,
                resolved: r.get::<_, i64>(7)? != 0,
                created_at: r.get(8)?,
            })
        },
    ) {
        Ok(pin) => Ok(pin),
        Err(codial_shared::sqlite::rusqlite::Error::QueryReturnedNoRows) => {
            Err(CodialError::not_found(format!("批注不存在：{pin_id}")))
        }
        Err(e) => Err(CodialError::internal(format!("load pin: {e}"))),
    }
}
