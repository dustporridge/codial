//! Read-only evaluation of a projected snapshot. This layer never writes reviews or plans.
pub mod chains;
pub mod domains;
pub mod fingerprint;
pub mod identity;
pub mod legacy;
pub(crate) mod planning;
pub(crate) mod units;

use crate::model::{
    records::items,
    review::{Author, Reviews},
};
use planning::{assignment, owners, Assignment};
pub use planning::{DomainChanges, ModuleChanges};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use units::UnitIndex;
pub use units::{feedback_units, REVIEW_REASONS};

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChanges {
    pub total_units: usize,
    pub unclassified: usize,
    pub low_confidence: usize,
    pub stale_decisions: usize,
    pub reused_decisions: usize,
    pub inherited_decisions: usize,
    pub orphan_decisions: usize,
    pub pending: usize,
    pub reason_counts: BTreeMap<&'static str, usize>,
    pub human_pending: usize,
    pub human_reason_counts: BTreeMap<&'static str, usize>,
}

#[derive(Default)]
pub struct ProjectChanges {
    pub l1: ReviewChanges,
    pub l3: ModuleChanges,
    pub responsibility_reviews: Vec<Value>,
    pub unassigned_modules: usize,
}

pub struct ChangeSet<'a> {
    pub projects: BTreeMap<&'a str, ProjectChanges>,
    pub l5: DomainChanges<'a>,
}

impl<'a> ChangeSet<'a> {
    pub fn evaluate(
        facts: &Value,
        graph: &'a Value,
        reviews: &Reviews,
        extra: &BTreeMap<String, Value>,
        project: Option<&str>,
    ) -> Self {
        let mut projects: BTreeMap<_, _> = items(graph, "projects")
            .iter()
            .filter_map(|p| p["id"].as_str())
            .filter(|&pid| project.is_none_or(|p| p == pid))
            .map(|pid| (pid, ProjectChanges::default()))
            .collect();
        let feedback = feedback_units(facts.get("layerFeedback").or_else(||extra.get("layerFeedback")));
        let index = UnitIndex::new(facts, reviews, &feedback);
        let mut live_units = HashSet::new();
        for unit in items(facts, "units") {
            let Some(id) = unit["id"].as_str() else {
                continue;
            };
            let Some(p) = projects.get_mut(text(unit, "projectId")) else {
                continue;
            };
            live_units.insert(id);
            let change = index.evaluate(unit);
            let summary = &mut p.l1;
            summary.total_units += 1;
            summary.orphan_decisions += change.orphan_decisions;
            summary.stale_decisions += change.stale_decisions;
            summary.reused_decisions += change.reused;
            summary.inherited_decisions += change.inherited;
            if let Some(reason) = change.agent {
                *summary.reason_counts.entry(reason).or_default() += 1;
                summary.pending += 1;
            }
            if let Some(reason) = change.human {
                *summary.human_reason_counts.entry(reason).or_default() += 1;
                summary.human_pending += 1;
            }
        }
        for p in projects.values_mut() {
            let count = |reason| p.l1.reason_counts.get(reason).copied().unwrap_or_default();
            p.l1.unclassified = count("unclassified");
            p.l1.low_confidence = count("low-confidence");
        }
        // A missing target cannot be submitted to classify_units. Keep its original
        // decision available for reconciliation rather than silently deleting it.
        for d in reviews.decisions.values() {
            let id = d.target.unit_id.as_str();
            if live_units.contains(id) {
                continue;
            }
            if let Some(p) = id
                .split_once(':')
                .and_then(|(pid, _)| projects.get_mut(pid))
            {
                p.l1.orphan_decisions += 1;
                if d.source == Author::Human {
                    p.l1.human_pending += 1;
                    *p.l1
                        .human_reason_counts
                        .entry("orphan-decision")
                        .or_default() += 1;
                }
            }
        }
        let owners = owners(facts);
        let mut live_chains = HashSet::new();
        for fc in items(facts, "functionalChains") {
            let pid = text(fc, "projectId");
            let Some(p) = projects.get_mut(pid) else {
                continue;
            };
            let key = (pid, text(fc, "id"));
            if !live_chains.insert(key) {
                continue;
            }
            for (mid, detail) in fc["methodResponsibilities"].as_object().into_iter().flatten() {
                if detail["staleReview"] == true {
                    p.responsibility_reviews.push(serde_json::json!({"chainId":key.1,"methodId":mid,"locked":detail["reviewLocked"] == true}));
                }
            }
            p.l3.total_chains += 1;
            match assignment(owners.get(&key), fc) {
                Assignment::Unassigned => {
                    p.l3.unassigned_chains += 1;
                    p.l3.pending += 1;
                }
                Assignment::Inherited => p.l3.auto_inherited_chains += 1,
                Assignment::Drifted => {
                    p.l3.confirmed_chains += 1;
                    p.l3.drifted_chains += 1;
                }
                Assignment::Changed { locked } => {
                    p.l3.changed_chains += 1;
                    if locked {
                        p.l3.human_pending += 1;
                    } else {
                        p.l3.pending += 1;
                    }
                }
                Assignment::Confirmed => p.l3.confirmed_chains += 1,
            }
        }
        for module in items(&facts["domains"], "domains") {
            let Some(p) = projects.get_mut(text(module, "projectId")) else {
                continue;
            };
            if text(module, "id").starts_with("auto:") {
                p.l3.auto_modules += 1;
            } else {
                p.l3.confirmed_modules += 1;
            }
        }
        for module in extra
            .get("modules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let pid = text(module, "projectId");
            let Some(p) = projects.get_mut(pid) else {
                continue;
            };
            for link in items(module, "chainIds") {
                let id = text(link, "chainId");
                if !id.is_empty() && !live_chains.contains(&(pid, id)) {
                    p.l3.stale_module_chains += 1;
                    if module["confirmedBy"] != "agent" || module["locked"] == true {
                        p.l3.human_pending += 1;
                    } else {
                        p.l3.cleanup_pending += 1;
                    }
                }
            }
        }
        let l5 = DomainChanges::evaluate(graph, project);
        for module in &l5.unassigned {
            if let Some(p) = projects.get_mut(text(module, "projectId")) {
                p.unassigned_modules += 1;
            }
        }
        Self { projects, l5 }
    }
}
