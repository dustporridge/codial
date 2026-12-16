use crate::query::{items, method_key, Filters};
use anyhow::{Context, Result};
use codial_domain::review::{fingerprint, Decision, Reviews, Target};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
pub(super) fn unit<'a>(data: &'a Value, id: &str) -> Result<&'a Value> {
    items(data, "units")
        .iter()
        .find(|u| u["id"] == id)
        .context("未找到代码单元")
}
pub fn overlay(data: &mut Value, store: &Reviews) -> Result<()> {
    if store.decisions.is_empty() {
        return Ok(());
    }
    let mut decisions: HashMap<&str, Vec<&Decision>> = HashMap::new();
    for d in store.decisions.values() {
        decisions.entry(&d.target.unit_id).or_default().push(d);
    }
    let mut projects = HashSet::new();
    let mut overrides = HashMap::new();
    for u in data["units"].as_array_mut().into_iter().flatten() {
        let Some(list) = u["id"].as_str().and_then(|s| decisions.get(s)) else {
            continue;
        };
        let fp = fingerprint(u);
        for d in list {
            if !d.valid() || d.stale(&fp) {
                continue;
            }
            if let Some(m) = &d.target.method {
                let Some(layer) = d.role.get("layer") else {
                    continue;
                };
                overrides.insert(
                    format!("{}#{m}", d.target.unit_id),
                    serde_json::from_value(layer.clone())?,
                );
                u["methodRoles"][m] = json!({"layer":layer,"state":"resolved","roleSource":d.source,"evidence":[d.step]});
            } else {
                u["role"] = d.effective_role();
            }
            projects.insert(d.target.unit_id.as_str());
        }
    }
    if projects.is_empty() {
        return Ok(());
    }
    // 复核后重建受影响工程的链路，保证详情、列表和刷新结果一致。
    let affected: HashSet<String> = items(data, "units")
        .iter()
        .filter(|u| projects.contains(u["id"].as_str().unwrap_or_default()))
        .filter_map(|u| u["projectId"].as_str().map(str::to_owned))
        .collect();
    let mut grouped =
        std::collections::BTreeMap::<String, Vec<codial_domain::analysis::CodeUnit>>::new();
    for u in items(data, "units") {
        if let Some(pid) = u["projectId"].as_str().filter(|p| affected.contains(*p)) {
            grouped
                .entry(pid.to_owned())
                .or_default()
                .push(serde_json::from_value(u.clone())?);
        }
    }
    for section in ["entries", "chains"] {
        if let Some(rows) = data[section].as_array_mut() {
            rows.retain(|v| !affected.contains(v["projectId"].as_str().unwrap_or_default()));
        }
    }
    for units in grouped.into_values() {
        let analysis = codial_engine::scan::rebuild(units, &overrides);
        data["entries"]
            .as_array_mut()
            .context("缺少入口集合")?
            .extend(analysis.entries.into_iter().map(|row| json!(row)));
        data["chains"]
            .as_array_mut()
            .context("缺少链路集合")?
            .extend(analysis.chains.into_iter().map(|row| json!(row)));
    }
    Ok(())
}

pub(super) fn explain(raw: &Value, store: &Reviews, id: &str) -> Result<Value> {
    let u = unit(raw, id)?;
    let fp = fingerprint(u);
    let mut evidence = Vec::new();
    let component = &u["signals"]["component"];
    for code in items(component, "evidence")
        .iter()
        .filter_map(Value::as_str)
    {
        let label = match code {
            "route" => "路由实际挂载的页面",
            "request" => "组件内直接发起 HTTP 请求",
            "api-call" => "调用了发起 HTTP 请求的方法",
            "navigation" => "执行路由跳转或派发操作",
            "store-action" => "调用状态管理动作",
            "store-write" => "写入 Store 状态",
            "indirect" => "通过已解析的方法调用链驱动数据或导航",
            "coordination" => "编排多个核心子组件",
            "multi-page" => "多个独立路由页面复用",
            "outlet" => "含路由出口",
            "rendered" => "归属于渲染它的核心组件",
            "unresolved" => "存在无法静态解析的语法或动态组件",
            _ => continue,
        };
        evidence.push(json!({"kind":"graph","value":label,"file":u["file"]}));
    }
    for contract in items(&u["signals"]["frontend"], "contracts") {
        evidence.push(json!({"kind":"structure","value":contract,"file":u["file"]}));
    }
    if let Some(method) = u["signals"]["functionMethod"].as_str() {
        evidence.push(json!({"kind":"graph","value":format!("入口调用 {method}，该方法调用出口层"),"file":u["file"]}));
    }
    for annotation in items(&u["signals"], "annotations") {
        evidence.push(json!({"kind":"annotation","value":annotation,"file":u["file"]}));
    }
    for route in items(u, "routes") {
        evidence.push(json!({"kind":"structure","value":format!("{} {}",route["method"].as_str().unwrap_or_default(),route["path"].as_str().unwrap_or_default()),"file":u["file"]}));
    }
    for parent in items(&u["signals"], "superTypes") {
        evidence.push(json!({"kind":"inheritance","value":parent,"file":u["file"]}));
    }
    for req in items(u, "requests") {
        evidence.push(json!({"kind":"io","value":format!("{} {}",req["method"].as_str().unwrap_or_default(),req["path"].as_str().unwrap_or_default()),"file":u["file"]}));
    }
    for table in items(u, "tables") {
        evidence.push(json!({"kind":"io","value":table["key"],"file":u["file"]}));
    }
    if u["kind"] == "route-view" {
        for link in items(raw, "links")
            .iter()
            .filter(|l| l["to"] == id && l["via"] == "route")
        {
            evidence.push(json!({"kind":"graph","value":link["from"],"file":u["file"]}));
        }
    }
    if evidence.is_empty() {
        evidence.push(json!({"kind":"structure","value":u["kind"],"file":u["file"]}));
    }
    let source =
        u["role"]["roleSource"]
            .as_str()
            .unwrap_or(if u["role"]["category"] == "unclassified" {
                "guess"
            } else {
                "structure"
            });
    let mut role = u["role"].clone();
    let target = Target {
        unit_id: id.to_owned(),
        method: None,
    };
    let mut decisions = vec![
        json!({"target":target,"role":role,"step":format!("static:{source}"),
        "source":source,"evidence":evidence,"confidence":if source=="guess"{0.1}else{0.7},"fingerprint":fp}),
    ];
    let mut stale = false;
    if let Some(ov) = store.decisions.get(&target.key()) {
        stale = ov.stale(&fp);
        decisions.push(json!(ov));
        if !stale && ov.valid() {
            role = ov.effective_role();
        }
    }
    let method_decisions: Vec<_> = store
        .decisions
        .values()
        .filter(|d| d.target.unit_id == id && d.target.method.is_some())
        .map(|d| {
            let mut row = json!(d);
            let expired = d.stale(&fp);
            stale |= expired;
            row["stale"] = json!(expired);
            row
        })
        .collect();
    Ok(
        json!({"unitId":id,"fingerprint":fp,"decisions":decisions,"methodDecisions":method_decisions,"staleOverride":stale,"finalRole":role,"component":component}),
    )
}

