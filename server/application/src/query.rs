use serde_json::Value;
use std::collections::HashMap;

pub type Filters = HashMap<String, String>;
pub const BOUNDARY_FILTERS: &[&str] = &[
    "projectId",
    "targetProjectId",
    "entryId",
    "unitId",
    "method",
    "chainId",
    "sourceMethodId",
    "exitId",
    "kind",
    "status",
    "offset",
    "limit",
];

pub fn items<'a>(facts: &'a Value, key: &str) -> &'a [Value] {
    facts[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

pub fn method_key(method: &Value) -> &str {
    method["key"]
        .as_str()
        .or_else(|| method["name"].as_str())
        .unwrap_or_default()
}

pub fn filter(facts: &Value, key: &str, filters: &Filters) -> Vec<Value> {
    matching(facts, key, filters).cloned().collect()
}

pub fn matching<'a>(
    facts: &'a Value,
    key: &str,
    filters: &'a Filters,
) -> impl Iterator<Item = &'a Value> {
    items(facts, key).iter().filter(move |row| {
        filters.iter().all(|(k, v)| {
            let expected = Some(v.as_str());
            match k.as_str() {
                "project" => row["projectId"].as_str() == expected,
                "dbId" => row["db"].as_str() == expected,
                "key" => row["key"].as_str() == expected,
                "projectId" | "kind" | "stack" | "moduleId" => row[k.as_str()].as_str() == expected,
                "chainId" => row["id"].as_str() == expected,
                "unitId" => row["from"].as_str() == expected || row["to"].as_str() == expected,
                "layer" | "category" => row["role"][k.as_str()].as_str() == expected,
                _ => true,
            }
        })
    })
}
