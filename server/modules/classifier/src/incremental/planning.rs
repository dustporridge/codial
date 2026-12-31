//! Projected ownership and domain checks shared by status and planning contexts.
use super::text;
use crate::model::records::items;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(crate) type Owners<'a> = HashMap<(&'a str, &'a str), (&'a Value, &'a Value)>;

pub(crate) fn owners(facts: &Value) -> Owners<'_> {
    let mut out = Owners::new();
    for module in items(&facts["domains"], "domains") {
        for link in items(module, "chainIds") {
            if link["belong"] != "secondary" {
                out.entry((text(module, "projectId"), text(link, "chainId")))
                    .or_insert((module, link));
            }
        }
    }
    out
}

pub(crate) enum Assignment {
    Unassigned,
    Inherited,
    Confirmed,
    Drifted,
    Changed { locked: bool },
}

pub(crate) fn assignment(owner: Option<&(&Value, &Value)>, chain: &Value) -> Assignment {
    match owner {
        None => Assignment::Unassigned,
        Some((m, _)) if text(m, "id").starts_with("auto:") => Assignment::Unassigned,
        Some((m, link))
            if link["boundaryFp"].is_string() && link["boundaryFp"] != chain["boundaryFp"] =>
        {
            Assignment::Changed {
                locked: m["confirmedBy"] != "agent" || m["locked"] == true,
            }
        }
        Some((_, link)) if link["inherited"] == true || link["inheritedFrom"].is_string() => {
            Assignment::Inherited
        }
        Some((_, link))
            if link["topologyFp"].is_string() && link["topologyFp"] != chain["topologyFp"] =>
        {
            Assignment::Drifted
        }
        Some(_) => Assignment::Confirmed,
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleChanges {
    pub total_chains: usize,
    pub confirmed_chains: usize,
    pub auto_inherited_chains: usize,
    pub unassigned_chains: usize,
    pub stale_module_chains: usize,
    pub cleanup_pending: usize,
    pub drifted_chains: usize,
    pub changed_chains: usize,
    pub confirmed_modules: usize,
    pub auto_modules: usize,
    pub human_pending: usize,
    pub pending: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainIssue<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub dirty: bool,
    pub missing_members: usize,
    pub reasons: &'a [Value],
}

#[derive(Default)]
pub struct DomainChanges<'a> {
    pub unassigned: Vec<&'a Value>,
    pub dirty: Vec<DomainIssue<'a>>,
    pub human: Vec<DomainIssue<'a>>,
}

impl<'a> DomainChanges<'a> {
    pub fn evaluate(graph: &'a Value, project: Option<&str>) -> Self {
        let mut changes = Self::default();
        let modules = items(graph, "modules");
        let existing: HashSet<_> = modules.iter().map(|m| text(m, "id")).collect();
        let mut assigned = HashSet::new();
        for domain in items(graph, "businessDomains") {
            let members = items(domain, "members");
            if project.is_some_and(|p| !members.iter().any(|m| m["projectId"] == p)) {
                continue;
            }
            let mut missing = 0;
            for member in members {
                let id = text(member, "moduleId");
                assigned.insert(id);
                if !existing.contains(id) {
                    missing += 1;
                }
            }
            let reasons = items(&graph["domainChanges"], text(domain, "id"));
            if domain["dirty"] == true || missing > 0 || !reasons.is_empty() {
                // Same ownership rule as domain patch/propose, including legacy manual domains.
                let issues = if domain["confirmedBy"] == "agent" {
                    &mut changes.dirty
                } else {
                    &mut changes.human
                };
                issues.push(DomainIssue {
                    id: text(domain, "id"),
                    name: text(domain, "name"),
                    dirty: domain["dirty"] == true || !reasons.is_empty(),
                    reasons,
                    missing_members: missing,
                });
            }
        }
        changes.unassigned = modules
            .iter()
            .filter(|m| {
                let id = text(m, "id");
                project.is_none_or(|p| m["projectId"] == p)
                    && !id.starts_with("auto:")
                    && !assigned.contains(id)
            })
            .collect();
        changes
    }
}
