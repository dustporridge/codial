//! Identity across consecutive scans. IDs used by parsers stay locators.
//! Only disappeared -> newly introduced, unique pairs may carry an identity.
use super::{
    fingerprint::{self as fp, Evidence},
    text,
};
use crate::model::{
    records::{items, method_key},
    review::{note_key, Reviews},
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

type Map = BTreeMap<String, String>;

fn full(u: &Value, m: &Value) -> String {
    format!("{}#{}", text(u, "id"), method_key(m))
}

fn shape(u: &Value) -> String {
    let mut copy = u.clone();
    copy["symbol"] = Value::Null;
    let bodies = fp::sorted(
        items(u, "methods")
            .iter()
            .map(|m| json!([method_key(m), fp::calls(m), m["literals"]])),
    );
    fp::digest(
        "identity1",
        &json!([u["projectId"], u["stack"], fp::classify(&copy), bodies]),
    )
}

fn unique<'a>(
    values: impl Iterator<Item = (&'a Value, String)>,
) -> HashMap<String, Option<&'a Value>> {
    let mut result = HashMap::new();
    for (item, key) in values {
        result
            .entry(key)
            .and_modify(|x| *x = None)
            .or_insert(Some(item));
    }
    result
}

fn match_methods(old: &Value, new: &Value, moves: &mut Map) {
    let old_keys: HashSet<_> = items(old, "methods").iter().map(method_key).collect();
    let new_keys: HashSet<_> = items(new, "methods").iter().map(method_key).collect();
    if old["id"] != new["id"] {
        for key in old_keys.intersection(&new_keys) {
            moves.insert(
                format!("{}#{key}", text(old, "id")),
                format!("{}#{key}", text(new, "id")),
            );
        }
    }
    if old_keys.is_subset(&new_keys) || new_keys.is_subset(&old_keys) {
        return;
    }
    fn candidates(u: &Value) -> HashMap<String, Option<&Value>> {
        unique(items(u, "methods").iter().filter_map(|m| {
            let key = method_key(m);
            let route = items(u, "routes").iter().any(|r| r["handler"] == key);
            let io = items(u, "exitPoints").iter().any(|e| e["method"] == key);
            // Empty stubs and conventional getters have no distinguishing evidence.
            if !route && !io && items(m, "calls").is_empty() {
                return None;
            }
            Some((m, fp::method(u, key)?))
        }))
    }
    let from = candidates(old);
    for (key, m) in candidates(new) {
        if let (Some(Some(a)), Some(b)) = (from.get(&key), m) {
            if !new_keys.contains(method_key(a)) && !old_keys.contains(method_key(b)) {
                moves.insert(full(old, a), full(new, b));
            }
        }
    }
}

fn matching(old: &Value, new: &Value) -> Map {
    let mut moves = Map::new();
    if items(old, "units").is_empty() || items(new, "units").is_empty() {
        return moves;
    }
    let before: HashMap<_, _> = items(old, "units")
        .iter()
        .map(|u| (text(u, "id"), u))
        .collect();
    let after: HashMap<_, _> = items(new, "units")
        .iter()
        .map(|u| (text(u, "id"), u))
        .collect();
    let lost = before
        .iter()
        .filter(|(id, _)| !after.contains_key(**id))
        .map(|(_, u)| *u);
    let added = after
        .iter()
        .filter(|(id, _)| !before.contains_key(**id))
        .map(|(_, u)| *u);
    let candidates = unique(lost.map(|u| (u, shape(u))));
    if !candidates.is_empty() {
        for (key, unit) in unique(added.map(|u| (u, shape(u)))) {
            let (Some(Some(a)), Some(b)) = (candidates.get(&key), unit) else {
                continue;
            };
            let same_source = a["sourceHash"].is_string() && a["sourceHash"] == b["sourceHash"];
            let strong = !items(a, "routes").is_empty()
                || !items(a, "exitPoints").is_empty()
                || items(a, "methods")
                    .iter()
                    .any(|m| !items(m, "calls").is_empty())
                || (!items(a, "fields").is_empty() && !items(a, "methods").is_empty());
            if !(same_source && a["symbol"] == b["symbol"]
                || strong
                    && (a["file"] == b["file"]
                        || a["symbol"] == b["symbol"]
                        || !items(a, "routes").is_empty()))
            {
                continue;
            }
            moves.insert(text(a, "id").to_owned(), text(b, "id").to_owned());
            match_methods(a, b, &mut moves);
        }
    }
    for (id, b) in &after {
        if let Some(a) = before
            .get(id)
            .filter(|a| a["sourceHash"].is_null() || a["sourceHash"] != b["sourceHash"])
        {
            match_methods(a, b, &mut moves);
        }
    }
    moves
}

