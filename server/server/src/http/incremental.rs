use super::{App, Workspace};
use crate::query::items;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

fn id<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn index<'a>(v: &'a Value, k: &str) -> BTreeMap<&'a str, &'a Value> {
    items(v, k).iter().map(|m| (id(m, "id"), m)).collect()
}
fn changes(a: &Value, b: &Value, k: &str) -> Value {
    let old = index(a, k);
    let new = index(b, k);
    let mut out = json!({"added":[],"removed":[],"updated":[]});
    for (key, v) in &new {
        let op = match old.get(key) {
            None => "added",
            Some(w) if *w != *v => "updated",
            _ => continue,
        };
        out[op].as_array_mut().unwrap().push(json!(key));
    }
    out["removed"] = json!(old
        .keys()
        .filter(|k| !new.contains_key(**k))
        .collect::<Vec<_>>());
    out
}
pub fn delta(ws: &Workspace, old: &Value, new: &Value) -> Value {
    let before = codial_application::workbench::project(old, &ws.config);
    let after = codial_application::workbench::project(new, &ws.config);
    let modules = changes(&before, &after, "modules");
    let edges = changes(&before, &after, "edges");
    let features = changes(old, new, "functionalChains");
    let units = changes(old, new, "units");
    let changed = |d: &Value| {
        d.as_object()
            .unwrap()
            .values()
            .flat_map(|v| v.as_array().unwrap())
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
    };
    let files = changed(&units);
    let mut impacted = changed(&features);
    for facts in [old, new] {
        for chain in items(facts, "functionalChains") {
            if files.contains(id(chain, "anchorUnitId"))
                || items(chain, "unitIds")
                    .iter()
                    .any(|v| v.as_str().is_some_and(|s| files.contains(s)))
            {
                impacted.insert(id(chain, "id").to_owned());
            }
        }
    }
    let mut affected = changed(&modules);
    let links = changed(&edges);
    for g in [&before, &after] {
        for e in items(g, "edges") {
            if links.contains(id(e, "id"))
                || impacted.contains(id(e, "to"))
                || impacted.contains(id(e, "from"))
            {
                affected.extend([
                    id(e, "sourceModuleId").to_owned(),
                    id(e, "targetModuleId").to_owned(),
                ]);
            }
        }
        for m in items(g, "modules") {
            if items(m, "features")
                .iter()
                .any(|f| impacted.contains(id(f, "id")))
            {
                affected.insert(id(m, "id").to_owned());
            }
        }
    }
    let domains: Vec<_> = items(&after, "businessDomains")
        .iter()
        .filter(|d| {
            items(d, "members")
                .iter()
                .any(|m| affected.contains(id(m, "moduleId")))
        })
        .map(|d| &d["id"])
        .collect();
    json!({"baseRevision":before["revision"],"revision":after["revision"],"modules":modules,"edges":edges,"features":features,"units":units,"affectedModules":affected,"affectedDomains":domains,"affectedChains":impacted,"at":new["generatedAt"]})
}
pub fn publish(ws: &Workspace, old: &Value, data: &mut Value) {
    let diff = delta(ws, old, data);
    if ["units", "features", "modules", "edges"].iter().all(|k| {
        diff[*k]
            .as_object()
            .unwrap()
            .values()
            .all(|v| v.as_array().unwrap().is_empty())
    }) {
        return;
    }
    if let Err(err) = persist(ws, &diff) {
        tracing::warn!(%err,"Could not save impact summary");
    }
}
fn persist(ws: &Workspace, diff: &Value) -> anyhow::Result<()> {
    let dir = ws.root.join("codial");
    let mut f = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer(f.as_file_mut(), diff)?;
    f.persist(dir.join("last-impact.json"))?;
    Ok(())
}
pub fn latest(ws: &Workspace) -> Value {
    if ws.root.as_os_str().is_empty() {
        return Value::Null;
    }
    std::fs::File::open(ws.root.join("codial/last-impact.json"))
        .ok()
        .and_then(|f| serde_json::from_reader(f).ok())
        .unwrap_or_default()
}
pub async fn watch(app: App) {
    let mut root = None;
    let mut docs = Default::default();
    let mut baseline = BTreeMap::new();
    let mut pending = BTreeMap::new();
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let (ws, facts) = app.current.read().await.clone();
        if ws.root.as_os_str().is_empty() {
            continue;
        }
        let same = root.as_ref() == Some(&ws.root);
        if !same {
            baseline.clear();
            pending.clear();
            root = Some(ws.root.clone());
        }
        let (w, f) = (ws.clone(), facts.clone());
        // Empty projects have no snapshot yet. Watch for their first source files too.
        let scan = !app.read_only && !ws.projects.is_empty();
        let Ok((next, marks)) = tokio::task::spawn_blocking(move || {
            let stamps = crate::spec::stamps(&w, &f);
            let mut marks = BTreeMap::new();
            if scan {
                for p in &w.projects {
                    if let Ok(stamp) = codial_application::workspace::source_stamp(&p.absolute_path)
                    {
                        marks.insert(p.id.0.clone(), stamp);
                    }
                }
            }
            (stamps, marks)
        })
        .await
        else {
            continue;
        };
        if same && next != docs {
            app.changes.send_replace(());
        }
        docs = next;
        let mut dirty = vec![];
        for (id, stamp) in &marks {
            if baseline.entry(id.clone()).or_insert_with(|| stamp.clone()) == stamp {
                pending.remove(id);
                continue;
            }
            if pending.insert(id.clone(), stamp.clone()).as_ref() == Some(stamp) {
                dirty.push(id.clone());
            }
        }
        if dirty.is_empty() {
            continue;
        }
        let Ok(guard) = app.scanning.clone().try_lock_owned() else {
            continue;
        };
        let (active, current) = app.current.read().await.clone();
        if !Arc::ptr_eq(&active, &ws) || !Arc::ptr_eq(&current, &facts) {
            continue;
        }
        let projects = dirty.clone();
        let state = app.clone();
        let result = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let _guard = guard;
            let fresh = ws.reopen()?;
            anyhow::ensure!(fresh.config == ws.config, "工作区配置已变化");
            let mut data = ws.scan_with(serde_json::from_value(json!({"projects":projects}))?)?;
            publish(&ws, &facts, &mut data);
            state.current.blocking_write().1 = Arc::new(data);
            state.changes.send_replace(());
            Ok(())
        })
        .await;
        match result {
            Ok(Ok(())) => {
                for id in dirty {
                    baseline.insert(id.clone(), marks[&id].clone());
                    pending.remove(&id);
                }
            }
            e => {
                tracing::warn!(?e, "Automatic rescan failed; retaining snapshot");
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
        }
    }
}

