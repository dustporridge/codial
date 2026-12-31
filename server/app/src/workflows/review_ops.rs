pub use codial_classifier::review::apply_overlay as overlay;

use super::{
    query::{items, Filters},
    Workspace,
};
use anyhow::{bail, ensure, Context, Result};
use codial_classifier::review::note_key;
use codial_classifier::review::overlay::{explain, queue};
use serde_json::{json, Value};
use std::collections::HashSet;

pub use codial_classifier::review::ReviewIssue;

pub use codial_classifier::CLASSIFY_EVIDENCE_KINDS;

// Feedback receipts live in the same audited transaction as the review.
// A target's ordinal is immutable even when identity projection renames it.
pub(super) fn project_feedback(data: &mut Value, ws: &Workspace, store: &codial_classifier::review::Reviews) {
    let mut feedback = super::projected_config(data,&ws.config).extra.get("layerFeedback").cloned().unwrap_or_else(|| json!([]));
    let mut pending = json!({});
    if let Some(rows) = feedback.as_array_mut().filter(|a| !a.is_empty()) {
        let reverted: HashSet<_> = store.history.iter().filter_map(|h| h["revertedEntryId"].as_str()).collect();
        let receipts: HashSet<_> = store.history.iter()
            .filter(|h| !h["id"].as_str().is_some_and(|id| reverted.contains(id)))
            .flat_map(|h| items(h,"feedbackReceipts")).filter_map(Value::as_str).collect();
        for f in rows {
            if f["status"] == "resolved" || f["toLayer"] != "L1" { continue; }
            let Some(id) = f["id"].as_str().map(str::to_owned) else {continue};
            let issue = f["issue"].clone();
            let Some(targets) = f["targets"].as_array_mut() else {continue};
            for (index,target) in targets.iter_mut().enumerate() {
                if target["kind"] != "unit" { continue; }
                let Some(unit) = target["id"].as_str() else { continue };
                let receipt = format!("{id}:{index}");
                if receipts.contains(receipt.as_str()) {
                    target["resolved"] = json!(true);
                } else {
                    if pending[unit].is_null() { pending[unit] = json!([]); }
                    pending[unit].as_array_mut().unwrap().push(json!({"id":id,"issue":issue,"receipt":receipt}));
                }
            }
            if targets.iter().all(|t|t["resolved"] == true) { f["status"] = json!("resolved"); }
        }
    }
    data["layerFeedback"] = feedback;
    data["reviewFeedback"] = pending;
}

impl Workspace {
    pub fn review_read(&self, op: &str, q: &Filters, data: &Value) -> Result<Value> {
        let store = codial_classifier::storage::reviews::load(&self.root)?;
        match op {
            "classify/queue" => {
                let feedback_units = codial_classifier::incremental::feedback_units(
                    data.get("layerFeedback"),
                );
                queue(data, &store, &feedback_units, q)
            }
            "classify/explain" => explain(
                &{let mut raw = self.raw()?; project_feedback(&mut raw,self,&store); raw},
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
        let mut store = codial_classifier::storage::reviews::load(&self.root)?;
        project_feedback(&mut data,self,&store);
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
            let path = codial_found::files::create_asset(&self.root, folder, &stem, &text)?;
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
        let history = store.history.len();
        let mut response = codial_classifier::review::decisions::apply(
            &mut store,
            &data,
            op,
            body,
            agent,
            || self.load(),
        )?;
        if response["validateOnly"] == true {
            return Ok((response, data));
        }
        if store.history.len() != history {
            codial_classifier::storage::reviews::save(&self.root, &store)?;
        }
        let data = super::snapshot::StaticSnapshot::new(data).project(self, &store)?;
        if let Some((key, item, path)) = created {
            response = json!({"annotation":response,(key):item,"filePath":self.root.join(path)});
        }
        Ok((response, data))
    }

    pub fn submit_layer_feedback(&self, args: Value, facts: &Value) -> Result<Value> {
        ensure!(!self.root.as_os_str().is_empty(), "请先打开工作区");
        if let Some(id) = args["resolveId"].as_str() {
            let resolution = args["resolution"].as_str().filter(|r| !r.trim().is_empty()).context("请说明处理结果")?;
            let mut cfg = super::projected_config(facts,&self.config).into_owned();
            let f = cfg.extra.get_mut("layerFeedback").and_then(Value::as_array_mut)
                .into_iter().flatten().find(|f| f["id"] == id && f["status"] == "open").context("反馈不存在或已处理")?;
            ensure!(f["toLayer"] != "L1" || items(f,"targets").iter().all(|t|t["kind"]!="unit"),"请提交对应的分类复核");
            f["resolution"] = json!(resolution);
            f["status"] = json!("resolved");
            f["resolvedAt"] = json!(chrono::Utc::now().to_rfc3339());
            codial_found::registration::save(&self.root, &self.config, &cfg)?;
            return Ok(json!({"resolved":id}));
        }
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
            ensure!(to_layer != "L1" || kind == "unit","L1 反馈需要单元目标");
            let ok = match kind {
                "unit" => unit_ids.contains(id),
                "chain" => chain_ids.contains(id),
                "module" => module_ids.contains(id),
                _ => false,
            };
            ensure!(ok, "反馈目标不存在：{kind}:{id}");
        }
        let mut cfg = super::projected_config(facts,&self.config).into_owned();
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
            "targets": targets.iter().map(|t|json!({"id":t["id"],"kind":t["kind"]})).collect::<Vec<_>>(),
            "issue": issue,
            "suggestion": args.get("suggestion").cloned().unwrap_or(Value::Null),
            "evidence": args.get("evidence").cloned().unwrap_or_else(|| json!([])),
            "status": "open",
            "createdAt": now
        });
        list.push(entry.clone());
        codial_found::registration::save(&self.root, &self.config, &cfg)?;
        Ok(json!({"recorded": true, "feedback": entry}))
    }
}
