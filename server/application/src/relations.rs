use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use super::query::items as list;

/// Return the centered class graph; never invent method-to-method edges.
pub fn project(data: &Value, id: &str) -> Option<Value> {
    let units: HashMap<_, _> = list(data, "units")
        .iter()
        .filter_map(|u| Some((u["id"].as_str()?, u)))
        .collect();
    let id = id.strip_prefix("entry:").unwrap_or(id);
    let feature = list(data, "functionalChains")
        .iter()
        .find(|f| f["id"] == id);
    let entry = list(data, "entries").iter().find(|e| e["id"] == id);
    let (uid, method) = if let Some(f) = feature {
        (f["anchorUnitId"].as_str()?, f["anchorMethod"].as_str())
    } else if units.contains_key(id) {
        (id, None)
    } else if let Some(e) = entry {
        (
            e["ownerUnitId"].as_str()?,
            if e["kind"] == "frontend-route" {
                e["path"].as_str()
            } else {
                e["handler"].as_str()
            },
        )
    } else {
        let (uid, m) = id.rsplit_once('#')?;
        (uid, m.split('@').next())
    };
    let center = units.get(uid)?;
    let mut selected = HashSet::from([uid]);
    let mut related = Vec::new();
    let mut resolved = HashMap::new();
    let mut entries = Vec::new();
    if let Some(m) = method {
        resolved.insert(uid, m);
    }
    for chain in list(data, "chains") {
        if entry.is_some() && chain["entryId"] != id {
            continue;
        }
        let layers = list(chain, "layers");
        if let Some(fc) = feature {
            if !list(fc, "sourceChainIds").contains(&chain["id"]) {
                continue;
            }
        }
        let Some(layer) = layers.iter().find(|l| l["unitId"] == uid) else {
            continue;
        };
        if let Some(m) = method {
            let expected = format!("{uid}#{m}");
            let matches = layer["method"]["name"] == m
                || list(layer, "additionalMethods").iter().any(|key| key == m)
                || (chain["trigger"]["ownerUnitId"] == uid
                    && (chain["trigger"]["handler"] == m || chain["trigger"]["path"] == m))
                || list(chain, "methodEdges")
                    .iter()
                    .any(|e| e["from"] == expected || e["to"] == expected);
            if !matches {
                continue;
            }
        }
        entries.push(&chain["trigger"]);
        for l in layers {
            if let (Some(id), Some(m)) = (l["unitId"].as_str(), l["method"]["name"].as_str()) {
                resolved.entry(id).or_insert(m);
            }
        }
        related.push(json!({"id":chain["id"],"label":chain["label"],"entryId":chain["entryId"]}));
        selected.extend(layers.iter().filter_map(|l| l["unitId"].as_str()));
        selected.extend(
            list(chain, "supportUnitIds")
                .iter()
                .filter_map(Value::as_str),
        );
    }
    let links = list(data, "links");
    let mut up = HashSet::new();
    let scoped = (method.is_some() || entry.is_some() || feature.is_some()) && !related.is_empty();
    let selected_chain = selected.clone();
    let visible = |other: &str| {
        !scoped
            || units.get(other).is_some_and(|u| {
                u["role"]["category"] != "component"
                    && !(u["stack"] == "vue"
                        && matches!(u["kind"].as_str(), Some("component" | "composable" | "layout")))
            })
            || selected_chain.contains(other)
    };
    for link in links {
        if link["from"] == uid {
            if let Some(other) = link["to"].as_str().filter(|v| visible(v)) {
                selected.insert(other);
            }
        } else if link["to"] == uid {
            if let Some(other) = link["from"].as_str().filter(|v| visible(v)) {
                selected.insert(other);
                up.insert(other);
            }
        }
    }
    let node = |u: &Value| {
        let unit = u["id"].as_str().unwrap_or_default();
        let methods:Vec<_> = list(u,"methods").iter().enumerate().map(|(order,m)|{
            let name = crate::query::method_key(m);
            let arity = list(m,"params").len();
            json!({"id":format!("{unit}#{name}@{arity}"),"unitId":unit,"name":name,"order":order,
                "active":resolved.get(unit).copied()==Some(name),"helper":m["helper"]})
        }).collect();
        let label = u["symbol"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| u["fqn"].as_str())
            .unwrap_or_default();
        let mut role = u["role"].clone();
        if let Some(m) = resolved.get(unit) {
            let decision = &u["methodRoles"][*m];
            if decision["layer"].is_string() {
                role = json!({"category":"component","layer":decision["layer"],"roleSource":decision["roleSource"]});
            }
        }
        let mut n = json!({"id":unit,"kind":"unit","label":label,"fqn":u["fqn"],"file":u["file"],
            "role":role,"layer":role["layer"],"depth":if unit==uid {0} else {1},
            "fields":list(u,"fields"),"siblings":methods});
        if let Some(active) = list(&n, "siblings")
            .iter()
            .find(|m| m["active"] == true)
            .cloned()
        {
            n["method"] = active;
        }
        if unit != uid {
            n["direction"] = json!(if up.contains(unit) { "up" } else { "down" });
        }
        n
    };
    let nodes: Vec<_> = list(data, "units")
        .iter()
        .filter(|u| u["id"].as_str().is_some_and(|v| selected.contains(v)))
        .map(node)
        .collect();
    let edges:Vec<_> = links.iter().filter_map(|l|{
        let (a,b) = (l["from"].as_str()?,l["to"].as_str()?);
        if !selected.contains(a) || !selected.contains(b) || !units.contains_key(a) || !units.contains_key(b) {return None;}
        Some(json!({"from":a,"to":b,"kind":l["kind"],"via":l["via"],"direction":if b==uid {"in"} else {"out"}}))
    }).collect();
    Some(
        json!({"center":node(center),"nodes":nodes,"edges":edges,"groups":[],"entries":entries,"tables":[],"relatedChains":related}),
    )
}
