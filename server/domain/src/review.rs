use crate::analysis::Role;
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
        serde_json::from_value::<Role>(self.role.clone()).is_ok()
            && (self.role["category"] == "component" || self.role.get("layer").is_none())
            && (0.0..=1.0).contains(&self.confidence)
            && !self.step.trim().is_empty()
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

// 与旧工作区一致，按 UTF-16 码元计算结构指纹。
pub fn fingerprint(unit: &Value) -> String {
    let mut parts = vec![
        unit["id"].as_str().unwrap_or_default().to_owned(),
        unit["kind"].as_str().unwrap_or_default().to_owned(),
    ];
    for values in [
        &unit["signals"]["annotations"],
        &unit["signals"]["superTypes"],
        &unit["resourceUse"]["ioImports"],
        &unit["methods"],
    ] {
        let mut group: Vec<_> = values
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| match v.as_str() {
                Some(s) => s.to_owned(),
                None => format!(
                    "{}:{}",
                    v["name"].as_str().unwrap_or_default(),
                    v["params"].as_array().map_or(0, Vec::len)
                ),
            })
            .collect();
        group.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        parts.extend(group);
    }
    let hash = parts.join("|").encode_utf16().fold(0x811c9dc5_u32, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(0x01000193)
    });
    format!("fp_{hash:08x}")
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
}
