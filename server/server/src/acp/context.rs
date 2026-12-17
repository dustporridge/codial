use crate::Workspace;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AcpScope {
    Workspace,
    Project,
    Module,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeTarget {
    pub scope: AcpScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
}

/// Choose the working directory for the ACP agent subprocess.
pub fn resolve_cwd(ws: &Workspace, target: &ScopeTarget) -> PathBuf {
    if matches!(target.scope, AcpScope::Project | AcpScope::Module) {
        if let Some(pid) = target.project_id.as_deref() {
            if let Some(proj) = ws.config.projects.iter().find(|p| p.id.0 == pid) {
                let candidate = PathBuf::from(&proj.path);
                let abs = if candidate.is_absolute() {
                    candidate
                } else {
                    ws.root.join(candidate)
                };
                if abs.is_dir() {
                    return abs;
                }
            }
        }
    }
    ws.root.clone()
}

/// Build a compact, scope-bounded system context prefix prepended to the first prompt.
pub fn build_context_prefix(ws: &Workspace, snapshot: &Value, target: &ScopeTarget) -> String {
    let mut lines = vec![
        "[Codial Workspace Context]".to_owned(),
        format!("Workspace root: {}", ws.root.display()),
        "You have access to the `codial` MCP server already bound to this workspace.".to_owned(),
    ];
    match target.scope {
        AcpScope::Workspace => {
            lines.push("Scope: ENTIRE WORKSPACE (cross-project orchestration).".to_owned());
            if let Some(profiles) = snapshot["boundaries"]["profiles"].as_object() {
                let mut summary = Vec::new();
                for (pid, p) in profiles {
                    summary.push(format!(
                        "{pid}(entries={}, cores={}, exits={}, matched={}, candidates={}, unmatched={})",
                        p["entryCount"].as_u64().unwrap_or(0),
                        p["coreCount"].as_u64().unwrap_or(0),
                        p["exitCount"].as_u64().unwrap_or(0),
                        p["matchedCount"].as_u64().unwrap_or(0),
                        p["candidateCount"].as_u64().unwrap_or(0),
                        p["unmatchedCount"].as_u64().unwrap_or(0),
                    ));
                }
                if !summary.is_empty() {
                    lines.push(format!("Projects: {}", summary.join("; ")));
                }
            }
            lines.push(
                "Recommended MCP tools: codial_project_profile, codial_contract_matches, codial_exit_points, codial_domains."
                    .to_owned(),
            );
        }
        AcpScope::Project => {
            let pid = target.project_id.as_deref().unwrap_or("");
            lines.push(format!(
                "Scope: SINGLE PROJECT `{pid}` (classification cleanup & module organization)."
            ));
            if let Some(p) = snapshot["boundaries"]["profiles"].get(pid) {
                lines.push(format!(
                    "Project profile: entries={}, cores={}, exits={}, resources={}.",
                    p["entryCount"].as_u64().unwrap_or(0),
                    p["coreCount"].as_u64().unwrap_or(0),
                    p["exitCount"].as_u64().unwrap_or(0),
                    p["resourceCount"].as_u64().unwrap_or(0),
                ));
            }
            lines.push(
                "For classification use codial_classify_queue, codial_classify_explain and codial_classify_units with fresh fingerprints. Never override human decisions."
                    .to_owned(),
            );
        }
        AcpScope::Module => {
            let pid = target.project_id.as_deref().unwrap_or("");
            let mid = target.module_id.as_deref().unwrap_or("");
            lines.push(format!(
                "Scope: SINGLE BUSINESS MODULE `{mid}` in project `{pid}` (documentation, specs, skills & module authoring)."
            ));
            if let Some(domains) = snapshot["domains"]["domains"].as_array() {
                if let Some(dom) = domains
                    .iter()
                    .find(|d| d["id"].as_str() == Some(mid) || d["name"].as_str() == Some(mid))
                {
                    let name = dom["name"].as_str().unwrap_or(mid);
                    let chain_count = dom["chainIds"].as_array().map(|a| a.len()).unwrap_or(0);
                    lines.push(format!(
                        "Module `{name}` currently owns {chain_count} functional chains."
                    ));
                }
            }
            lines.push(
                "Recommended MCP tools: codial_target_context, codial_relations, codial_functional_chains, codial_doc_create, codial_skill_create, codial_annotation_set."
                    .to_owned(),
            );
        }
    }
    if !matches!(target.scope, AcpScope::Module) {
        lines.push("For business module planning work one project at a time. Read all codial_module_plan_context pages. Group feature IDs by business purpose using direct entries, implementation methods, direct tables and source as evidence. Shared dependencies alone do not establish ownership. Skip locked chains. Use codial_module_plan_propose with the current revision and apply only when requested via codial_module_plan_apply with the returned proposalId. Never use workspace-wide plan replacement for a project. If write tools are unavailable, report suggestions only.".to_owned());
    }
    lines.join("\n")
}
