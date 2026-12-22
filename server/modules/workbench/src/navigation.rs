use anyhow::{Context, Result};
use codial_analysis::query::items;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn plan(data: &Value) -> Value {
    let d = &data["domains"];
    let mut result = json!({"version":1,"modules":d["domains"],"updatedAt":data["generatedAt"]});
    if d["proposals"].is_array() {
        result["proposals"] = d["proposals"].clone();
    }
    result
}
pub fn tree(data: &Value, project: Option<&str>) -> Result<Value> {
    let id = project
        .or_else(|| items(data, "projects").first()?.get("id")?.as_str())
        .context("请先添加工程")?;
    anyhow::ensure!(
        items(data, "projects").iter().any(|p| p["id"] == id),
        "工程不存在"
    );
    let mut categories = Vec::new();
    let mut entries = HashMap::new();
    for e in items(data, "entries")
        .iter()
        .filter(|e| e["projectId"] == id)
    {
        if let Some(owner) = e["ownerUnitId"].as_str() {
            entries.entry(owner).or_insert_with(Vec::new).push(e);
        }
    }
    let units: Vec<_> = items(data, "units")
        .iter()
        .filter(|u| u["projectId"] == id)
        .collect();
    let contracts: HashMap<_, _> = units
        .iter()
        .filter(|u| u["signals"]["interface"] == true)
        .filter_map(|u| Some((u["id"].as_str()?, *u)))
        .collect();
    for (category, label) in [
        ("entry", "入口层"),
        ("function", "核心层"),
        ("foundation", "出口层"),
        ("support", "支撑层"),
        ("data", "数据体"),
        ("unclassified", "未分类"),
    ] {
        let mut groups = Vec::new();
        let mut count = 0;
        for u in &units {
            let base = u["role"]["layer"]
                .as_str()
                .or_else(|| u["role"]["category"].as_str());
            let own = base == Some(category);
            if !own
                && !u["methodRoles"]
                    .as_object()
                    .is_some_and(|map| map.values().any(|r| r["layer"] == category))
            {
                continue;
            }
            let uid = u["id"].as_str().unwrap_or("");
            let mut rows = Vec::new();
            if category == "entry" {
                for e in entries.get(uid).into_iter().flatten() {
                    rows.push(json!({"id":format!("entry:{}",e["id"].as_str().unwrap_or("")),"unitId":uid,"kind":"entry","handler":e["handler"],"label":e["label"],"category":category,"role":u["role"]}));
                }
            }
            if category == "function" || u["methodRoles"].is_object() {
                for m in items(u, "methods") {
                    let name = codial_analysis::query::method_key(m);
                    let decision = &u["methodRoles"][name];
                    if decision["layer"].as_str().or(base) != Some(category) {
                        continue;
                    }
                    if category != "function" && !decision.is_object() {
                        continue;
                    }
                    if category == "entry" && rows.iter().any(|r| r["handler"] == name) {
                        continue;
                    }
                    let role = if decision.is_object() {
                        json!({"category":"component","layer":category,"roleSource":decision["roleSource"]})
                    } else {
                        u["role"].clone()
                    };
                    rows.push(json!({"id":format!("{uid}#{name}"),"unitId":uid,"kind":"method","label":name,"category":category,"role":role,"helper":m["helper"]}));
                }
            }
            if !own && rows.is_empty() {
                continue;
            }
            if rows.is_empty() {
                rows.push(json!({"id":uid,"unitId":uid,"kind":"unit","label":u["symbol"],"category":category,"role":u["role"]}));
            }
            for row in &mut rows {
                row["unitKind"] = u["kind"].clone();
            }
            count += rows.len();
            let group_id = if own {
                uid.to_owned()
            } else {
                format!("review:{category}:{uid}")
            };
            groups.push(
                json!({"id":group_id,"by":"unit","label":u["symbol"],"file":u["file"],"unitKind":u["kind"],"items":rows,"children":[]}),
            );
        }
        {
            let mut positions: HashMap<String, usize> = groups
                .iter()
                .enumerate()
                .filter_map(|(i, g)| Some((g["id"].as_str()?.to_owned(), i)))
                .collect();
            let mut nested = HashSet::new();
            for unit in &units {
                let Some(id) = unit["id"].as_str() else {
                    continue;
                };
                let Some(&idx) = positions.get(id) else {
                    continue;
                };
                if unit["signals"]["interface"] == true {
                    groups[idx]["contract"] = json!(true);
                    continue;
                }
                for binding in items(&unit["signals"], "serviceContracts") {
                    let Some(key) = binding["unitId"].as_str() else {
                        continue;
                    };
                    let Some(declaration) = contracts.get(key) else {
                        continue;
                    };
                    // Shared interfaces are referenced, never cloned as source units.
                    let parent=*positions.entry(key.to_owned()).or_insert_with(||{
                        let idx=groups.len();
                        groups.push(json!({"id":format!("{category}:{key}"),"unitId":key,
                            "contract":true,"by":"unit","label":declaration["symbol"],"file":declaration["file"],
                            "unitKind":declaration["kind"],"items":[{"id":key,"unitId":key,"kind":"unit",
                            "label":declaration["symbol"],"category":category}],"children":[]}));
                        idx
                    });
                    let child = groups[idx].clone();
                    let children = groups[parent]["children"].as_array_mut().unwrap();
                    if !children.iter().any(|g| g["id"] == id) {
                        children.push(child);
                    }
                    nested.insert(id);
                }
            }
            groups.retain(|g| !nested.contains(g["id"].as_str().unwrap_or_default()));
        }
        categories.push(json!({"category":category,"label":label,"hint":label,"icon":category,"count":count,"groups":groups,"tables":[]}));
    }
    Ok(json!({"projectId":id,"categories":categories}))
}

