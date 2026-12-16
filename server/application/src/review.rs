use crate::{
    query::{items, method_key, Filters},
    Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_domain::review::{fingerprint, note_key, Author, Decision, Reviews, Target};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn unit<'a>(data: &'a Value, id: &str) -> Result<&'a Value> {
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

fn explain(raw: &Value, store: &Reviews, id: &str) -> Result<Value> {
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

fn queue(data: &Value, store: &Reviews, q: &Filters) -> Value {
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

impl Workspace {
    pub fn review_read(&self, op: &str, q: &Filters, data: &Value) -> Result<Value> {
        let store = self.repo.reviews(&self.root)?;
        match op {
            "classify/queue" => Ok(queue(data, &store, q)),
            "classify/explain" => explain(
                &self.raw()?,
                &store,
                q.get("unitId").context("缺少 unitId")?,
            ),
            "annotations" | "target-context" => {
                let notes: Vec<_> = store
                    .notes
                    .values()
                    .filter(|n| {
                        ["kind", "id"]
                            .iter()
                            .all(|k| q.get(*k).is_none_or(|v| n["target"][*k] == v.as_str()))
                    })
                    .collect();
                if op == "annotations" {
                    return Ok(json!(notes));
                }
                let id = q.get("id").context("缺少 id")?;
                let kind = q.get("kind").map(String::as_str).unwrap_or("unit");
                let mut scope = vec![json!({"kind":kind,"id":id})];
                let uid = if kind == "method" {
                    id.split('#').next().unwrap_or(id)
                } else {
                    id
                };
                if kind == "method" {
                    scope.push(json!({"kind":"unit","id":uid}));
                }
                if matches!(kind, "unit" | "method") {
                    for chain in items(data, "chains") {
                        if items(chain, "layers").iter().any(|l| l["unitId"] == uid) {
                            scope.push(json!({"kind":"chain","id":chain["id"]}));
                        }
                    }
                }
                let notes: Vec<_> = scope
                    .iter()
                    .filter_map(|t| store.notes.get(&note_key(t)))
                    .collect();
                let docs: Vec<_> = notes.iter().flat_map(|n| items(n, "docs")).collect();
                let skills: Vec<_> = notes.iter().flat_map(|n| items(n, "skills")).collect();
                Ok(
                    json!({"target":scope[0],"chainOfScope":scope,"annotations":notes,"docs":docs,"skills":skills}),
                )
            }
            "activity" => {
                let mut history: Vec<_> = store
                    .history
                    .iter()
                    .rev()
                    .filter(|row| {
                        ["actor", "action"]
                            .iter()
                            .all(|key| q.get(*key).is_none_or(|v| row[*key] == v.as_str()))
                            && q.get("target").is_none_or(|id| {
                                items(row, "items")
                                    .iter()
                                    .any(|i| i["target"] == id.as_str())
                            })
                    })
                    .collect();
                let total = history.len();
                history.truncate(q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(100));
                Ok(json!({"items":history,"total":total}))
            }
            _ => bail!("未知复核查询"),
        }
    }

    pub fn review_write(&self, op: &str, body: Value) -> Result<(Value, Value)> {
        self.record(op, body, false)
    }
    pub fn agent_review(&self, op: &str, body: Value) -> Result<Value> {
        self.record(op, body, true).map(|(response, _)| response)
    }
    fn record(&self, op: &str, mut body: Value, agent: bool) -> Result<(Value, Value)> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let mut data = self.raw()?;
        let mut store = self.repo.reviews(&self.root)?;
        let now = chrono::Utc::now().to_rfc3339();
        let mut changes = Vec::new();
        let mut seen = HashSet::new();
        let mut reverted = None;
        let mut actor = if agent { "agent" } else { "human" };
        let channel = if agent { "mcp" } else { "http" };
        let mut created = None;
        let op = if matches!(op, "annotations/doc" | "annotations/skill") {
            let target = &body["target"];
            ensure!(
                matches!(
                    target["kind"].as_str(),
                    Some("unit" | "chain" | "method" | "module")
                ) && target["id"].as_str().is_some_and(|s| !s.is_empty()),
                "无效标注目标"
            );
            let doc = op == "annotations/doc";
            let title = body[if doc { "title" } else { "id" }]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("请填写名称")?;
            ensure!(
                title.chars().count() <= 90 && !title.contains(['\n', '\r']),
                "名称过长或包含换行"
            );
            ensure!(
                doc || title
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')),
                "Skill ID 只能包含字母、数字、短横线和下划线"
            );
            let stem: String = title
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || matches!(c, '-' | '_') {
                        c
                    } else {
                        '-'
                    }
                })
                .collect();
            let content = body["content"].as_str().unwrap_or("");
            let text = if doc {
                format!("# {title}\n\n{content}\n")
            } else {
                let desc = body["description"].as_str().unwrap_or(title);
                format!(
                    "---\nname: {}\ndescription: {}\n---\n\n{content}\n",
                    json!(title),
                    json!(desc)
                )
            };
            let folder = if doc { "docs" } else { "skills" };
            let path = self.repo.create_asset(&self.root, folder, &stem, &text)?;
            let item = if doc {
                json!({"title":title,"pathOrUrl":path,"kind":body["kind"].as_str().unwrap_or("note")})
            } else {
                json!({"id":title,"path":path})
            };
            let mut list = store
                .notes
                .get(&note_key(target))
                .map(|n| items(n, folder).to_vec())
                .unwrap_or_default();
            list.push(item.clone());
            created = Some((if doc { "doc" } else { "skill" }, item, path));
            body = json!({"target":target,(folder):list});
            "annotations"
        } else {
            op
        };
        let (action, mut response) = match op {
            "classify/units" => {
                if agent {
                    for row in body["decisions"].as_array_mut().context("请提供裁决列表")? {
                        let fields = row.as_object_mut().context("无效的 Agent 裁决")?;
                        fields.insert("source".into(), json!("agent"));
                        fields.entry("confidence").or_insert(json!(0.95));
                        fields.entry("step").or_insert(json!("agent:classify"));
                    }
                }
                let decisions: Vec<Decision> = serde_json::from_value(body["decisions"].take())?;
                ensure!(!decisions.is_empty(), "缺少分类裁决");
                let units: HashMap<_, _> = items(&data, "units")
                    .iter()
                    .filter_map(|u| Some((u["id"].as_str()?, u)))
                    .collect();
                let mut fingerprints = HashMap::new();
                for mut d in decisions {
                    ensure!(d.valid(), "无效的分类或置信度");
                    let (id, &u) = units
                        .get_key_value(d.target.unit_id.as_str())
                        .context("未找到代码单元")?;
                    if let Some(name) = &d.target.method {
                        ensure!(d.role["category"] == "component", "方法分类必须指定层级");
                        ensure!(
                            items(u, "methods")
                                .iter()
                                .filter(|m| method_key(m) == name)
                                .count()
                                == 1,
                            "未找到唯一方法，重载方法请使用含参数类型的完整标识"
                        );
                    }
                    let fp = fingerprints
                        .entry(*id)
                        .or_insert_with(|| fingerprint(u))
                        .clone();
                    ensure!(!d.stale(&fp), "分类依据已变化，请重新复核");
                    if d.source == Author::Agent {
                        actor = "agent";
                    }
                    d.fingerprint = Some(fp);
                    d.decided_at = Some(now.clone());
                    let key = d.target.key();
                    ensure!(seen.insert(key.clone()), "同一批次包含重复目标");
                    let before = store.decisions.get(&key);
                    ensure!(
                        before.is_none_or(|old| d.replaces(old)),
                        "Agent 不可覆盖人工裁决"
                    );
                    changes.push(json!({"target":d.target.unit_id,"key":key,"before":before,"after":d,"confidence":d.confidence,"reason":d.extra.get("reason")}));
                    store.decisions.insert(key, d);
                }
                (
                    "classify.apply",
                    json!({"updated":changes.len(),"totalOverrides":store.decisions.len()}),
                )
            }
            "classify/revert" => {
                let targets: Vec<Target> = serde_json::from_value(body["targets"].clone())?;
                for t in targets {
                    let key = t.key();
                    if let Some(before) = store.decisions.remove(&key) {
                        ensure!(
                            !agent || before.source == Author::Agent,
                            "Agent 不可撤销人工裁决"
                        );
                        changes.push(
                            json!({"target":t.unit_id,"key":key,"before":before,"after":null}),
                        );
                    }
                }
                (
                    "classify.revert",
                    json!({"remaining":store.decisions.len()}),
                )
            }
            "annotations" | "annotations/remove" => {
                let target = if op == "annotations" {
                    &body["target"]
                } else {
                    &body
                };
                ensure!(
                    matches!(
                        target["kind"].as_str(),
                        Some("method" | "unit" | "chain" | "module")
                    ) && target["id"].as_str().is_some_and(|i| !i.is_empty()),
                    "无效标注目标"
                );
                let key = note_key(target);
                let before = store.notes.remove(&key);
                let after = if op == "annotations" {
                    let mut next = before.clone().unwrap_or(json!({}));
                    for (field, value) in body.as_object().context("无效标注")? {
                        next[field] = value.clone();
                    }
                    next["updatedAt"] = json!(now);
                    store.notes.insert(key.clone(), next.clone());
                    next
                } else {
                    Value::Null
                };
                if before.is_some() || !after.is_null() {
                    changes.push(
                        json!({"target":target["id"],"key":key,"before":before,"after":after}),
                    );
                }
                if op == "annotations" {
                    ("annotation.save", after)
                } else {
                    ("annotation.remove", json!({"removed":before.is_some()}))
                }
            }
            "activity/revert" => {
                let id = body["entryId"].as_str().context("缺少 entryId")?;
                let event = store
                    .history
                    .iter()
                    .find(|e| e["id"] == id)
                    .context("记录不存在")?;
                ensure!(
                    !store.history.iter().any(|e| e["revertedEntryId"] == id),
                    "该操作已撤销"
                );
                ensure!(
                    !agent || event["actor"] == "agent",
                    "Agent 不可撤销人工操作"
                );
                let action = event["action"].as_str().unwrap_or("");
                ensure!(
                    matches!(
                        action,
                        "classify.apply"
                            | "classify.revert"
                            | "annotation.save"
                            | "annotation.remove"
                    ),
                    "不支持该类型的撤销"
                );
                for item in items(event, "items") {
                    let key = item["key"].as_str().context("旧版操作缺少可验证的目标键")?;
                    let before = &item["before"];
                    if action.starts_with("classify.") {
                        ensure!(
                            json!(store.decisions.get(key)) == item["after"],
                            "目标已有更新，不能撤销"
                        );
                        if before.is_null() {
                            store.decisions.remove(key);
                        } else {
                            store
                                .decisions
                                .insert(key.into(), serde_json::from_value(before.clone())?);
                        }
                    } else {
                        ensure!(
                            json!(store.notes.get(key)) == item["after"],
                            "目标已有更新，不能撤销"
                        );
                        if before.is_null() {
                            store.notes.remove(key);
                        } else {
                            store.notes.insert(key.into(), before.clone());
                        }
                    }
                    changes.push(json!({"target":item["target"],"key":key,"before":item["after"],"after":before}));
                }
                ensure!(!changes.is_empty(), "无可撤销内容");
                reverted = Some(id.to_owned());
                (
                    "activity.revert",
                    json!({"restoredCount":changes.len(),"revertedEntry":event}),
                )
            }
            _ => bail!("未知写入操作"),
        };
        if !changes.is_empty() {
            let mut entry = json!({"id":format!("native-{}-{}",store.revision+1,now),"at":now,"actor":actor,"channel":channel,"action":action,
                "summary":format!("{action} · {} 项",changes.len()),"items":changes});
            if let Some(id) = reverted {
                entry["revertedEntryId"] = json!(id);
                response["auditEntry"] = entry.clone();
            }
            store.history.push(entry);
            self.repo.save_reviews(&self.root, &store)?;
        }
        overlay(&mut data, &store)?;
        crate::views::derive(&mut data, &self.config);
        if let Some((key, item, path)) = created {
            response = json!({"annotation":response,(key):item,"filePath":self.root.join(path)});
        }
        Ok((response, data))
    }
}
