mod overlay;

pub use overlay::overlay;

use crate::{
    query::{items, method_key, Filters},
    Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_domain::review::{fingerprint, note_key, Author, Decision, Target};
use overlay::{explain, queue};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
impl Workspace {
    pub fn review_read(&self, op: &str, q: &Filters, data: &Value) -> Result<Value> {
        let store = self.repo.reviews(&self.root)?;
        match op {
            "classify/queue" => {
                let feedback_units: HashSet<String> = self
                    .config
                    .extra
                    .get("layerFeedback")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|f| f["status"] != "resolved" && f["toLayer"] == "L1")
                    .flat_map(|f| items(f, "targets"))
                    .filter(|t| t["kind"] == "unit")
                    .filter_map(|t| t["id"].as_str().map(str::to_owned))
                    .collect();
                Ok(queue(data, &store, &feedback_units, q))
            }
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
                    if agent {
                        ensure!(
                            d.fingerprint
                                .as_deref()
                                .is_some_and(|s| !s.trim().is_empty()),
                            "Agent 提交分类裁决必须携带当前 fingerprint"
                        );
                        ensure!(
                            d.extra
                                .get("reason")
                                .and_then(Value::as_str)
                                .is_some_and(|s| !s.trim().is_empty()),
                            "Agent 提交分类裁决必须填写 reason"
                        );
                        let evs = d
                            .extra
                            .get("evidence")
                            .and_then(Value::as_array)
                            .context("Agent 提交分类裁决必须提供 evidence 证据数组")?;
                        ensure!(!evs.is_empty(), "evidence 证据数组不能为空");
                        for ev in evs {
                            let kind = ev["kind"].as_str().unwrap_or_default();
                            let eid = ev["id"].as_str().unwrap_or_default();
                            ensure!(
                                !kind.is_empty() && !eid.is_empty(),
                                "每条 evidence 必须包含非空 kind 与 id"
                            );
                            if kind == "unit" {
                                ensure!(
                                    units.contains_key(eid),
                                    "证据中引用的代码单元不存在：{eid}"
                                );
                            }
                        }
                    }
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

    pub fn submit_layer_feedback(&self, args: Value, facts: &Value) -> Result<Value> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        let from_layer = args["fromLayer"].as_str().context("请指定 fromLayer")?;
        let to_layer = args["toLayer"].as_str().context("请指定 toLayer")?;
        ensure!(
            matches!(from_layer, "L1" | "L2" | "L3" | "L4" | "L5"),
            "无效的 fromLayer：{from_layer}"
        );
        ensure!(
            matches!(to_layer, "L0" | "L1" | "L2" | "L3" | "L4"),
            "无效的 toLayer：{to_layer}"
        );
        let issue = args["issue"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .context("请填写问题描述 issue")?;
        let targets = args["targets"]
            .as_array()
            .filter(|a| !a.is_empty())
            .context("请提供至少一个 target")?;
        let unit_ids: HashSet<_> = items(facts, "units")
            .iter()
            .filter_map(|u| u["id"].as_str())
            .collect();
        let chain_ids: HashSet<_> = items(facts, "functionalChains")
            .iter()
            .filter_map(|c| c["id"].as_str())
            .collect();
        let module_ids: HashSet<_> = items(&facts["domains"], "domains")
            .iter()
            .filter_map(|m| m["id"].as_str())
            .collect();
        for t in targets {
            let kind = t["kind"].as_str().unwrap_or_default();
            let id = t["id"].as_str().unwrap_or_default();
            let ok = match kind {
                "unit" => unit_ids.contains(id),
                "chain" => chain_ids.contains(id),
                "module" => module_ids.contains(id),
                _ => false,
            };
            ensure!(ok, "反馈目标不存在：{kind}:{id}");
        }
        let mut cfg = self.config.clone();
        let list = cfg
            .extra
            .entry("layerFeedback".into())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .context("无效的 layerFeedback 存储")?;
        let now = chrono::Utc::now().to_rfc3339();
        let id = format!(
            "fb-{}",
            &blake3::hash(format!("{from_layer}:{to_layer}:{issue}:{now}").as_bytes()).to_hex()
                [..12]
        );
        let entry = json!({
            "id": id,
            "fromLayer": from_layer,
            "toLayer": to_layer,
            "targets": targets,
            "issue": issue,
            "suggestion": args.get("suggestion").cloned().unwrap_or(Value::Null),
            "evidence": args.get("evidence").cloned().unwrap_or_else(|| json!([])),
            "status": "open",
            "createdAt": now
        });
        list.push(entry.clone());
        self.repo.save(&self.root, &self.config, &cfg)?;
        Ok(json!({"recorded": true, "feedback": entry}))
    }
}