pub(super) fn queue(data: &Value, store: &Reviews, q: &Filters) -> Value {
    let mut incoming = HashMap::new();
    let mut outgoing = HashMap::new();
    let mut seen = HashSet::new();
    for link in items(data, "methodEdges") {
        if let (Some(a), Some(b)) = (link["from"].as_str(), link["to"].as_str()) {
            let (Some((a, _)), Some((b, _))) = (a.rsplit_once('#'), b.rsplit_once('#')) else {
                continue;
            };
            if a == b || !seen.insert((a, b)) {
                continue;
            }
            incoming.entry(b).or_insert_with(Vec::new).push(a);
            outgoing.entry(a).or_insert_with(Vec::new).push(b);
        }
    }
    let mut decisions = HashMap::new();
    for d in store.decisions.values() {
        decisions
            .entry(d.target.unit_id.as_str())
            .or_insert_with(Vec::new)
            .push(d);
    }
    let mut rows = Vec::new();
    for u in items(data, "units") {
        if ["projectId", "stack"]
            .iter()
            .any(|k| q.get(*k).is_some_and(|v| u[*k] != v.as_str()))
        {
            continue;
        }
        let Some(id) = u["id"].as_str() else { continue };
        let fp = std::cell::LazyCell::new(|| fingerprint(u));
        let stale: Vec<_> = decisions
            .get(id)
            .into_iter()
            .flatten()
            .filter(|d| d.stale(&fp))
            .collect();
        let stale_methods: Vec<_> = stale
            .iter()
            .filter_map(|d| d.target.method.as_deref())
            .collect();
        let reason = if !stale.is_empty() {
            "stale-override"
        } else if u["role"]["category"] == "unclassified" {
            "unclassified"
        } else if (u["signals"]["component"]["review"] == true
            && u["role"]["roleSource"] == "graph")
            || matches!(
                u["role"]["roleSource"].as_str(),
                Some("name" | "guess" | "framework-hint")
            )
        {
            "low-confidence"
        } else if u["methodRoles"]
            .as_object()
            .is_some_and(|m| m.values().any(|v| v["state"] == "conflicted"))
        {
            "conflicted-methods"
        } else {
            continue;
        };
        if q.get("reasonTag").is_some_and(|v| v != reason) {
            continue;
        }
        let methods: Vec<_> = items(u, "methods").iter().map(method_key).collect();
        let routes: Vec<_> = items(u, "routes")
            .iter()
            .filter_map(|m| m["path"].as_str())
            .collect();
        rows.push(json!({"unitId":id,"projectId":u["projectId"],"file":u["file"],"stack":u["stack"],"fqn":u["fqn"],
            "currentRole":u["role"],"reasonTag":reason,"fingerprint":*fp,"staleMethods":stale_methods,"annotations":items(&u["signals"],"annotations"),
            "superTypes":items(&u["signals"],"superTypes"),"ioImports":items(&u["resourceUse"],"ioImports"),
            "routes":routes,"methods":methods,"strongCallers":incoming.remove(id).unwrap_or_default(),
            "strongCallees":outgoing.remove(id).unwrap_or_default()}));
    }
    Value::Array(rows)
}
