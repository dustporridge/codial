mod overlay;

pub use overlay::overlay;

/// Query vocabulary shared by the HTTP and MCP adapters.
pub const QUEUE_REASONS: &[&str] = &[
    "upstream-feedback",
    "stale-override",
    "rule-conflict",
    "unclassified",
    "low-confidence",
    "conflicted-methods",
    "confirmed",
];

use crate::{
    query::{items, Filters},
    Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_domain::review::{fingerprint, note_key, Author, Decision, Target};
use overlay::{explain, queue};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Debug)]
pub struct ReviewIssue(pub &'static str, pub String, pub &'static str);
impl std::fmt::Display for ReviewIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} [{}] {}", self.1, self.0, self.2)
    }
}
impl std::error::Error for ReviewIssue {}

pub use crate::analysis::enhancement::CLASSIFY_EVIDENCE_KINDS;
use crate::analysis::enhancement::{Producer, ProposalIndex};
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
                queue(data, &store, &feedback_units, q)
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
        let data = self.raw()?;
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
            "review/responsibility" => {
                let chain = body["chainId"].as_str().context("缺少 chainId")?;
                let mid = body["methodId"].as_str().context("缺少 methodId")?;
                let (uid, _) = mid.rsplit_once('#').context("需要完整方法 ID")?;
                let role = body["role"].as_str().context("缺少 role")?;
                ensure!(matches!(role, "helper" | "core"), "仅支持 core / helper");
                let reason = body["reason"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .context("请填写复核理由")?;
                let validate = match body.get("validateOnly") {
                    None => false,
                    Some(Value::Bool(b)) => *b,
                    _ => bail!("validateOnly 必须为布尔值"),
                };
                let current = self.load()?;
                let f = items(&current, "functionalChains")
                    .iter()
                    .find(|f| f["id"] == chain)
                    .context("功能已变化")?;
                let member = f["methodResponsibilities"]
                    .get(mid)
                    .context("方法不属于该功能或标识不唯一")?;
                ensure!(
                    !matches!(
                        member["reason"].as_str(),
                        Some("feature_anchor" | "other_feature_anchor")
                    ),
                    "不能通过方法职责修改功能边界"
                );
                let unit = items(&current, "units")
                    .iter()
                    .find(|u| u["id"] == uid)
                    .context("单元不存在")?;
                ensure!(
                    body["fingerprint"] == fingerprint(unit),
                    ReviewIssue(
                        "stale_fingerprint",
                        "fingerprint".into(),
                        "codial_method_context"
                    )
                );
                let target = json!({"kind":"responsibility","id":json!([chain,mid]).to_string()});
                let key = note_key(&target);
                let before = store.notes.get(&key);
                ensure!(
                    !agent || before.is_none_or(|r| r["actor"] != "human"),
                    ReviewIssue("human_locked", "methodId".into(), "codial_method_context")
                );
                if validate {
                    return Ok((json!({"validateOnly":true,"validated":1,"updated":0}), data));
                }
                let after = json!({"target":target,"chainId":chain,"methodId":mid,"actor":actor,"role":role,"reason":reason,"fingerprint":body["fingerprint"],"updatedAt":now,"evidence":[{"kind":"method","id":mid}]});
                changes.push(json!({"target":mid,"key":key,"before":before,"after":after}));
                store.notes.insert(key, after);
                ("responsibility.apply", json!({"updated":1}))
            }
            "classify/units" => {
                let validate = match body.get("validateOnly") {
                    None => false,
                    Some(Value::Bool(v)) if agent => *v,
                    _ => {
                        return Err(ReviewIssue(
                            "invalid_argument",
                            "validateOnly".into(),
                            "codial_classify_units",
                        )
                        .into())
                    }
                };
                let issue = |index: usize, field: &str, code| {
                    ReviewIssue(
                        code,
                        format!("decisions[{index}].{field}"),
                        "codial_unit_digest",
                    )
                };
                if agent {
                    let rows = body["decisions"].as_array_mut().with_context(|| {
                        ReviewIssue(
                            "missing_decisions",
                            "decisions".into(),
                            "codial_classify_units",
                        )
                    })?;
                    for (index, row) in rows.iter_mut().enumerate() {
                        let fields = row.as_object_mut().with_context(|| {
                            ReviewIssue(
                                "invalid_decision",
                                format!("decisions[{index}]"),
                                "codial_classify_units",
                            )
                        })?;
                        if !fields.get("evidence").is_some_and(Value::is_array) {
                            return Err(anyhow::anyhow!(
                                "decisions[{index}].evidence 需要非空数组"
                            )
                            .context(issue(
                                index,
                                "evidence",
                                "invalid_evidence",
                            )));
                        }
                        fields.insert("source".into(), json!("agent"));
                        fields.entry("confidence").or_insert(json!(0.95));
                        fields.entry("step").or_insert(json!("agent:classify"));
                    }
                }
                let decisions = body["decisions"].take();
                let decisions =
                    decisions
                        .as_array()
                        .filter(|a| !a.is_empty())
                        .context(ReviewIssue(
                            "missing_decisions",
                            "decisions".into(),
                            "codial_classify_units",
                        ))?;
                let mut proposals = ProposalIndex::new(&data);
                for (index, row) in decisions.iter().enumerate() {
                    let mut d: Decision =
                        serde_json::from_value(row.clone()).with_context(|| {
                            ReviewIssue(
                                "invalid_decision",
                                format!("decisions[{index}]"),
                                "codial_classify_units",
                            )
                        })?;
                    let producer = if agent {
                        Producer::ExternalAgent
                    } else {
                        Producer::Manual
                    };
                    let fp = proposals.validate(&d, index, producer)?;
                    if d.source == Author::Model {
                        actor = "model";
                    } else if d.source == Author::Agent {
                        actor = "agent";
                    }
                    d.fingerprint = Some(fp);
                    d.decided_at = Some(now.clone());
                    let key = d.target.key();
                    ensure!(
                        seen.insert(key.clone()),
                        issue(index, "target", "duplicate_target")
                    );
                    let before = store.decisions.get(&key);
                    if before.is_some_and(|old| !d.replaces(old)) {
                        return Err(anyhow::anyhow!("Agent 不可覆盖人工裁决").context(issue(
                            index,
                            "target",
                            "human_locked",
                        )));
                    }
                    changes.push(json!({"target":d.target.unit_id,"key":key,"before":before,"after":d,"confidence":d.confidence,"reason":d.extra.get("reason")}));
                    store.decisions.insert(key, d);
                }
                if validate {
                    return Ok((
                        json!({"validateOnly":true,"validated":changes.len(),"updated":0}),
                        data,
                    ));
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
                            !agent || before.source != Author::Human,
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
                            | "responsibility.apply"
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
        let data = crate::analysis::StaticSnapshot::new(data).project(self, &store)?;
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
