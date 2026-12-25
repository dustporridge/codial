use crate::model::Role;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub unit_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
}

impl Target {
    pub fn key(&self) -> String {
        json!([self.unit_id, self.method]).to_string()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Author {
    Model,
    Agent,
    Human,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub target: Target,
    pub role: Value,
    pub source: Author,
    pub step: String,
    pub confidence: f64,
    #[serde(default)]
    pub evidence: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Decision {
    pub fn valid(&self) -> bool {
        self.validated_role().is_some()
    }
    pub(crate) fn validated_role(&self) -> Option<Role> {
        let role = Role::deserialize(&self.role).ok()?;
        ((role.layer().is_some() || self.role.get("layer").is_none())
            && (0.0..=1.0).contains(&self.confidence)
            && !self.step.trim().is_empty())
        .then_some(role)
    }
    pub fn replaces(&self, old: &Self) -> bool {
        self.source == Author::Human || old.source != Author::Human
    }
    pub fn stale(&self, fp: &str) -> bool {
        self.fingerprint.as_ref().is_some_and(|stored| stored != fp)
    }
    pub fn effective_role(&self) -> Value {
        let mut role = self.role.clone();
        role["roleSource"] = json!(self.source);
        role
    }
}

#[derive(Default, PartialEq, Clone, Debug)]
pub struct Reviews {
    pub decisions: BTreeMap<String, Decision>,
    pub notes: BTreeMap<String, Value>,
    pub history: Vec<Value>,
    pub revision: i64,
}

pub fn note_key(target: &Value) -> String {
    json!([target["kind"], target["id"]]).to_string()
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

/// A change in declarations, resolved resources or call structure requires review.
/// Source formatting, line numbers, comments, and review overlays must not invalidate the decision.
pub fn fingerprint(unit: &Value) -> String {
    let mut hash = blake3::Hasher::new();
    for key in [
        "id",
        "file",
        "kind",
        "fqn",
        "signals",
        "resourceUse",
        "fields",
        "methods",
        "routes",
        "exitPoints",
        "requests",
        "tables",
    ] {
        let mut value = strip_volatile_fields(&unit[key]);
        if key == "signals" {
            if let Some(map) = value.as_object_mut() {
                map.remove("classification");
            }
        }
        if let Some(entries) = value.as_array() {
            let mut records: Vec<_> = entries.iter().map(Value::to_string).collect();
            records.sort_unstable();
            for record in records {
                hash.update(record.as_bytes());
                hash.update(&[0]);
            }
        } else {
            hash.update(value.to_string().as_bytes());
        }
        hash.update(&[255]);
    }
    format!("fp_{}", &hash.finalize().to_hex()[..32])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_never_replaces_human() {
        let mut item:Decision=serde_json::from_value(json!({"target":{"unitId":"u"},"step":"ui","role":{"category":"data"},"confidence":1,"source":"human"})).unwrap();
        let manual = item.clone();
        assert!(item.valid());
        item.source = Author::Agent;
        assert!(!item.replaces(&manual));
        item.role["layer"] = json!("function");
        assert!(!item.valid());
    }

    #[test]
    fn fingerprint_ignores_line_numbers_and_comments_but_detects_structural_changes() {
        let base = json!({
            "id": "backend:OrderService",
            "file": "src/OrderService.java",
            "kind": "class",
            "methods": [
                {"name": "createOrder", "line": 12, "endLine": 30, "lines": 18, "doc": "旧注释"}
            ],
            "routes": [
                {"path": "/orders", "method": "POST", "line": 11}
            ]
        });
        let moved_and_commented = json!({
            "id": "backend:OrderService",
            "file": "src/OrderService.java",
            "kind": "class",
            "methods": [
                {"name": "createOrder", "line": 25, "endLine": 60, "lines": 35, "doc": "更新后的注释"}
            ],
            "routes": [
                {"path": "/orders", "method": "POST", "line": 24}
            ]
        });
        let new_route = json!({
            "id": "backend:OrderService",
            "file": "src/OrderService.java",
            "kind": "class",
            "methods": [
                {"name": "createOrder", "line": 25, "endLine": 60, "lines": 35, "doc": "更新后的注释"}
            ],
            "routes": [
                {"path": "/orders/v2", "method": "POST", "line": 24}
            ]
        });
        assert_eq!(fingerprint(&base), fingerprint(&moved_and_commented));
        assert_ne!(fingerprint(&base), fingerprint(&new_route));
    }
}
