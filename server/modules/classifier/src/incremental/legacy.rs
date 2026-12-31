//! Bootstrap pre-fingerprint plans once from the last persisted facts.
//! Keep this metadata in the scan transaction until the plan is next saved.
use super::{chains, text};
use crate::model::records::items;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
type Extra = BTreeMap<String, Value>;

pub fn needed(extra: &Extra) -> bool {
    extra
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|m| items(m, "chainIds"))
        .any(|l| !l["boundaryFp"].is_string())
}

pub fn capture(old: &Value, extra: &Extra) -> Value {
    let mut stamps = json!({});
    let fcs: HashMap<_, _> = items(old, "functionalChains")
        .iter()
        .map(|c| (text(c, "id"), c))
        .collect();
    for m in extra
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for l in items(m, "chainIds") {
            let id = text(l, "chainId");
            if let Some(fc) = fcs.get(id).filter(|_| !l["boundaryFp"].is_string()) {
                chains::stamp(&mut stamps["modules"][text(m, "id")][id], fc);
            }
        }
    }
    stamps
}

pub fn restore(stamps: &Value, extra: &mut Extra) {
    for m in extra
        .get_mut("modules")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let links = &stamps["modules"][text(m, "id")];
        for l in m["chainIds"].as_array_mut().into_iter().flatten() {
            if !l["boundaryFp"].is_string() {
                let snapshot = &links[text(l, "chainId")];
                chains::stamp(l, snapshot);
            }
        }
    }
}
