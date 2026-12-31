//! L1 decisions are per target, but a review page has one row per unit.
use super::{fingerprint::Evidence, text};
use crate::model::{
    records::{items,method_key},
    review::{Author, Decision, Reviews},
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub fn feedback_units(feedback: Option<&Value>) -> HashSet<String> {
    feedback
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|f| f["status"] != "resolved" && f["toLayer"] == "L1")
        .flat_map(|f| items(f, "targets").iter().filter(|t| t["resolved"] != true))
        .filter(|t| t["kind"] == "unit")
        .filter_map(|t| t["id"].as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn excluded_reason(unit: &Value) -> Option<&'static str> {
    match unit["signals"]["scope"].as_str() {
        Some("test") => Some("test-code"),
        Some("generated") => Some("generated-code"),
        _ if unit["signals"]["contract"] == true
            && (unit["role"]["category"] == "unclassified"
                || (unit["stack"] == "java"
                    && unit["declarationKind"] == "interface"
                    && unit["role"]["roleSource"] == "guess"
                    && unit["signals"]["classification"]["conflict"] != true)) =>
        {
            Some("abstract-contract")
        }
        _ => None,
    }
}

pub(crate) struct UnitIndex<'a> {
    pub(crate) evidence: Evidence<'a>,
    decisions: HashMap<&'a str, Vec<&'a Decision>>,
    feedback: &'a HashSet<String>,
}

#[derive(Default)]
pub(crate) struct UnitChange<'a> {
    pub agent: Option<&'static str>,
    pub human: Option<&'static str>,
    pub excluded: Option<&'static str>,
    pub locked: bool,
    pub locked_methods: Vec<&'a str>,
    pub stale_methods: Vec<&'a str>,
    pub orphan_decisions: usize,
    pub stale_decisions: usize,
    pub reused: usize,
    pub inherited: usize,
}

// One primary reason per audience keeps pagination, pending counts and filters consistent.
pub const REVIEW_REASONS: &[&str] = &[
    "upstream-feedback",
    "stale-override",
    "rule-conflict",
    "unclassified",
    "low-confidence",
    "conflicted-methods",
    "test-code",
    "generated-code",
    "abstract-contract",
    "orphan-decision",
    "confirmed",
];

pub(crate) fn priority(reason: &str) -> usize {
    REVIEW_REASONS
        .iter()
        .position(|&r| r == reason)
        .unwrap_or(REVIEW_REASONS.len())
}

impl UnitChange<'_> {
    fn flag(&mut self, human: bool, reason: &'static str) {
        let slot = if human {
            &mut self.human
        } else {
            &mut self.agent
        };
        if slot.is_none_or(|old| priority(reason) < priority(old)) {
            *slot = Some(reason);
        }
    }

    pub fn reason(&self, mode: &str, filter: Option<&str>) -> Option<&'static str> {
        let issue = match mode {
            "human" => self.human,
            "interactive" | "all" => self
                .agent
                .into_iter()
                .chain(self.human)
                .min_by_key(|r| priority(r)),
            _ => self.agent,
        };
        issue
            .or_else(|| {
                if mode == "all" {
                    Some(self.excluded.unwrap_or("confirmed"))
                } else if filter.is_some() && mode != "human" {
                    self.excluded
                } else {
                    None
                }
            })
            .filter(|&r| filter.is_none_or(|f| f == r))
    }
}

impl<'a> UnitIndex<'a> {
    pub fn new(data: &'a Value, store: &'a Reviews, feedback: &'a HashSet<String>) -> Self {
        let mut decisions = HashMap::<_, Vec<_>>::new();
        for d in store.decisions.values() {
            decisions
                .entry(d.target.unit_id.as_str())
                .or_default()
                .push(d);
        }
        Self {
            evidence: Evidence::new(data),
            decisions,
            feedback,
        }
    }

    pub fn evaluate(&self, u: &Value) -> UnitChange<'a> {
        let id = text(u, "id");
        let mut result = UnitChange {
            excluded: excluded_reason(u),
            ..Default::default()
        };
        // Only units with a saved decision need an expensive structural fingerprint.
        if let Some(list) = self.decisions.get(id) {
            for d in list {
                let human = d.source == Author::Human;
                if let Some(key) = d.target.method.as_deref() {
                    if items(u,"methods").iter().filter(|m| method_key(m) == key).count() != 1 {
                        result.orphan_decisions += 1;
                        if human { result.flag(true, "orphan-decision"); }
                        continue;
                    }
                }
                if human {
                    match d.target.method.as_deref() {
                        Some(key) => result.locked_methods.push(key),
                        None => result.locked = true,
                    }
                }
                if self.evidence.stale(d) {
                    result.stale_decisions += 1;
                    if let Some(key) = d.target.method.as_deref() {
                        result.stale_methods.push(key);
                    }
                    result.flag(human, "stale-override");
                } else if d.extra.contains_key("inheritedFrom") {
                    result.inherited += 1;
                } else {
                    result.reused += 1;
                }
            }
        }
        if self.feedback.contains(id) {
            result.flag(result.locked, "upstream-feedback");
        }
        if result.excluded.is_some() {
            return result;
        }
        if u["role"]["category"] == "unclassified" {
            let reason = if u["signals"]["classification"]["conflict"] == true {
                "rule-conflict"
            } else {
                "unclassified"
            };
            result.flag(result.locked, reason);
        } else if (u["signals"]["component"]["review"] == true
            && u["role"]["roleSource"] == "graph")
            || matches!(
                u["role"]["roleSource"].as_str(),
                Some("name" | "guess" | "framework-hint")
            )
            || (u["kind"] == "support"
                && !matches!(u["role"]["roleSource"].as_str(), Some("agent" | "human"))
                && u["signals"]["classification"]["matches"]
                    .as_array()
                    .is_some_and(|ms| {
                        ms.iter().any(|m| {
                            m["selected"] == true && m["ruleId"] == "typescript.utility"
                        })
                    }))
        {
            result.flag(result.locked, "low-confidence");
        }
        if let Some(methods) = u["methodRoles"].as_object() {
            for (key, role) in methods {
                if role["state"] == "conflicted" {
                    result.flag(
                        result.locked_methods.contains(&key.as_str()),
                        "conflicted-methods",
                    );
                }
            }
        }
        result
    }
}
