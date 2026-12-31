//! Validate and apply a review in memory. The caller controls persistence.
use super::{note_key, Author, Decision, ReviewIssue, Reviews, Target};
use crate::incremental::fingerprint::{method, Evidence};
use crate::{
    enhancement::agent::{Producer, ProposalIndex},
    model::records::items,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;

pub fn apply(
    store: &mut Reviews,
    data: &Value,
    op: &str,
    mut body: Value,
    agent: bool,
    load_effective: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let now = chrono::Utc::now().to_rfc3339();
    let mut changes = Vec::new();
    let mut seen = HashSet::new();
    let mut reverted = None;
    let mut actor = if agent { "agent" } else { "human" };
    let channel = if agent { "mcp" } else { "http" };
    let (action, mut response) = match op {
        "review/responsibility" => {
            let chain = body["chainId"].as_str().context("缺少 chainId")?;
            let mid = body["methodId"].as_str().context("缺少 methodId")?;
            let (uid, key) = mid.rsplit_once('#').context("需要完整方法 ID")?;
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
            let current = load_effective()?;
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
                body["fingerprint"] == Evidence::new(data).write_guard(unit)
                    || method(unit, key).is_some_and(|fp| body["fingerprint"] == fp),
                ReviewIssue(
                    "stale_fingerprint",
                    "fingerprint".into(),
                    "codial_method_context"
                )
            );
            let method_fp = method(unit, key).context("方法不存在或标识不唯一")?;
            let target = json!({"kind":"responsibility","id":json!([chain,mid]).to_string()});
            let key = note_key(&target);
            let before = store.notes.get(&key);
            ensure!(
                !agent || before.is_none_or(|r| r["actor"] != "human"),
                ReviewIssue("human_locked", "methodId".into(), "codial_method_context")
            );
            if validate {
                return Ok(json!({"validateOnly":true,"validated":1,"updated":0}));
            }
            let after = json!({"target":target,"chainId":chain,"methodId":mid,"actor":actor,"role":role,"reason":reason,"fingerprint":method_fp,"updatedAt":now,"evidence":[{"kind":"method","id":mid}]});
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
                        return Err(anyhow::anyhow!("decisions[{index}].evidence 需要非空数组")
                            .context(issue(index, "evidence", "invalid_evidence")));
                    }
                    fields.insert("source".into(), json!("agent"));
                    fields.entry("confidence").or_insert(json!(0.95));
                    fields.entry("step").or_insert(json!("agent:classify"));
                }
            }
            let decisions = body["decisions"].take();
            let decisions = decisions
                .as_array()
                .filter(|a| !a.is_empty())
                .context(ReviewIssue(
                    "missing_decisions",
                    "decisions".into(),
                    "codial_classify_units",
                ))?;
            let mut proposals = ProposalIndex::new(data);
            let proofs = Evidence::new(data);
            for (index, row) in decisions.iter().enumerate() {
                let mut d: Decision = serde_json::from_value(row.clone()).with_context(|| {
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
                d.extra.remove("inheritedFrom");
                proofs.stamp(&mut d);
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
                return Ok(json!({"validateOnly":true,"validated":changes.len(),"updated":0}));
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
                    changes
                        .push(json!({"target":t.unit_id,"key":key,"before":before,"after":null}));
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
                changes
                    .push(json!({"target":target["id"],"key":key,"before":before,"after":after}));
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
                    let mut current = json!(store.decisions.get(key));
                    // A verified legacy baseline may have gained a server-owned stamp.
                    if item["after"].get("reviewFp").is_none() {
                        if let Some(obj) = current.as_object_mut() {
                            obj.remove("reviewFp");
                        }
                    }
                    ensure!(current == item["after"], "目标已有更新，不能撤销");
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
        if action == "classify.apply" {
            let receipts: Vec<_> = changes.iter()
                .filter(|c| c["after"]["target"]["method"].is_null())
                .filter_map(|c| c["target"].as_str())
                .flat_map(|id| data["reviewFeedback"][id].as_array().into_iter().flatten())
                .filter_map(|f| f["receipt"].as_str()).collect();
            if !receipts.is_empty() {
                entry["feedbackReceipts"] = json!(receipts);
                response["resolvedFeedbackTargets"] = json!(receipts.len());
            }
        }
        if let Some(id) = reverted {
            entry["revertedEntryId"] = json!(id);
            response["auditEntry"] = entry.clone();
        }
        store.history.push(entry);
    }
    Ok(response)
}
