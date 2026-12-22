use crate::{
    projection::derive_all,
    storage::{
        current_revision, init_tables, list_domains, list_modules, purge_project_tx,
        upsert_domain_tx, upsert_module_tx,
    },
    types::{BusinessDomain, BusinessModule, WorkbenchGraph, WorkbenchInput},
};
use codial_foundation::{
    sqlite::{in_tx, open_ro, open_rw, rusqlite::Transaction},
    CodialError, ProjectId, Result, Revision,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Public service for L3 modules, L4 contracts, L5 business domains, and workbench canvas projection.
#[derive(Debug, Clone)]
pub struct WorkbenchService {
    db_path: PathBuf,
    readonly: bool,
}

impl WorkbenchService {
    pub fn new(db_path: impl AsRef<Path>, readonly: bool) -> Result<Self> {
        let db_path = db_path.as_ref().to_path_buf();
        if !readonly {
            let conn = open_rw(&db_path)?;
            init_tables(&conn)?;
        }
        Ok(Self { db_path, readonly })
    }

    fn require_writable(&self) -> Result<()> {
        if self.readonly {
            return Err(CodialError::read_only("当前工作区为只读模式"));
        }
        Ok(())
    }

    pub fn revision(&self) -> Result<Revision> {
        let conn = open_ro(&self.db_path)?;
        current_revision(&conn)
    }

    pub fn list_modules(&self) -> Result<Vec<BusinessModule>> {
        let conn = open_ro(&self.db_path)?;
        list_modules(&conn)
    }

    pub fn list_domains(&self) -> Result<Vec<BusinessDomain>> {
        let conn = open_ro(&self.db_path)?;
        list_domains(&conn)
    }

    pub fn save_module(
        &self,
        module: &BusinessModule,
        expected_revision: Revision,
        is_human: bool,
    ) -> Result<Revision> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        let now = now_rfc3339();
        in_tx(&mut conn, |tx| {
            upsert_module_tx(tx, module, expected_revision, is_human, &now)
        })
    }

    pub fn save_domain(
        &self,
        domain: &BusinessDomain,
        expected_revision: Revision,
    ) -> Result<Revision> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        let now = now_rfc3339();
        in_tx(&mut conn, |tx| {
            upsert_domain_tx(tx, domain, expected_revision, &now)
        })
    }

    pub fn purge_project_tx(
        &self,
        tx: &Transaction<'_>,
        project_id: &ProjectId,
    ) -> Result<Revision> {
        self.require_writable()?;
        let now = now_rfc3339();
        purge_project_tx(tx, project_id, &now)
    }

    /// Projects L2->L3->L4->Workbench graph using persisted confirmed modules.
    pub fn project(&self, data: &mut Value, input: &WorkbenchInput) -> Result<WorkbenchGraph> {
        let saved = self.list_modules()?;
        let saved_val = if saved.is_empty() {
            None
        } else {
            Some(serde_json::to_value(&saved).map_err(|e| {
                CodialError::internal(format!("failed to serialize saved modules: {e}"))
            })?)
        };
        Ok(derive_all(data, input, saved_val.as_ref()))
    }
}
