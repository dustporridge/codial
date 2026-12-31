//! Cross-module runtime facade & storage coordination built purely on the 4 business modules.
pub mod actions;
pub mod business_domains;
pub mod digest;
pub mod impact;
pub mod knowledge;
pub mod module_plan;
pub mod projects;
pub mod registry;
pub mod review_ops;
pub mod scan;
pub mod settings;
pub mod snapshot;
pub mod spec_bridge;
pub mod sync_state;
pub mod workbench_view;
pub mod workspace;

pub use codial_classifier::planning::navigation;
pub use codial_classifier::planning::relations;
pub use codial_classifier::query;
pub use workspace::Workspace;

use anyhow::Result;
use codial_classifier::{
    model::ProjectIndex,
    storage::reviews as review_sqlite,
    storage::snapshot::{self as snapshot_store, ProjectSourceSpec},
};
use codial_found::{
    config::{ProjectConfig, WorkspaceConfig},
    user_registry,
};
use codial_shared::sqlite::open_rw;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub fn default_workspace() -> Result<PathBuf> {
    Ok(user_registry::home()?.join("default"))
}

pub fn revision(root: &Path) -> u64 {
    let mut h = blake3::Hasher::new();
    for rel in [".codial/state.sqlite3", ".codial/state.sqlite3-wal"] {
        if let Ok(meta) = fs::metadata(root.join(rel)) {
            h.update(rel.as_bytes());
            h.update(&meta.len().to_le_bytes());
            if let Ok(modified) = meta.modified() {
                if let Ok(d) = modified.duration_since(std::time::UNIX_EPOCH) {
                    h.update(&d.as_nanos().to_le_bytes());
                }
            }
        }
    }
    let bytes = h.finalize();
    u64::from_le_bytes(bytes.as_bytes()[..8].try_into().unwrap_or([0; 8]))
}

fn project_spec(p: &ProjectConfig) -> Result<ProjectSourceSpec> {
    let source_key = serde_json::to_string(&(&p.path, &p.scan, p.extra.get("stacks")))?;
    Ok(ProjectSourceSpec {
        id: p.id.0.clone(),
        source_key,
    })
}

fn commit(
    root: &Path,
    data: &Value,
    config: &WorkspaceConfig,
    previous: &WorkspaceConfig,
    signatures: &BTreeMap<String, String>,
    indexes: &BTreeMap<String, ProjectIndex>,
    reviews: Option<&codial_classifier::review::Reviews>,
) -> Result<()> {
    let path = codial_shared::sqlite::state_path(root);
    let mut db = open_rw(&path)?;
    let specs: Vec<ProjectSourceSpec> = config
        .projects
        .iter()
        .map(project_spec)
        .collect::<Result<_>>()?;
    let proj_json = serde_json::to_value(&config.projects)?;

    let tx = db.transaction_with_behavior(
        codial_shared::sqlite::rusqlite::TransactionBehavior::Immediate,
    )?;
    codial_found::registration::save_tx(&tx, previous, config)?;
    snapshot_store::commit_tx(&tx, data, &specs, &proj_json, signatures, indexes)?;
    if let Some(reviews) = reviews {
        review_sqlite::save_tx(&tx, reviews)?;
    }
    tx.commit()?;
    Ok(())
}
fn remove_project(
    root: &Path,
    previous: &WorkspaceConfig,
    next: &WorkspaceConfig,
    project_id: &str,
) -> Result<()> {
    let mut db = open_rw(&codial_shared::sqlite::state_path(root))?;
    let tx = db.transaction_with_behavior(
        codial_shared::sqlite::rusqlite::TransactionBehavior::Immediate,
    )?;
    codial_found::registration::save_tx(&tx, previous, next)?;
    review_sqlite::purge_project_tx(&tx, project_id)?;
    snapshot_store::purge_project_tx(&tx, project_id)?;
    tx.commit()?;
    Ok(())
}
/// Converts a `WorkspaceConfig` into the pure `WorkbenchInput` snapshot for `codial-classifier::planning`.
pub fn workbench_input(config: &WorkspaceConfig) -> codial_classifier::planning::WorkbenchInput {
    codial_classifier::planning::WorkbenchInput {
        projects: config
            .projects
            .iter()
            .map(|p| codial_classifier::planning::ProjectDescriptor {
                id: p.id.clone(),
                name: p.name.clone().unwrap_or_else(|| p.id.0.clone()),
                services: p
                    .extra
                    .get("services")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect(),
        service_bindings: config
            .extra
            .get("serviceBindings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    }
}

/// Resolve persisted references against this snapshot, without changing the
/// workspace configuration on read or acknowledging any pending decisions.
fn projected_config<'a>(
    data: &Value,
    config: &'a WorkspaceConfig,
) -> std::borrow::Cow<'a, WorkspaceConfig> {
    let mut result = std::borrow::Cow::Borrowed(config);
    if data["legacyPlans"].is_object() {
        codial_classifier::incremental::legacy::restore(
            &data["legacyPlans"],
            &mut result.to_mut().extra,
        );
    }
    if data["identity"]["referenceLog"].as_array().is_some_and(|v|!v.is_empty()) || data["identity"]["aliases"]
        .as_object()
        .is_some_and(|m| !m.is_empty())
    {
        codial_classifier::incremental::identity::project_references(
            data,
            &mut result.to_mut().extra,
        );
    }
    result
}

/// Derive L2 functional chains and module/workbench projections.
pub fn derive_views(data: &mut Value, config: &WorkspaceConfig) {
    let config = projected_config(data, config);
    let input = workbench_input(&config);
    let stable = &data["identity"]["stable"].clone();
    for u in data["units"].as_array_mut().into_iter().flatten() {
        if let Some(id) = u["id"].as_str() {
            u["stableId"] = stable
                .get(id)
                .cloned()
                .unwrap_or_else(|| serde_json::json!(id));
        }
    }
    let _ = codial_classifier::planning::projection::derive_all(
        data,
        &input,
        config.extra.get("modules"),
    );
    let mut proposals = vec![];
    if let Some(drafts) = config.extra.get("moduleDrafts").and_then(Value::as_object) {
        for (project, draft) in drafts {
            for module in draft["modules"].as_array().into_iter().flatten() {
                let mut row = module.clone();
                row["projectId"] = Value::String(project.clone());
                row["proposalId"] = draft["proposalId"].clone();
                row["members"] = serde_json::json!([]);
                row["status"] = serde_json::json!("proposed");
                proposals.push(row);
            }
        }
    }
    data["domains"]["proposals"] = Value::Array(proposals);
}
