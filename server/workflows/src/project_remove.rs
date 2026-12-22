use crate::WorkspaceServices;
use codial_foundation::{
    sqlite::{in_tx, open_rw},
    ProjectId, Result, Revision,
};

/// Atomically removes a project registration, purges active analysis/module data,
/// and marks historical Spec & Knowledge references invalid without touching source files.
pub fn remove_project(
    svcs: &WorkspaceServices,
    project_id: &ProjectId,
    expected_revision: Revision,
) -> Result<Revision> {
    let mut conn = open_rw(&svcs.context().db_path)?;
    in_tx(&mut conn, |tx| {
        let next_rev = svcs
            .workspace
            .remove_project_tx(tx, project_id, expected_revision)?;
        svcs.analysis.purge_project_tx(tx, project_id)?;
        svcs.workbench.purge_project_tx(tx, project_id)?;
        svcs.spec.mark_project_invalid_tx(tx, project_id)?;
        svcs.knowledge.mark_project_invalid_tx(tx, project_id)?;
        Ok(next_rev)
    })
}