fn remap(v: &mut Value, map: &Map) {
    if let Some(id) = v.as_str().and_then(|s| map.get(s)) {
        *v = json!(id);
    }
}
fn evidence(row: &mut Value, map: &Map) {
    for e in row
        .get_mut("evidence")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if matches!(text(e, "kind"), "unit" | "method" | "feature" | "chain") {
            remap(&mut e["id"], map);
        }
    }
}

fn migrate(old: &Value, new: &Value, reviews: &mut Reviews, moves: &Map) -> bool {
    if moves.is_empty() {
        return false;
    }
    let before = Evidence::new(old);
    let after = Evidence::new(new);
    let mut changed = false;
    let mut replacements = vec![];
    for (key, original) in &reviews.decisions {
        let mut d = original.clone();
        let uid = &original.target.unit_id;
        if let Some(method) = &original.target.method {
            if let Some((unit, key)) = moves
                .get(&format!("{uid}#{method}"))
                .and_then(|m| m.rsplit_once('#'))
            {
                d.target.unit_id = unit.into();
                d.target.method = Some(key.into());
            }
        } else if let Some(next) = moves.get(uid) {
            d.target.unit_id = next.clone();
        }
        for e in &mut d.evidence {
            if matches!(text(e, "kind"), "unit" | "method") {
                remap(&mut e["id"], moves);
            }
        }
        let renamed_method = original.target.method.is_none()
            && moves
                .keys()
                .any(|mid| mid.rsplit_once('#').is_some_and(|(id, _)| id == uid));
        if d == *original && !renamed_method {
            continue;
        }
        let next_key = d.target.key();
        if key != &next_key && reviews.decisions.contains_key(&next_key) {
            continue;
        }
        // Never acknowledge previously stale evidence or an unrelated simultaneous edit.
        if !before.stale(original) && before.same_after_rename(&after, original, &d, moves) {
            after.stamp(&mut d);
            d.extra
                .insert("inheritedFrom".into(), json!(original.target));
        }
        if d != *original {
            replacements.push((key.clone(), next_key, d));
        }
    }
    for (key, next_key, d) in replacements {
        reviews.decisions.remove(&key);
        reviews.decisions.insert(next_key, d);
        changed = true;
    }
    for key in reviews.notes.keys().cloned().collect::<Vec<_>>() {
        let mut note = reviews.notes[&key].clone();
        match text(&note["target"], "kind") {
            "responsibility" => {
                remap(&mut note["chainId"], moves);
                remap(&mut note["methodId"], moves);
                note["target"]["id"] =
                    json!(json!([note["chainId"], note["methodId"]]).to_string());
            }
            "unit" | "method" | "chain" => remap(&mut note["target"]["id"], moves),
            _ => continue,
        }
        evidence(&mut note, moves);
        let new_key = note_key(&note["target"]);
        if note != reviews.notes[&key] && (key == new_key || !reviews.notes.contains_key(&new_key))
        {
            reviews.notes.remove(&key);
            reviews.notes.insert(new_key, note);
            changed = true;
        }
    }
    changed
}