/// Include both endpoints so a changed provider also invalidates consumer views.
pub fn versions(data: &Value) -> BTreeMap<String, String> {
    let mut hashes: BTreeMap<String, blake3::Hasher> = BTreeMap::new();
    let mut owner = BTreeMap::new();
    let mut add = |p: &str, v: &Value| {
        hashes
            .entry(p.to_owned())
            .or_default()
            .update(v.to_string().as_bytes());
    };
    for key in ["units", "entries", "chains", "functionalChains", "modules"] {
        for v in items(data, key) {
            let p = id(v, "projectId");
            owner.insert(id(v, "id"), p);
            add(p, v);
        }
    }
    for v in items(&data["domains"], "domains") {
        add(id(v, "projectId"), v);
    }
    for v in items(data, "methodEdges")
        .iter()
        .chain(items(data, "links"))
        .chain(items(&data["domains"], "contracts"))
    {
        for field in ["from", "to", "fromChainId", "toChainId"] {
            let value = id(v, field);
            if let Some(p) = owner
                .get(value)
                .or_else(|| owner.get(value.split('#').next().unwrap_or("")))
            {
                add(p, v);
            }
        }
    }
    hashes
        .into_iter()
        .map(|(id, h)| (id, h.finalize().to_hex().to_string()))
        .collect()
}
