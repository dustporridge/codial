use crate::WorkspaceServices;
use codial_analysis::ProjectScanRequest;
use codial_foundation::{
    sqlite::{current_workspace_revision, open_ro},
    CodialError, ProjectId, Result, Revision,
};
use codial_workbench::{ProjectDescriptor, WorkbenchGraph, WorkbenchInput};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub l1_pending: usize,
    pub l3_auto_modules: usize,
    pub l5_dirty_domains: usize,
    pub needs_agent: bool,
}

#[derive(Debug)]
pub struct WorkspaceSnapshot {
    pub workspace_revision: Revision,
    pub facts: Value,
    pub workbench: WorkbenchGraph,
    pub sync_summary: SyncSummary,
}

/// Scans requested projects (or all registered projects if `project_ids` is empty) outside SQLite transactions,
/// then returns a consistent single-snapshot view.
pub fn sync_workspace(
    svcs: &WorkspaceServices,
    project_ids: &[ProjectId],
) -> Result<WorkspaceSnapshot> {
    let projects = svcs.workspace.list_projects()?;
    if !project_ids.is_empty() {
        for pid in project_ids {
            if !projects.iter().any(|p| &p.id == pid) {
                return Err(CodialError::not_found(format!("指定的工程不存在：{pid}")));
            }
        }
    }

    for p in &projects {
        if !project_ids.is_empty() && !project_ids.contains(&p.id) {
            continue;
        }
        if !p.exists {
            continue;
        }
        let req = ProjectScanRequest {
            project_id: p.id.clone(),
            absolute_path: p.absolute_path.clone(),
            stacks: p.scan.stacks.clone(),
            profiles: Default::default(),
            selected_stacks: Vec::new(),
            source_identity: format!("{}:{:?}", p.absolute_path.display(), p.scan.stacks),
        };
        let _ = svcs.analysis.scan_project(&req)?;
    }

    read_snapshot(svcs)
}

/// Reads facts, workbench projection, and sync summary from one consistent workspace state.
pub fn read_snapshot(svcs: &WorkspaceServices) -> Result<WorkspaceSnapshot> {
    let conn = open_ro(&svcs.context().db_path)?;
    let ws_rev = current_workspace_revision(&conn)?;
    drop(conn);

    let info = svcs.workspace.info()?;
    let projects = svcs.workspace.list_projects()?;
    let (_, raw_analyses) = svcs.analysis.raw_analyses()?;
    let effective = svcs.analysis.effective_view()?;
    let domains = svcs.workbench.list_domains()?;

    let mut data = json!({
        "version": 4,
        "workspaceId": info.workspace_id,
        "workspaceRevision": ws_rev,
        "project": { "name": info.name, "path": info.root },
        "projects": projects,
        "units": [],
        "entries": [],
        "chains": [],
        "links": [],
        "methodEdges": [],
        "parseIssues": [],
    });

    for (_, analysis) in &raw_analyses {
        for (k, rows) in [
            ("units", json!(analysis.units)),
            ("entries", json!(analysis.entries)),
            ("chains", json!(analysis.chains)),
            ("links", json!(analysis.links)),
            ("methodEdges", json!(analysis.method_edges)),
            ("parseIssues", json!(analysis.parse_issues)),
        ] {
            if let Value::Array(vals) = rows {
                data[k].as_array_mut().unwrap().extend(vals);
            }
        }
    }

    let wb_input = WorkbenchInput {
        projects: projects
            .iter()
            .map(|p| ProjectDescriptor {
                id: p.id.clone(),
                name: p.name.clone(),
                services: Vec::new(),
            })
            .collect(),
        service_bindings: Vec::new(),
    };
    let workbench = svcs.workbench.project(&mut data, &wb_input)?;

    let l1_pending = effective.review_queue.len();
    let l3_auto_modules = workbench
        .modules
        .iter()
        .filter(|m| m.id.starts_with("auto:"))
        .count();
    let l5_dirty_domains = domains.iter().filter(|d| d.dirty).count();

    let sync_summary = SyncSummary {
        l1_pending,
        l3_auto_modules,
        l5_dirty_domains,
        needs_agent: l1_pending > 0 || l3_auto_modules > 0 || l5_dirty_domains > 0,
    };

    Ok(WorkspaceSnapshot {
        workspace_revision: ws_rev,
        facts: data,
        workbench,
        sync_summary,
    })
}
