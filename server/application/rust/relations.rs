use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use super::query::items as list;

/// Return the centered class graph; never invent method-to-method edges.
pub fn project(data: &Value, id: &str) -> Option<Value> {
    let units: HashMap<_, _> = list(data, "units")
        .iter()
        .filter_map(|u| Some((u["id"].as_str()?, u)))
        .collect();
    let (uid, method) = if units.contains_key(id) {
        (id, None)
    } else if let Some(e) = list(data, "entries").iter().find(|e| e["id"] == id) {
        (e["ownerUnitId"].as_str()?, e["handler"].as_str())
    } else {
        let (uid, m) = id.rsplit_once('#')?;
        (uid, m.split('@').next())
    };
    let center = units.get(uid)?;
    let mut selected = HashSet::from([uid]);
    let mut related = Vec::new();
    for chain in list(data, "chains") {
        let layers = list(chain, "layers");
        if !layers.iter().any(|l| l["unitId"] == uid) {
            continue;
        }
        if method.is_some()
            && chain["trigger"]["ownerUnitId"] == uid
            && chain["trigger"]["handler"].as_str() != method
        {
            continue;
        }
        related.push(json!({"id":chain["id"],"label":chain["label"],"entryId":chain["entryId"]}));
        selected.extend(layers.iter().filter_map(|l| l["unitId"].as_str()));
    }
    let links = list(data, "links");
    let mut up = HashSet::new();
    for link in links {
        if link["from"] == uid {
            if let Some(other) = link["to"].as_str() {
                selected.insert(other);
            }
        } else if link["to"] == uid {
            if let Some(other) = link["from"].as_str() {
                selected.insert(other);
                up.insert(other);
            }
        }
    }
    let node = |u: &Value| {
        let unit = u["id"].as_str().unwrap_or_default();
        let methods:Vec<_> = list(u,"methods").iter().enumerate().map(|(order,m)|{
            let name = m["name"].as_str().unwrap_or_default();
            let arity = list(m,"params").len();
            json!({"id":format!("{unit}#{name}@{arity}"),"unitId":unit,"name":name,"order":order,
                "active":unit==uid && method==Some(name),"helper":m["helper"]})
        }).collect();
        let mut n = json!({"id":unit,"kind":"unit","label":u["fqn"],"file":u["file"],
            "role":u["role"],"layer":u["role"]["layer"],"depth":if unit==uid {0} else {1},
            "fields":list(u,"fields"),"siblings":methods});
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
        json!({"center":node(center),"nodes":nodes,"edges":edges,"groups":[],"entries":[],"tables":[],"relatedChains":related}),
    )
}
