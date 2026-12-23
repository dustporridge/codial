//! Layered incremental synchronization state (L1 / L3 / L5 dirty & pending summary).
//!
//! Computes what actually needs deterministic cleanup vs. Agent incremental attention
//! without re-scanning or re-planning untouched units, modules, or business domains.

use super::{query::items, workbench_view as workbench};
use codial_classifier::review::{fingerprint, Reviews};
use codial_found::config::WorkspaceConfig;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

pub fn summarize(
    facts: &Value,
    config: &WorkspaceConfig,
    reviews: &Reviews,
    project_filter: Option<&str>,
) -> Value {
    summarize_graph(
        facts,
        config,
        reviews,
        project_filter,
        workbench::project(facts, config),
    )
}

pub(crate) fn summarize_graph(
    facts: &Value,
    config: &WorkspaceConfig,
    reviews: &Reviews,
    project_filter: Option<&str>,
    wb: Value,
) -> Value {
    let valid_projects: HashSet<&str> = items(&wb, "projects")
        .iter()
        .filter_map(|p| p["id"].as_str())
        .collect();
    let units_by_id: HashMap<&str, &Value> = items(facts, "units")
        .iter()
        .filter_map(|u| Some((u["id"].as_str()?, u)))
        .collect();
    let chains_by_id: HashMap<&str, &Value> = items(facts, "functionalChains")
        .iter()
        .filter_map(|c| Some((c["id"].as_str()?, c)))
        .collect();

    // Per-project L1 metrics
    let mut l1_unclassified: BTreeMap<String, usize> = BTreeMap::new();
    let mut l1_low_conf: BTreeMap<String, usize> = BTreeMap::new();
    let mut l1_stale: BTreeMap<String, usize> = BTreeMap::new();
    let mut l1_orphan: BTreeMap<String, usize> = BTreeMap::new();
    let mut l1_total: BTreeMap<String, usize> = BTreeMap::new();

    for p in &config.projects {
        let pid = &p.id.0;
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid.as_str()) {
            continue;
        }
        l1_unclassified.insert(pid.clone(), 0);
        l1_low_conf.insert(pid.clone(), 0);
        l1_stale.insert(pid.clone(), 0);
        l1_orphan.insert(pid.clone(), 0);
        l1_total.insert(pid.clone(), 0);
    }

    let mut unit_fps: HashMap<&str, String> = HashMap::new();
    for u in items(facts, "units") {
        let pid = s(u, "projectId");
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid) {
            continue;
        }
        *l1_total.entry(pid.to_owned()).or_default() += 1;
        if u["role"]["category"] == "unclassified" {
            *l1_unclassified.entry(pid.to_owned()).or_default() += 1;
        } else if matches!(
            u["role"]["roleSource"].as_str(),
            Some("name" | "guess" | "framework-hint")
        ) {
            *l1_low_conf.entry(pid.to_owned()).or_default() += 1;
        }
        if let Some(uid) = u["id"].as_str() {
            unit_fps.insert(uid, fingerprint(u));
        }
    }

    for d in reviews.decisions.values() {
        let uid = d.target.unit_id.as_str();
        let pid = units_by_id
            .get(uid)
            .and_then(|u| u["projectId"].as_str())
            .or_else(|| uid.split_once(':').map(|(p, _)| p))
            .unwrap_or_default();
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid) {
            continue;
        }
        match unit_fps.get(uid) {
            Some(fp) => {
                if d.stale(fp) {
                    *l1_stale.entry(pid.to_owned()).or_default() += 1;
                }
            }
            None => {
                if !pid.is_empty() && valid_projects.contains(pid) {
                    *l1_orphan.entry(pid.to_owned()).or_default() += 1;
                }
            }
        }
    }

    // Per-project L3 metrics
    let mut l3_total_chains: BTreeMap<String, usize> = BTreeMap::new();
    let mut l3_confirmed_chains: BTreeMap<String, usize> = BTreeMap::new();
    let mut l3_inherited_chains: BTreeMap<String, usize> = BTreeMap::new();
    let mut l3_unassigned_chains: BTreeMap<String, usize> = BTreeMap::new();
    let mut l3_stale_chains: BTreeMap<String, usize> = BTreeMap::new();
    let mut l3_confirmed_modules: BTreeMap<String, usize> = BTreeMap::new();
    let mut l3_auto_modules: BTreeMap<String, usize> = BTreeMap::new();

    for m in items(&facts["domains"], "domains") {
        let pid = s(m, "projectId");
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid) {
            continue;
        }
        let is_auto = s(m, "id").starts_with("auto:");
        if is_auto {
            *l3_auto_modules.entry(pid.to_owned()).or_default() += 1;
        } else {
            *l3_confirmed_modules.entry(pid.to_owned()).or_default() += 1;
        }
        for link in items(m, "chainIds") {
            let cid = s(link, "chainId");
            if !chains_by_id.contains_key(cid) {
                continue;
            }
            *l3_total_chains.entry(pid.to_owned()).or_default() += 1;
            if is_auto {
                *l3_unassigned_chains.entry(pid.to_owned()).or_default() += 1;
            } else if link["inherited"] == true {
                *l3_inherited_chains.entry(pid.to_owned()).or_default() += 1;
            } else {
                *l3_confirmed_chains.entry(pid.to_owned()).or_default() += 1;
            }
        }
    }

    for saved_mod in config
        .extra
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let pid = s(saved_mod, "projectId");
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid) {
            continue;
        }
        for link in items(saved_mod, "chainIds") {
            let cid = s(link, "chainId");
            if !cid.is_empty() && !chains_by_id.contains_key(cid) {
                *l3_stale_chains.entry(pid.to_owned()).or_default() += 1;
            }
        }
    }

    // L5 workspace-level metrics
    let mut assigned_modules: HashSet<String> = HashSet::new();
    let mut dirty_domains: Vec<Value> = Vec::new();
    let all_module_ids: HashSet<&str> = items(&wb, "modules")
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();

    for d in items(&wb, "businessDomains") {
        let mut missing_members = 0usize;
        for m in items(d, "members") {
            let mid = s(m, "moduleId");
            if !mid.is_empty() {
                assigned_modules.insert(mid.to_owned());
                if !all_module_ids.contains(mid) {
                    missing_members += 1;
                }
            }
        }
        if d["dirty"] == true || missing_members > 0 {
            dirty_domains.push(json!({
                "id": d["id"],
                "name": d["name"],
                "dirty": d["dirty"] == true,
                "missingMembers": missing_members
            }));
        }
    }

    let mut unassigned_confirmed_modules: Vec<Value> = Vec::new();
    let mut total_confirmed_modules = 0usize;
    let mut total_auto_modules = 0usize;
    for m in items(&wb, "modules") {
        let pid = s(m, "projectId");
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid) {
            continue;
        }
        let mid = s(m, "id");
        if mid.starts_with("auto:") {
            total_auto_modules += 1;
        } else {
            total_confirmed_modules += 1;
            if !assigned_modules.contains(mid) {
                unassigned_confirmed_modules.push(json!({
                    "id": mid,
                    "projectId": pid,
                    "name": m["name"]
                }));
            }
        }
    }

    let mut projects_out = Vec::new();
    let mut sum_l1_pending = 0usize;
    let mut sum_l3_pending = 0usize;
    let mut sum_l3_inherited = 0usize;

    for p in &config.projects {
        let pid = &p.id.0;
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid.as_str()) {
            continue;
        }
        let unc = l1_unclassified.get(pid).copied().unwrap_or(0);
        let low = l1_low_conf.get(pid).copied().unwrap_or(0);
        let stale = l1_stale.get(pid).copied().unwrap_or(0);
        let orphan = l1_orphan.get(pid).copied().unwrap_or(0);
        let l1_pending = unc + stale;
        let unassigned = l3_unassigned_chains.get(pid).copied().unwrap_or(0);
        let inherited = l3_inherited_chains.get(pid).copied().unwrap_or(0);
        let stale_chains = l3_stale_chains.get(pid).copied().unwrap_or(0);
        sum_l1_pending += l1_pending;
        sum_l3_pending += unassigned;
        sum_l3_inherited += inherited;

        let proj_unassigned_mods = unassigned_confirmed_modules
            .iter()
            .filter(|m| m["projectId"] == pid.as_str())
            .count();

        let action = if l1_pending > 0 {
            "classify_incremental"
        } else if unassigned > 0 {
            "module_incremental"
        } else if proj_unassigned_mods > 0 {
            "domain_incremental"
        } else {
            "none"
        };

        projects_out.push(json!({
            "projectId": pid,
            "name": p.name.as_deref().unwrap_or(pid),
            "l1": {
                "totalUnits": l1_total.get(pid).copied().unwrap_or(0),
                "unclassified": unc,
                "lowConfidence": low,
                "staleDecisions": stale,
                "orphanDecisions": orphan,
                "pending": l1_pending
            },
            "l3": {
                "totalChains": l3_total_chains.get(pid).copied().unwrap_or(0),
                "confirmedChains": l3_confirmed_chains.get(pid).copied().unwrap_or(0),
                "autoInheritedChains": inherited,
                "unassignedChains": unassigned,
                "staleModuleChains": stale_chains,
                "confirmedModules": l3_confirmed_modules.get(pid).copied().unwrap_or(0),
                "autoModules": l3_auto_modules.get(pid).copied().unwrap_or(0),
                "pending": unassigned
            },
            "l5": {
                "unassignedConfirmedModules": proj_unassigned_mods
            },
            "needsAgent": l1_pending > 0 || unassigned > 0 || proj_unassigned_mods > 0,
            "recommendedAction": action
        }));
    }

    let l5_pending = unassigned_confirmed_modules.len() + dirty_domains.len();
    let recommended_action = if sum_l1_pending > 0 {
        "classify_incremental"
    } else if sum_l3_pending > 0 {
        "module_incremental"
    } else if l5_pending > 0 {
        "domain_incremental"
    } else {
        "none"
    };

    let mut outdated_projects: Vec<String> = Vec::new();
    for p in &config.projects {
        let pid = &p.id.0;
        if project_filter.is_some_and(|f| f != pid) || !valid_projects.contains(pid.as_str()) {
            continue;
        }
        let has_outdated = items(facts, "units").iter().any(|u| {
            u["projectId"] == pid.as_str()
                && !codial_classifier::engine_facade::scan::cache_current(
                    u["stack"].as_str().unwrap_or_default(),
                    u["sourceHash"].as_str().unwrap_or_default(),
                )
        });
        if has_outdated {
            outdated_projects.push(pid.clone());
        }
    }

    json!({
        "revision": wb["revision"],
        "parserVersion": codial_classifier::engine_facade::scan::PARSER_VERSION,
        "graphVersion":codial_classifier::engine_facade::scan::GRAPH_REVISION,
        "parserOutdated": !outdated_projects.is_empty(),
        "parserOutdatedProjects": outdated_projects,
        "needsAgent": sum_l1_pending > 0 || sum_l3_pending > 0 || l5_pending > 0,
        "recommendedAction": recommended_action,
        "summary": {
            "l1Pending": sum_l1_pending,
            "l3Pending": sum_l3_pending,
            "l3AutoInherited": sum_l3_inherited,
            "l5Pending": l5_pending,
            "dirtyDomains": dirty_domains.len(),
            "unassignedConfirmedModules": unassigned_confirmed_modules.len(),
            "totalConfirmedModules": total_confirmed_modules,
            "totalAutoModules": total_auto_modules
        },
        "l5": {
            "unassignedConfirmedModules": unassigned_confirmed_modules,
            "dirtyDomains": dirty_domains
        },
        "projects": projects_out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::projects::prune_workspace_config;
    use codial_found::config::{ProjectConfig, ProjectId};
    use std::path::PathBuf;

    fn proj(id: &str) -> ProjectConfig {
        ProjectConfig {
            id: ProjectId(id.into()),
            name: Some(id.into()),
            path: PathBuf::from(id),
            scan: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn prune_workspace_config_removes_deleted_project_domains_and_marks_partial_dirty() {
        let mut cfg = WorkspaceConfig {
            name: "ws".into(),
            projects: vec![proj("backend"), proj("frontend")],
            extra: Default::default(),
        };
        cfg.extra.insert(
            "modules".into(),
            json!([
                {"id": "backend:auth", "projectId": "backend", "chainIds": []},
                {"id": "idbackend:eval", "projectId": "idbackend", "chainIds": []}
            ]),
        );
        cfg.extra.insert(
            "moduleDrafts".into(),
            json!({"idbackend": {"proposalId": "p1"}, "backend": {"proposalId": "p2"}}),
        );
        cfg.extra.insert(
            "businessDomains".into(),
            json!([
                {
                    "id": "domain:eval-only",
                    "name": "综测域",
                    "members": [
                        {"projectId": "idbackend", "moduleId": "idbackend:eval", "scope": "all", "role": "core"}
                    ],
                    "evidence": [{"kind": "module", "id": "idbackend:eval"}]
                },
                {
                    "id": "domain:shared",
                    "name": "共享域",
                    "members": [
                        {"projectId": "backend", "moduleId": "backend:auth", "scope": "all", "role": "core"},
                        {"projectId": "idbackend", "moduleId": "idbackend:eval", "scope": "all", "role": "support"}
                    ],
                    "evidence": [
                        {"kind": "module", "id": "backend:auth"},
                        {"kind": "module", "id": "idbackend:eval"}
                    ]
                },
                {
                    "id": "domain:support-only-left",
                    "name": "仅剩支撑成员",
                    "members": [
                        {"projectId": "idbackend", "moduleId": "idbackend:eval", "scope": "all", "role": "core"},
                        {"projectId": "backend", "moduleId": "backend:auth", "scope": "all", "role": "support"}
                    ]
                }
            ]),
        );
        cfg.extra.insert(
            "businessDomainDraft".into(),
            json!({
                "proposalId": "d1",
                "domains": [{
                    "id": "domain:draft",
                    "members": [{"projectId": "idbackend", "moduleId": "idbackend:eval", "scope": "all", "role": "core"}]
                }]
            }),
        );

        assert!(prune_workspace_config(&mut cfg));
        assert_eq!(cfg.extra["modules"].as_array().unwrap().len(), 1);
        assert!(cfg.extra["moduleDrafts"].get("idbackend").is_none());
        assert!(cfg.extra["moduleDrafts"].get("backend").is_some());
        assert!(cfg.extra.get("businessDomainDraft").is_none());

        let domains = cfg.extra["businessDomains"].as_array().unwrap();
        assert_eq!(domains.len(), 1);
        assert_eq!(domains[0]["id"], "domain:shared");
        assert_eq!(domains[0]["dirty"], true);
        assert_eq!(domains[0]["members"].as_array().unwrap().len(), 1);
        assert_eq!(domains[0]["evidence"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn summarize_detects_auto_inherited_and_unassigned_l5_modules() {
        let mut cfg = WorkspaceConfig {
            name: "ws".into(),
            projects: vec![proj("backend")],
            extra: Default::default(),
        };
        cfg.extra.insert(
            "modules".into(),
            json!([
                {
                    "id": "backend:stock",
                    "projectId": "backend",
                    "name": "股票行情",
                    "status": "confirmed",
                    "chainIds": [{"chainId": "fc:backend:kline#list", "name": "查询K线", "belong": "primary"}]
                }
            ]),
        );
        let mut facts = json!({
            "units": [
                {"id": "backend:kline", "projectId": "backend", "symbol": "KlineService", "kind": "class", "file": "KlineService.java", "role": {"category": "component", "layer": "function", "roleSource": "annotation"}}
            ],
            "chains": [
                {"id": "c1", "projectId": "backend", "stack": "java", "layers": [{"unitId": "backend:kline", "layer": "function", "method": {"name": "list"}}]},
                {"id": "c2", "projectId": "backend", "stack": "java", "layers": [{"unitId": "backend:kline", "layer": "function", "method": {"name": "summary"}}]}
            ],
            "links": [],
            "entries": []
        });
        crate::workflows::derive_views(&mut facts, &cfg);
        let state = summarize(&facts, &cfg, &Reviews::default(), None);
        assert_eq!(state["summary"]["l1Pending"], 0);
        assert_eq!(state["summary"]["l3Pending"], 0);
        assert_eq!(state["summary"]["l3AutoInherited"], 1);
        assert_eq!(state["summary"]["l5Pending"], 1);
        assert_eq!(state["recommendedAction"], "domain_incremental");
    }
}