/// Aliases are snapshot metadata, separate from parsed units and parser caches.
pub fn reconcile(old: &Value, new: &mut Value, reviews: &mut Reviews) -> bool {
    let mut moves = matching(old, new);
    for (a, b) in moves.clone() {
        if a.contains('#') {
            moves.insert(format!("fc:{a}"), format!("fc:{b}"));
        }
    }
    let changed = migrate(old, new, reviews, &moves);
    // Keep ordered steps until the configuration has consumed them. A locator
    // can become live again, so aliases for the current tree are insufficient.
    let mut log = items(&old["identity"],"referenceLog").to_vec();
    let mut version = old["identity"]["version"].as_u64().unwrap_or_default();
    if version == 0 && old["identity"]["aliases"].as_object().is_some_and(|m| !m.is_empty()) {
        version += 1;
        log.push(json!({"version":version,"map":old["identity"]["aliases"]}));
    }
    if !moves.is_empty() {
        version += 1;
        log.push(json!({"version":version,"map":moves}));
    }
    let mut aliases = Map::new();
    let mut stable = Map::new();
    let mut live = HashSet::new();
    for u in items(new, "units") {
        live.insert(text(u, "id").to_owned());
        for m in items(u, "methods") {
            let id = full(u, m);
            live.insert(format!("fc:{id}"));
            live.insert(id);
        }
    }
    for (id, original) in old["identity"]["stable"].as_object().into_iter().flatten() {
        let target = moves.get(id).unwrap_or(id);
        if let Some(origin) = original
            .as_str()
            .filter(|o| live.contains(target) && *o != target)
        {
            stable.insert(target.clone(), origin.into());
        }
    }
    for (prior, current) in old["identity"]["aliases"].as_object().into_iter().flatten() {
        let Some(id) = current.as_str() else { continue };
        let target = moves.get(id).map(String::as_str).unwrap_or(id);
        if live.contains(target) && !live.contains(prior) {
            aliases.insert(prior.clone(), target.into());
        }
    }
    for (a, b) in &moves {
        if !live.contains(a) {
            aliases.insert(a.clone(), b.clone());
        }
        let origin = old["identity"]["stable"][a].as_str().unwrap_or(a);
        if origin != b { stable.insert(b.clone(),origin.to_owned()); }
    }
    // Reserve the canonical identity for its original owner. A new entity at
    // the old locator gets its own identity, retained across subsequent moves.
    let mut reserved: HashSet<_> = stable.values().cloned().collect();
    for id in &live {
        if !stable.contains_key(id) && reserved.contains(id) {
            let mut n = version;
            loop {
                let candidate = format!("{id}~{n}");
                if !live.contains(&candidate) && reserved.insert(candidate.clone()) {
                    stable.insert(id.clone(),candidate);
                    break;
                }
                n += 1;
            }
        }
    }
    new["identity"] = json!({"stable":stable,"aliases":aliases,"moves":moves,"version":version,"referenceLog":log});
    changed
}

pub fn stable<'a>(facts: &'a Value, id: &'a str) -> &'a str {
    facts["identity"]["stable"]
        .get(id)
        .and_then(Value::as_str)
        .unwrap_or(id)
}

pub fn project_references(facts: &Value, extra: &mut BTreeMap<String, Value>) {
    let version = extra.get("referenceVersion").and_then(Value::as_u64).unwrap_or_default();
    let log = items(&facts["identity"],"referenceLog");
    if !facts["identity"]["version"].is_number() {
        apply_step(&facts["identity"]["aliases"],extra);
        return;
    }
    for step in log {
        if step["version"].as_u64().unwrap_or_default() > version {
            apply_step(&step["map"],extra);
            extra.insert("referenceVersion".into(), step["version"].clone());
        }
    }
}

fn apply_step(value:&Value, extra:&mut BTreeMap<String,Value>) {
    let Ok(map) = serde_json::from_value::<Map>(value.clone()) else {return};
    for m in extra
        .get_mut("modules")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        evidence(m, &map);
        for link in m["chainIds"].as_array_mut().into_iter().flatten() {
            let old = link["chainId"].clone();
            remap(&mut link["chainId"], &map);
            if old != link["chainId"] {
                link["inheritedFrom"] = old;
            }
        }
    }
    for d in extra
        .get_mut("businessDomains")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        evidence(d, &map);
        for m in d["members"].as_array_mut().into_iter().flatten() {
            for id in m
                .get_mut("chainIds")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                remap(id, &map);
            }
        }
    }
    for f in extra
        .get_mut("layerFeedback")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for t in f["targets"].as_array_mut().into_iter().flatten() {
            if matches!(text(t, "kind"), "chain" | "unit" | "method") {
                remap(&mut t["id"], &map);
            }
        }
    }
}
