use codial_engine::model::{Analysis, CodeUnit, ProfileSelection, Role};
use codial_foundation::{ProjectId, Revision};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

#[derive(Debug, Clone)]
pub struct ProjectScanRequest {
    pub project_id: ProjectId,
    pub absolute_path: PathBuf,
    pub stacks: Vec<String>,
    pub profiles: ProfileSelection,
    pub selected_stacks: Vec<String>,
    pub source_identity: String,
}

#[derive(Debug)]
pub struct ProjectScanResult {
    pub project_id: ProjectId,
    pub analysis: Analysis,
    pub signature: String,
    pub revision: Revision,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewTarget {
    pub unit_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
}

impl ReviewTarget {
    pub fn key(&self) -> String {
        json!([self.unit_id, self.method]).to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewAuthor {
    Agent,
    Human,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDecision {
    pub id: String,
    pub target: ReviewTarget,
    pub role: Role,
    pub author: ReviewAuthor,
    pub reason: String,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Value>,
    pub fingerprint: String,
    pub decided_at: String,
}

impl ReviewDecision {
    pub fn can_replace(&self, existing: &Self) -> bool {
        self.author == ReviewAuthor::Human || existing.author != ReviewAuthor::Human
    }

    pub fn is_stale(&self, current_fp: &str) -> bool {
        self.fingerprint != current_fp
    }
}

#[derive(Debug, Clone)]
pub struct ReviewSubmission {
    pub target: ReviewTarget,
    pub role: Role,
    pub author: ReviewAuthor,
    pub reason: String,
    pub confidence: f64,
    pub evidence: Vec<Value>,
    pub expected_fingerprint: String,
    pub expected_revision: Revision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewReason {
    StaleDecision,
    RuleConflict,
    Unclassified,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveUnit {
    pub unit: CodeUnit,
    pub effective_role: Role,
    pub role_source: String,
    pub locked_by_human: bool,
    pub stale_decision: bool,
    pub fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<ReviewDecision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewQueueItem {
    pub unit_id: String,
    pub project_id: ProjectId,
    pub file: String,
    pub symbol: String,
    pub reason: ReviewReason,
    pub current_role: Role,
    pub fingerprint: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveView {
    pub revision: Revision,
    pub units: Vec<EffectiveUnit>,
    pub review_queue: Vec<ReviewQueueItem>,
}

fn strip_volatile_fields(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut clean = serde_json::Map::new();
            for (k, val) in map {
                if matches!(
                    k.as_str(),
                    "line"
                        | "endLine"
                        | "startLine"
                        | "column"
                        | "lines"
                        | "doc"
                        | "docSummary"
                        | "comment"
                        | "snippet"
                        | "span"
                        | "classification"
                        | "sourceHash"
                ) {
                    continue;
                }
                clean.insert(k.clone(), strip_volatile_fields(val));
            }
            Value::Object(clean)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(strip_volatile_fields).collect()),
        other => other.clone(),
    }
}

/// Structural fingerprint of a JSON `CodeUnit`, stable across line/comment/trace-only changes.
pub fn value_fingerprint(unit: &Value) -> String {
    let clean = strip_volatile_fields(unit);
    blake3::hash(clean.to_string().as_bytes())
        .to_hex()
        .to_string()
}

/// Structural fingerprint of a `CodeUnit`, stable across line/comment/trace-only changes.
pub fn unit_fingerprint(unit: &CodeUnit) -> String {
    let raw = serde_json::to_value(unit).unwrap_or(Value::Null);
    value_fingerprint(&raw)
}

/// Applies non-destructive review decisions over raw static analysis units.
/// Static facts on `unit` are never mutated; effective role is computed in `EffectiveUnit`.
pub fn build_effective_view(
    revision: Revision,
    analyses: &[Analysis],
    decisions: &BTreeMap<String, ReviewDecision>,
) -> EffectiveView {
    let mut units = Vec::new();
    let mut queue = Vec::new();

    // Index unit-level decisions by unit_id
    let by_unit: HashMap<&str, &ReviewDecision> = decisions
        .values()
        .filter(|d| d.target.method.is_none())
        .map(|d| (d.target.unit_id.as_str(), d))
        .collect();

    for analysis in analyses {
        for u in &analysis.units {
            let fp = unit_fingerprint(u);
            let decision = by_unit.get(u.id.as_str()).copied().cloned();
            let (effective_role, role_source, locked_by_human, stale_decision) = match &decision {
                Some(d) if !d.is_stale(&fp) => (
                    d.role,
                    match d.author {
                        ReviewAuthor::Human => "human".to_owned(),
                        ReviewAuthor::Agent => "agent".to_owned(),
                    },
                    d.author == ReviewAuthor::Human,
                    false,
                ),
                Some(d) => (
                    u.role,
                    u.role_source().to_owned(),
                    d.author == ReviewAuthor::Human,
                    true,
                ),
                None => (u.role, u.role_source().to_owned(), false, false),
            };

            let has_conflict = u
                .signals
                .classification
                .as_ref()
                .is_some_and(|c| c.conflict);

            let queue_reason = if stale_decision {
                Some(ReviewReason::StaleDecision)
            } else if locked_by_human || decision.is_some() {
                None
            } else if has_conflict {
                Some(ReviewReason::RuleConflict)
            } else if effective_role == Role::Unclassified {
                Some(ReviewReason::Unclassified)
            } else {
                None
            };

            if let Some(reason) = queue_reason {
                queue.push(ReviewQueueItem {
                    unit_id: u.id.clone(),
                    project_id: u.project_id.clone(),
                    file: u.file.clone(),
                    symbol: u.symbol.clone(),
                    reason,
                    current_role: effective_role,
                    fingerprint: fp.clone(),
                });
            }

            units.push(EffectiveUnit {
                unit: u.clone(),
                effective_role,
                role_source,
                locked_by_human,
                stale_decision,
                fingerprint: fp,
                decision,
            });
        }
    }

    EffectiveView {
        revision,
        units,
        review_queue: queue,
    }
}
