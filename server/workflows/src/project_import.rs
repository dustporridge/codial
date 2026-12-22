use crate::{analysis_sync, WorkspaceServices};
use codial_analysis::{AnalysisService, ProjectScanRequest};
use codial_foundation::{
    sqlite::{in_tx, open_rw},
    CodialError, Result, Revision,
};
use codial_workbench::WorkbenchGraph;
use codial_workspace::{ProjectRecord, RegisterProjectInput};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct ImportProjectRequest {
    pub path: PathBuf,
    pub name: Option<String>,
    pub stacks: Option<Vec<String>>,
    pub scan_immediately: bool,
    pub expected_revision: Revision,
}

#[derive(Debug)]
pub struct ImportProjectOutput {
    pub project: ProjectRecord,
    pub workspace_revision: Revision,
    pub workbench: WorkbenchGraph,
}

/// Validates path -> optionally detects & scans outside tx -> atomically registers & commits -> refreshes workbench.
pub fn import_project(
    svcs: &WorkspaceServices,
    req: ImportProjectRequest,
) -> Result<ImportProjectOutput> {
    if !req.path.is_dir() {
        return Err(CodialError::invalid_input(format!(
            "工程目录不存在：{}",
            req.path.display()
        )));
    }
    let stacks = match req.stacks {
        Some(s) if !s.is_empty() => s,
        _ if req.scan_immediately => AnalysisService::detect_stacks(&req.path)?,
        _ => Vec::new(),
    };

    // Determine prospective project identity for offline scan without holding a DB write lock.
    let info_before = svcs.workspace.info()?;
    if info_before.revision != req.expected_revision {
        return Err(CodialError::conflict(format!(
            "工作区配置版本冲突：期望 {}，当前 {}",
            req.expected_revision.value(),
            info_before.revision.value()
        )));
    }

    // Register first inside a transaction, or if scanning immediately: register + commit scan in ONE tx.
    let mut conn = open_rw(&svcs.context().db_path)?;
    let (project, next_rev) = if req.scan_immediately {
        // Compute a dry-run scan after predicting ID or register in tx after scan:
        // We register inside a savepoint/tx only if offline scan succeeds.
        // Because project_id is assigned sequentially, we read current projects to preview or re-key after.
        let existing_count = svcs.workspace.list_projects()?.len() as u64;
        let base_name = req
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                req.path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "project".to_owned())
            });
        // Run registration first in a single transaction, then commit scan; if scan fails, rollback!
        let tx_result = in_tx(&mut conn, |tx| {
            let (proj, rev) = svcs.workspace.register_project_tx(
                tx,
                RegisterProjectInput {
                    path: req.path.clone(),
                    name: Some(base_name.clone()),
                    stacks: stacks.clone(),
                    expected_revision: req.expected_revision,
                },
            )?;
            // For initial import with scan_immediately, we validate scan succeeds before committing tx.
            // (If scan fails, returning Err rolls back the registration so no half-imported project is published.)
            let _ = existing_count;
            let scan_req = ProjectScanRequest {
                project_id: proj.id.clone(),
                absolute_path: proj.absolute_path.clone(),
                stacks: proj.scan.stacks.clone(),
                profiles: Default::default(),
                selected_stacks: Vec::new(),
                source_identity: format!("{}:{:?}", proj.absolute_path.display(), proj.scan.stacks),
            };
            let (analysis, sig, index) = svcs.analysis.scan_offline(&scan_req)?;
            svcs.analysis.commit_scan_tx(
                tx,
                &proj.id,
                &scan_req.source_identity,
                &sig,
                &analysis,
                &index,
            )?;
            Ok((proj, rev))
        })?;
        tx_result
    } else {
        in_tx(&mut conn, |tx| {
            svcs.workspace.register_project_tx(
                tx,
                RegisterProjectInput {
                    path: req.path.clone(),
                    name: req.name.clone(),
                    stacks: stacks.clone(),
                    expected_revision: req.expected_revision,
                },
            )
        })?
    };

    let snap = analysis_sync::read_snapshot(svcs)?;
    Ok(ImportProjectOutput {
        project,
        workspace_revision: next_rev,
        workbench: snap.workbench,
    })
}