fn unit_rows(data: &Value, fc: &Value) -> Vec<Value> {
    let sources: HashSet<_> = items(fc, "sourceChainIds")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut ids = HashSet::new();
    for c in items(data, "chains")
        .iter()
        .filter(|c| c["id"].as_str().is_some_and(|s| sources.contains(s)))
    {
        ids.extend(
            items(c, "layers")
                .iter()
                .filter_map(|u| u["unitId"].as_str()),
        );
    }
    for k in ["dataUnits", "supportUnits"] {
        ids.extend(items(fc, k).iter().filter_map(|u| u["unitId"].as_str()));
    }
    items(data,"units").iter().filter(|u|u["id"].as_str().is_some_and(|s|ids.contains(s))).map(|u|{
        let role=u["role"]["layer"].as_str().or_else(||u["role"]["category"].as_str());
        json!({"fchainId":fc["id"],"unitId":u["id"],"role":role,"label":u["symbol"],"file":u["file"],"kind":u["kind"],"category":u["role"]["category"],"layer":u["role"]["layer"],"methodCount":items(u,"methods").len()})
    }).collect()
}
pub fn module(data: &Value, view: &str, id: &str) -> Result<Value> {
    let features = items(data, "functionalChains");
    if view == "fchains" {
        let fc = features
            .iter()
            .find(|f| f["id"] == id)
            .context("功能链路不存在")?;
        return Ok(Value::Array(unit_rows(data, fc)));
    }
    let m = items(&data["domains"], "domains")
        .iter()
        .find(|m| m["id"] == id)
        .context("模块不存在")?;
    let ids: HashSet<_> = items(m, "chainIds")
        .iter()
        .filter_map(|c| c["chainId"].as_str())
        .collect();
    let selected: Vec<_> = features
        .iter()
        .filter(|f| f["id"].as_str().is_some_and(|s| ids.contains(s)))
        .collect();
    let mut tables = std::collections::BTreeSet::new();
    let mut links = Vec::new();
    let mut methods = HashMap::new();
    for f in &selected {
        tables.extend(items(f, "tables").iter().filter_map(Value::as_str));
        if let (Some(unit), Some(name)) = (f["anchorUnitId"].as_str(), f["anchorMethod"].as_str()) {
            methods.insert(format!("{unit}#{name}"), &f["id"]);
        }
    }
    for edge in items(data, "methodEdges") {
        if let (Some(a), Some(b)) = (
            methods.get(edge["from"].as_str().unwrap_or("")),
            methods.get(edge["to"].as_str().unwrap_or("")),
        ) {
            if a != b {
                links.push(json!({"fromChainId":a,"toChainId":b,"kind":"call","label":"调用"}));
            }
        }
    }
    match view {
        "modules" => {
            let rows:Vec<_>=selected.iter().map(|f|json!({"id":f["id"],"label":f["label"],"projectId":f["projectId"],"stack":f["stack"],"anchorKind":f["anchorKind"],"anchorUnit":f["anchorUnitId"],"anchorMethod":f["anchorMethod"],"anchorFile":f["anchorFile"],"entryCount":items(f,"entries").len(),"foundationCount":items(f,"foundations").len(),"tableCount":items(f,"tables").len(),"dataCount":items(f,"dataUnits").len(),"supportCount":items(f,"supportUnits").len()})).collect();
            Ok(json!({"chains":rows,"links":links,"tables":tables}))
        }
        "domain-view" => {
            let mut front = Vec::new();
            let mut back = Vec::new();
            for member in items(m, "members") {
                if member["stack"]
                    .as_str()
                    .is_some_and(codial_analysis::is_web)
                {
                    front.push(member);
                } else {
                    back.push(member);
                }
            }
            let side = |units: &[&Value]| {
                json!({"files":units.iter().map(|u|&u["file"]).collect::<Vec<_>>(),"units":units,
                "routes":selected.iter().flat_map(|fc|items(fc,"entries")).filter(|e|units.iter().any(|u|u["unitId"]==e["ownerUnitId"])).collect::<Vec<_>>()})
            };
            let chains: Vec<_> = selected
                .iter()
                .flat_map(|fc| items(fc, "entries"))
                .map(|e| {
                    let direction = if e["kind"] == "http" {
                        "backend"
                    } else {
                        "frontend"
                    };
                    let mut row = json!({"path":e["path"],"method":e["method"],"confidence":1.0});
                    row[direction] = e["ownerUnitId"].clone();
                    row
                })
                .collect();
            Ok(
                json!({"domain":id,"name":m["name"],"summary":m["summary"],"status":m["status"],"frontend":side(&front),"backend":side(&back),"database":{"tables":tables.iter().map(|t|json!({"key":t})).collect::<Vec<_>>()},"chains":chains,
                "stats":{"units":front.len()+back.len(),"frontendFiles":front.len(),"backendFiles":back.len(),"tables":tables.len(),"chains":chains.len()}}),
            )
        }
        "context" => {
            Ok(json!({"module":m,"functionalChains":selected,"links":links,"tables":tables}))
        }
        _ => {
            let mut lanes = BTreeMap::new();
            let mut seen = HashSet::new();
            for fc in &selected {
                let lane=lanes.entry(fc["stack"].as_str().unwrap_or_default()).or_insert_with(||json!({"projectId":m["projectId"],"stack":fc["stack"],"functionalChains":[],"roles":{"entry":[],"function":[],"foundation":[],"data":[],"support":[]}}));
                lane["functionalChains"]
                    .as_array_mut()
                    .unwrap()
                    .push((*fc).clone());
                for row in unit_rows(data, fc) {
                    let role = row["role"].as_str().unwrap_or_default().to_owned();
                    if let Some(rows) = lane["roles"][&role].as_array_mut() {
                        if seen.insert(row["unitId"].clone()) {
                            rows.push(row);
                        }
                    }
                }
            }
            Ok(
                json!({"id":id,"name":m["name"],"status":m["status"],"summary":m["summary"],"purpose":m["purpose"],"functionalChains":selected,"chainLinks":links,"lanes":lanes.into_values().collect::<Vec<_>>(),"tables":tables,"crossProjectLinks":[]}),
            )
        }
    }
}
