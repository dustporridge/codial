pub mod scan;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::UNIX_EPOCH;

pub fn match_routes(params: &Value) -> Option<Value> {
    // The application has normalized paths. Preserve ambiguity and input order.
    let mut index: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, endpoint) in params["endpoints"].as_array()?.iter().enumerate() {
        index.entry(endpoint.as_str()?).or_default().push(i);
    }
    let mut pairs = Vec::new();
    for (i, key) in params["requests"].as_array()?.iter().enumerate() {
        if let Some(hits) = index.get(key.as_str()?) {
            for &j in hits {
                pairs.push([i, j]);
            }
        }
    }
    Some(json!(pairs))
}

pub fn fingerprints(params: &Value) -> Option<Value> {
    let mut output = Vec::new();
    for file in params["files"].as_array()? {
        let path = file.as_str()?;
        // Files can disappear between enumeration and stat.
        let stamp = std::fs::metadata(path).ok().and_then(|meta| {
            let elapsed = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(format!("{}:{}", elapsed.as_millis(), meta.len()))
        });
        output.push(stamp);
    }
    Some(json!(output))
}
