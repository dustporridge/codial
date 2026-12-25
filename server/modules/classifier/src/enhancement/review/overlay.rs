use super::{fingerprint, Decision, Reviews, Target};
use crate::model::records::{items, Filters};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
pub fn unit<'a>(data: &'a Value, id: &str) -> Result<&'a Value> {
    items(data, "units")
        .iter()
        .find(|u| u["id"] == id)
        .context("未找到代码单元")
}
fn excluded_reason(unit: &Value) -> Option<&'static str> {
    match unit["signals"]["scope"].as_str() {
        Some("test") => Some("test-code"),
        Some("generated") => Some("generated-code"),
        _ if unit["signals"]["contract"] == true && unit["role"]["category"] == "unclassified" => {
            Some("abstract-contract")
        }
        _ => None,
    }
}
pub fn overlay(data: &mut Value, store: &Reviews) -> Result<()> {
    let reviews: Vec<_> = store
        .notes
        .values()
        .filter(|n| n["target"]["kind"] == "responsibility")
        .collect();
    if !reviews.is_empty() {
        data["responsibilityReviews"] = json!(reviews);
    }
    if store.decisions.is_empty() {
        return Ok(());
    }
    let mut decisions: HashMap<&str, Vec<&Decision>> = HashMap::new();
    for d in store.decisions.values() {
        decisions.entry(&d.target.unit_id).or_default().push(d);
    }
    let mut affected = HashSet::new();
    let mut overrides = HashMap::new();
    for u in data["units"].as_array_mut().into_iter().flatten() {
        let Some(list) = u["id"].as_str().and_then(|s| decisions.get(s)) else {
            continue;
        };
        let fp = fingerprint(u);
        for d in list {
            let Some(role) = d.validated_role().filter(|_| !d.stale(&fp)) else {
                continue;
            };
            if let Some(m) = &d.target.method {
                let Some(layer) = role.layer() else {
                    continue;
                };
                overrides.insert(format!("{}#{m}", d.target.unit_id), layer);
                u["methodRoles"][m] = json!({"layer":layer,"state":"resolved","roleSource":d.source,"evidence":[d.step]});
            } else {
                // Evidence/source-only changes have no effect on reachability.
                let unchanged = crate::model::Role::deserialize(&u["role"]).ok() == Some(role);
                u["role"] = d.effective_role();
                if unchanged {
                    continue;
                }
            }
            if let Some(pid) = u["projectId"].as_str() {
                affected.insert(pid.to_owned());
            }
        }
    }
    if affected.is_empty() {
        return Ok(());
    }
    // 复核后重建受影响工程的链路，保证详情、列表和刷新结果一致。
    let mut grouped = std::collections::BTreeMap::<String, Vec<crate::model::CodeUnit>>::new();
    for u in items(data, "units") {
        if let Some(pid) = u["projectId"].as_str().filter(|p| affected.contains(*p)) {
            grouped
                .entry(pid.to_owned())
                .or_default()
                .push(crate::model::CodeUnit::deserialize(u)?);
        }
    }
    for section in ["entries", "chains"] {
        if let Some(rows) = data[section].as_array_mut() {
            rows.retain(|v| !affected.contains(v["projectId"].as_str().unwrap_or_default()));
        }
    }
    for units in grouped.into_values() {
        let analysis = crate::analysis::scan::rebuild(units, &overrides);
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

pub fn explain(raw: &Value, store: &Reviews, id: &str) -> Result<Value> {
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
    for exit in items(u, "exitPoints") {
        evidence.push(json!({"kind":"io","value":format!("{} {}",exit["via"].as_str().unwrap_or(""),exit["operation"].as_str().unwrap_or("")),"file":u["file"],"line":exit["line"],"method":exit["method"]}));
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
        json!({"target":target,"role":role,"step":format!("static:{source}"),"ruleTrace":crate::diagnostics::trace(u),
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
    let reason = if role["category"] == "unclassified" {
        Some(if u["signals"]["classification"]["conflict"] == true {
            "rule-conflict"
        } else {
            excluded_reason(u).unwrap_or("insufficient-evidence")
        })
    } else {
        None
    };
    Ok(
        json!({"unitId":id,"unclassifiedReason":reason,"fingerprint":fp,"decisions":decisions,"methodDecisions":method_decisions,"staleOverride":stale,"finalRole":role,"component":component}),
    )
}

pub fn queue(
    data: &Value,
    store: &Reviews,
    feedback_units: &HashSet<String>,
    q: &Filters,
) -> Result<Value> {
    let scope = json!([
        1,
        data["generatedAt"],
        q.get("projectId"),
        q.get("stack"),
        q.get("mode").map(String::as_str).unwrap_or("review"),
        q.get("reasonTag")
    ]);
    let cursor = q.get("cursor");
    let mut after = String::new();
    if let Some(token) = cursor {
        let invalid =
            || super::ReviewIssue("invalid_cursor", "cursor".into(), "codial_classify_queue");
        anyhow::ensure!(!q.contains_key("offset"), invalid());
        if !token.is_empty() {
            let (prev, id): (Value, String) = serde_json::from_str(token).map_err(|_| invalid())?;
            anyhow::ensure!(prev == scope && !id.is_empty(), invalid());
            after = id;
        }
    }
    let mut decisions = HashMap::new();
    for d in store.decisions.values() {
        decisions
            .entry(d.target.unit_id.as_str())
            .or_insert_with(Vec::new)
            .push(d);
    }
    let mode = q.get("mode").map(String::as_str).unwrap_or("review");
    let offset = q
        .get("offset")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let limit = q
        .get("limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(20)
        .clamp(1, 50);

    let mut ranked = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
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
        let (priority, reason) = if feedback_units.contains(id) {
            (0u8, "upstream-feedback")
        } else if !stale.is_empty() {
            (1u8, "stale-override")
        } else if u["signals"]["classification"]["conflict"] == true
            && u["role"]["category"] == "unclassified"
        {
            (2u8, "rule-conflict")
        } else if let Some(reason) = excluded_reason(u) {
            if mode != "all" && q.get("reasonTag").is_none() {
                continue;
            }
            (5u8, reason)
        } else if u["role"]["category"] == "unclassified" {
            (2u8, "unclassified")
        } else if (u["signals"]["component"]["review"] == true
            && u["role"]["roleSource"] == "graph")
            || matches!(
                u["role"]["roleSource"].as_str(),
                Some("name" | "guess" | "framework-hint")
            )
        {
            (3u8, "low-confidence")
        } else if u["methodRoles"]
            .as_object()
            .is_some_and(|m| m.values().any(|v| v["state"] == "conflicted"))
        {
            (4u8, "conflicted-methods")
        } else if mode == "all" {
            (5u8, "confirmed")
        } else {
            continue;
        };
        if q.get("reasonTag").is_some_and(|v| v != reason) {
            continue;
        }
        *counts.entry(reason).or_insert(0usize) += 1;
        ranked.push((
            if cursor.is_some() { 0 } else { priority },
            id,
            u,
            reason,
            stale_methods,
        ));
    }
    let total = ranked.len();
    if q.get("countsOnly").is_some_and(|s| s == "true") {
        return Ok(json!({"total":total,"reasonCounts":counts}));
    }
    ranked.sort_unstable_by_key(|r| (r.0, r.1));
    let start = if cursor.is_some() {
        ranked.partition_point(|r| r.1 <= after.as_str())
    } else {
        offset.min(total)
    };
    let end = (start + limit).min(total);
    let next_cursor =
        (cursor.is_some() && end < total).then(|| json!([scope, ranked[end - 1].1]).to_string());
    let (mut incoming, mut outgoing) = crate::model::records::unit_neighbors(data);
    let mut page = Vec::with_capacity(end - start);
    for (_, id, u, reason, stale_methods) in ranked.into_iter().skip(start).take(end - start) {
        let locks: Vec<_> = decisions
            .get(id)
            .into_iter()
            .flatten()
            .filter(|d| d.source == super::Author::Human)
            .map(|d| d.target.method.as_deref())
            .collect();
        let methods: Vec<Value> = items(u, "methods")
            .iter()
            .take(16)
            .map(crate::model::records::method_compact)
            .collect();
        let routes: Vec<String> = items(u, "routes")
            .iter()
            .map(|m| {
                format!(
                    "{} {}",
                    m["method"].as_str().unwrap_or(""),
                    m["path"].as_str().unwrap_or("")
                )
            })
            .collect();
        let (callers, total_callers) = incoming.remove(id).unwrap_or_default();
        let (callees, total_callees) = outgoing.remove(id).unwrap_or_default();
        let mut row = json!({
            "unitId": id,
            "evidenceRef": {"kind":"unit","id":id},
            "projectId": u["projectId"],
            "stack": u["stack"],
            "fqn": u["fqn"],
            "symbol": u["symbol"],
            "kind": u["kind"],
            "currentRole": u["role"],
            "ruleTrace":crate::diagnostics::trace(u),
            "reasonTag": reason,
            "scope":u["signals"]["scope"],
            "implementations":items(&u["signals"],"implementations"),
            "declarationKind":u["declarationKind"],
            "fingerprint": fingerprint(u),
            "humanLocked":locks.contains(&None),
            "lockedMethods":locks.into_iter().flatten().collect::<Vec<_>>(),
            "methodsTruncated":items(u,"methods").len()>16,
            "staleMethods": stale_methods,
            "annotations": items(&u["signals"], "annotations"),
            "superTypes": items(&u["signals"], "superTypes"),
            "ioImports": items(&u["resourceUse"], "ioImports"),
            "routes": routes,
            "methods": methods,
            "totalMethods": items(u, "methods").len(),
            "strongCallers": callers,
            "totalStrongCallers": total_callers,
            "strongCallersTruncated": total_callers > 12,
            "strongCallees": callees,
            "totalStrongCallees": total_callees,
            "strongCalleesTruncated": total_callees > 12
        });
        if let Some(doc) = u["doc"].as_str().filter(|s| !s.is_empty()) {
            row["doc"] = json!(doc);
        }
        page.push(row);
    }
    Ok(json!({
        "snapshot":data["generatedAt"],"total":total,"reasonCounts":counts,"offset":start,"limit":limit,
        "nextOffset":(cursor.is_none() && end<total).then_some(end),
        "nextCursor":next_cursor,"items":page
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rule_conflicts_are_distinct_from_missing_evidence() {
        let matches = json!([
            {"ruleId":"a","selected":false,"evidence":[{"kind":"unit","id":"u"}]},
            {"ruleId":"b","selected":false,"evidence":[{"kind":"method","id":"u#work"}]}
        ]);
        let data = json!({"generatedAt":"scan","units":[
            {"id":"u","role":{"category":"unclassified"},
             "signals":{"classification":{"matches":matches,"conflict":true}}},
            {"id":"v","role":{"category":"unclassified"},
             "signals":{"classification":{"matches":[],"conflict":false}}},
            {"id":"reviewed","role":{"category":"support","roleSource":"human"},
             "signals":{"classification":{"matches":matches,"conflict":true}}}
        ]});
        let result = queue(
            &data,
            &Reviews::default(),
            &HashSet::new(),
            &Filters::from([("reasonTag".into(), "rule-conflict".into())]),
        )
        .unwrap();
        assert_eq!(result["total"], 1);
        assert_eq!(result["items"][0]["unitId"], "u");
        assert_eq!(result["items"][0]["ruleTrace"], matches);
    }

    #[test]
    fn totals_and_cursor_survive_review_but_not_rescan() {
        let mut data = json!({"generatedAt":"scan1","units":(0..120).map(|i|json!({
            "id":format!("u{i:03}"),"role":if i<65{json!({"category":"unclassified"})}else{json!({"roleSource":"guess"})}
        })).collect::<Vec<_>>()});
        let read = |data: &Value, cursor: &str| {
            queue(
                data,
                &Reviews::default(),
                &HashSet::new(),
                &Filters::from([
                    ("cursor".into(), cursor.into()),
                    ("limit".into(), "50".into()),
                ]),
            )
        };
        let first = read(&data, "").unwrap();
        assert_eq!(
            first["reasonCounts"],
            json!({"unclassified":65,"low-confidence":55})
        );
        for i in 1..50 {
            data["units"][i]["role"] = json!({"category":"support"});
        }
        let second = read(&data, first["nextCursor"].as_str().unwrap()).unwrap();
        assert_eq!(second["items"][0]["unitId"], "u050");
        for i in 50..100 {
            data["units"][i]["role"] = json!({"category":"support"});
        }
        let cursor = second["nextCursor"].as_str().unwrap();
        let last = read(&data, cursor).unwrap();
        assert_eq!(last["items"][0]["unitId"], "u100");
        assert_eq!(last["items"][19]["unitId"], "u119");
        assert!(last["nextCursor"].is_null());
        data["generatedAt"] = json!("scan2");
        assert!(read(&data, cursor).is_err());
    }
}

#[cfg(test)]
#[test]
fn provenance_only_review_preserves_projection() {
    let mut data = json!({"units":[{"id":"u","projectId":"p","role":{"category":"data"}}],
        "chains":[{"projectId":"p","id":"original"}],"entries":[]});
    let decision: Decision = serde_json::from_value(json!({
        "target":{"unitId":"u"},"role":{"category":"data"},"source":"human",
        "step":"confirmed","confidence":1.0
    }))
    .unwrap();
    let mut reviews = Reviews::default();
    reviews.decisions.insert(decision.target.key(), decision);
    overlay(&mut data, &reviews).unwrap();
    assert_eq!(data["units"][0]["role"]["roleSource"], "human");
    assert_eq!(data["chains"][0]["id"], "original");
}
