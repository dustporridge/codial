use crate::incremental::planning::{assignment, owners, Assignment};
use crate::planning::BusinessModule as Module;
use crate::{
    model::records::method_compact,
    model::records::{items, method_key},
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

fn digest(value: &Value) -> String {
    blake3::hash(value.to_string().as_bytes()).to_hex()[..32].to_owned()
}

fn chain_quality(fc: &Value, units: &HashMap<&str, &Value>) -> Value {
    let mut unclassified = 0usize;
    let mut low_confidence = 0usize;
    let mut unresolved_calls = 0usize;
    let mut seen_units = HashSet::new();
    let mut inspect_unit = |uid: &str| {
        if !seen_units.insert(uid.to_owned()) {
            return;
        }
        let Some(u) = units.get(uid) else { return };
        if u["role"]["category"] == "unclassified" {
            unclassified += 1;
        } else if matches!(
            u["role"]["roleSource"].as_str(),
            Some("name" | "guess" | "framework-hint")
        ) {
            low_confidence += 1;
        }
        for m in items(u, "methods") {
            for c in items(m, "calls") {
                if c["resolution"].as_str() == Some("unresolved") {
                    unresolved_calls += 1;
                }
            }
        }
    };
    if let Some(uid) = fc["anchorUnitId"].as_str() {
        inspect_unit(uid);
    }
    for uid in items(fc, "unitIds").iter().filter_map(Value::as_str) {
        inspect_unit(uid);
    }
    json!({
        "unclassifiedUnits": unclassified,
        "lowConfidenceUnits": low_confidence,
        "unresolvedCalls": unresolved_calls
    })
}

fn anchor_method_digest(fc: &Value, units: &HashMap<&str, &Value>) -> Value {
    let Some(uid) = fc["anchorUnitId"].as_str() else {
        return Value::Null;
    };
    let Some(u) = units.get(uid) else {
        return Value::Null;
    };
    let anchor = fc["anchorMethod"].as_str().unwrap_or_default();
    let Some(m) = items(u, "methods")
        .iter()
        .find(|m| method_key(m) == anchor || m["name"] == anchor)
    else {
        return Value::Null;
    };
    method_compact(m)
}

struct Snapshot<'a> {
    project: &'a str,
    chains: BTreeMap<&'a str, &'a Value>,
    units: HashMap<&'a str, &'a Value>,
    confirmed: &'a [Value],
    revision: String,
    l1_revision: String,
}

impl Snapshot<'_> {
    fn validate_evidence(&self, modules: &[Module]) -> Result<()> {
        let mut table_keys = HashSet::new();
        for fc in self.chains.values() {
            for t in items(fc, "directTables") {
                if let Some(s) = t.as_str() {
                    table_keys.insert(s);
                } else if let Some(s) = t["key"].as_str() {
                    table_keys.insert(s);
                }
            }
        }
        for m in modules {
            ensure!(
                !m.evidence.is_empty(),
                "模块 `{}` 必须提供至少一条可校验的 evidence（chain / unit / table）",
                m.id
            );
            for ev in &m.evidence {
                let valid = match ev.kind.as_str() {
                    "chain" | "feature" => self.chains.contains_key(ev.id.as_str()),
                    "unit" => self.units.contains_key(ev.id.as_str()),
                    "table" => table_keys.contains(ev.id.as_str()),
                    _ => false,
                };
                ensure!(
                    valid,
                    "模块 `{}` 引用了无效证据：{}:{}",
                    m.id,
                    ev.kind,
                    ev.id
                );
            }
        }
        Ok(())
    }

    // Only submitted chains move. Other projects, untouched chains and manual
    // decisions must survive even when a project is planned in several batches.
    fn merge(&self, modules: &[Module]) -> Result<Vec<Value>> {
        ensure!(!modules.is_empty(), "请提供至少一个模块");
        let mut ids = HashSet::new();
        let mut moved = HashSet::new();
        for m in modules {
            ensure!(
                [&m.id, &m.name, &m.summary, &m.rationale]
                    .iter()
                    .all(|s| !s.trim().is_empty()),
                "模块 ID、名称、说明、理由不能为空"
            );
            ensure!(
                m.id.trim() == m.id && !m.id.starts_with("auto:") && ids.insert(m.id.as_str()),
                "模块 ID 重复或已保留：{}",
                m.id
            );
            ensure!(!m.chain_ids.is_empty(), "模块必须包含功能链路");
            for a in &m.chain_ids {
                ensure!(!a.name.trim().is_empty(), "功能名称不能为空");
                ensure!(
                    self.chains.contains_key(a.chain_id.as_str()),
                    "链路不存在或不属于当前工程：{}",
                    a.chain_id
                );
                ensure!(
                    moved.insert(a.chain_id.as_str()),
                    "同一链路只能有一个主模块：{}",
                    a.chain_id
                );
            }
        }
        let mut result = Vec::new();
        let mut retained = HashMap::new();
        for old in self.confirmed {
            let id = old["id"].as_str().context("缺少原模块 ID")?;
            let updating = ids.contains(id);
            if old["projectId"] != self.project
                || old["confirmedBy"] != "agent"
                || old["locked"] == true
            {
                ensure!(!updating, "模块 ID 已被其他工程或人工模块占用：{id}");
                ensure!(
                    !items(old, "chainIds")
                        .iter()
                        .any(|a| moved.contains(a["chainId"].as_str().unwrap_or_default())),
                    "不可移动人工确认的链路：{id}"
                );
                result.push(old.clone());
                continue;
            }
            let mut row = old.clone();
            let links = row["chainIds"].as_array_mut().context("原模块缺少链路")?;
            links.retain(|a| !moved.contains(a["chainId"].as_str().unwrap_or_default()));
            if updating {
                retained.insert(id, std::mem::take(links));
            } else if !links.is_empty() {
                result.push(row);
            }
        }
        let now = chrono::Utc::now().to_rfc3339();
        for m in modules {
            let mut row = json!(m);
            row["projectId"] = json!(self.project);
            row["status"] = json!("confirmed");
            row["confirmedBy"] = json!("agent");
            row["confirmedAt"] = json!(now);
            let links = row["chainIds"].as_array_mut().unwrap();
            for link in links.iter_mut() {
                link["belong"] = json!("primary");
                let fc = self.chains[link["chainId"].as_str().unwrap()];
                crate::incremental::chains::stamp(link, fc);
            }
            links.extend(retained.remove(m.id.as_str()).unwrap_or_default());
            result.push(row);
        }
        Ok(result)
    }

    fn chain_digests(&self, modules: &[Module]) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for m in modules {
            for a in &m.chain_ids {
                if let Some(fc) = self.chains.get(a.chain_id.as_str()) {
                    out.insert(a.chain_id.clone(), digest(fc));
                }
            }
        }
        out
    }
}

pub fn plan(
    project: &str,
    facts: &Value,
    extra: &mut BTreeMap<String, Value>,
    op: &str,
    args: &Value,
) -> Result<Value> {
    let chains: BTreeMap<_, _> = items(facts, "functionalChains")
        .iter()
        .filter(|fc| fc["projectId"] == project)
        .filter_map(|fc| Some((fc["id"].as_str()?, fc)))
        .collect();
    let units: HashMap<_, _> = items(facts, "units")
        .iter()
        .filter(|u| u["projectId"] == project)
        .filter_map(|u| Some((u["id"].as_str()?, u)))
        .collect();
    let l1_roles: BTreeMap<&str, &Value> = units.iter().map(|(id, u)| (*id, &u["role"])).collect();
    let l1_revision = digest(&json!(l1_roles));
    let previous = extra.clone();
    let confirmed = previous
        .get("modules")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let local: Vec<_> = confirmed
        .iter()
        .filter(|m| m["projectId"] == project)
        .collect();
    let revision = digest(&json!([project, l1_revision, chains, local]));
    let snap = Snapshot {
        project,
        chains,
        units,
        confirmed,
        revision,
        l1_revision,
    };
    let pending = previous.get("moduleDrafts").and_then(|v| v.get(project));
    if op == "module_plan_cleanup" {
        ensure!(args["revision"] == snap.revision,"规划版本已变更，请重新获取上下文");
        let requested = items(args, "links");
        ensure!(!requested.is_empty(),"请指定要归档的失效引用");
        let mut keys = HashSet::new();
        for link in requested {
            let mid = link["moduleId"].as_str().context("缺少 moduleId")?;
            let id = link["chainId"].as_str().context("缺少 chainId")?;
            ensure!(!id.is_empty() && !snap.chains.contains_key(id) && keys.insert((mid,id)), "链路仍有效或重复");
        }
        let mut retained = Vec::new();
        let mut archived = Vec::new();
        for mut m in confirmed.iter().cloned() {
            let mid = m["id"].as_str().unwrap_or_default().to_owned();
            if m["projectId"] == project && m["confirmedBy"] == "agent" && m["locked"] != true {
                let removed: Vec<_> = items(&m,"chainIds").iter().filter(|l|
                    keys.contains(&(mid.as_str(),l["chainId"].as_str().unwrap_or_default()))
                ).cloned().collect();
                if !removed.is_empty() {
                    let mut archive = m.clone();
                    archive["chainIds"] = json!(removed);
                    archived.push(archive);
                    let links = m["chainIds"].as_array_mut().unwrap();
                    links.retain(|l|!removed.contains(l));
                    if links.is_empty() { continue; }
                }
            }
            retained.push(m);
        }
        let count: usize = archived.iter().map(|m|items(m,"chainIds").len()).sum();
        ensure!(count == requested.len(),"存在无效或人工锁定的模块引用");
        extra.entry("moduleArchive".into()).or_insert_with(||json!([])).as_array_mut().context("无效归档")?
            .push(json!({"revision":snap.revision,"at":chrono::Utc::now().to_rfc3339(),"modules":archived}));
        extra.insert("modules".into(),json!(retained));
        return Ok(json!({"archived":count}));
    }
    if op == "module_plan_context" {
        let number = |k: &str, default: u64| -> Result<usize> {
            Ok(match args.get(k) {
                Some(v) => v.as_u64().context("分页参数必须为非负整数")?,
                None => default,
            } as usize)
        };
        let offset = number("offset", 0)?;
        let limit = number("limit", 25)?;
        ensure!((1..=60).contains(&limit), "limit 范围为 1 到 60");
        let filter_mode = args["filter"].as_str().unwrap_or("all");
        let owners = owners(facts);
        let proposed: HashMap<_, _> = pending
            .into_iter()
            .flat_map(|p| items(p, "modules"))
            .flat_map(|m| {
                items(m, "chainIds")
                    .iter()
                    .filter_map(move |a| Some((a["chainId"].as_str()?, (m, a))))
            })
            .collect();

        let mut ranked: Vec<(u8, &str, Value)> = Vec::new();
        for (&id, &fc) in &snap.chains {
            let current_owner = owners.get(&(project, id));
            let state = assignment(current_owner, fc);
            let is_auto = matches!(state, Assignment::Unassigned);
            let changed = matches!(state, Assignment::Changed { locked: false });
            let is_unassigned = current_owner.is_none();
            match filter_mode {
                "unassigned" if !is_unassigned => continue,
                "auto" if !is_auto => continue,
                "changed" if !changed => continue,
                "pending" if !is_auto && !changed => continue,
                _ => {}
            }
            let quality = chain_quality(fc, &snap.units);
            let has_quality_issue = quality["unclassifiedUnits"].as_u64().unwrap_or(0) > 0
                || quality["lowConfidenceUnits"].as_u64().unwrap_or(0) > 0;
            let priority = if is_unassigned {
                0u8
            } else if is_auto {
                1u8
            } else if has_quality_issue {
                2u8
            } else {
                3u8
            };
            let current = current_owner.map(|(m, a)| {
                json!({
                    "id": m["id"],
                    "name": m["name"],
                    "status": m["status"],
                    "locked": m["confirmedBy"] != "agent" || m["locked"]==true,
                    "featureName": a["name"],
                    "group": a["group"]
                })
            });
            let change = proposed.get(id).map(|(m, a)| {
                json!({
                    "id": m["id"],
                    "name": m["name"],
                    "featureName": a["name"],
                    "group": a["group"]
                })
            });
            let entries: Vec<_> = items(fc, "entries")
                .iter()
                .filter(|e| e["indirect"] != true)
                .collect();
            let row = json!({
                "chainId": id,
                "reasonTag":match state{
                    Assignment::Changed{..}=>"boundary-changed",
                    Assignment::Drifted=>"topology-drift",
                    Assignment::Unassigned=>"unassigned",
                    Assignment::Inherited=>"inherited",
                    Assignment::Confirmed=>"confirmed",
                },
                "label": fc["label"],
                "anchorUnitId": fc["anchorUnitId"],
                "anchorMethod": fc["anchorMethod"],
                "anchorMethodDigest": anchor_method_digest(fc, &snap.units),
                "directEntries": entries,
                "directTables": fc["directTables"],
                "calledChainIds": fc["calledChainIds"],
                "quality": quality,
                "current": current,
                "proposed": change
            });
            ranked.push((priority, id, row));
        }
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        let total = ranked.len();
        let end = (offset + limit).min(total);
        let rows: Vec<Value> = ranked
            .into_iter()
            .skip(offset)
            .take(end.saturating_sub(offset))
            .map(|(_, _, r)| r)
            .collect();
        let draft = pending.map(|p| {
            let modules: Vec<_> = items(p, "modules")
                .iter()
                .map(|m| {
                    json!({
                        "id": m["id"],
                        "name": m["name"],
                        "rationale": m["rationale"],
                        "summary": m["summary"],
                        "count": items(m, "chainIds").len()
                    })
                })
                .collect();
            json!({
                "proposalId": p["proposalId"],
                "stale": p["revision"] != snap.revision,
                "modules": modules
            })
        });
        let mut out = json!({
            "projectId": project,
            "revision": snap.revision,
            "l1Revision": snap.l1_revision,
            "total": total,
            "nextOffset": (end < total).then_some(end),
            "chains": rows,
            "pending": draft
        });
        if offset == 0 {
            let unclassified = snap
                .units
                .values()
                .filter(|u| u["role"]["category"] == "unclassified")
                .count();
            let low_conf = snap
                .units
                .values()
                .filter(|u| {
                    matches!(
                        u["role"]["roleSource"].as_str(),
                        Some("name" | "guess" | "framework-hint")
                    )
                })
                .count();
            let existing_modules: Vec<Value> = items(&facts["domains"], "domains")
                .iter()
                .filter(|m| m["projectId"] == project)
                .map(|m| {
                    json!({
                        "id": m["id"],
                        "name": m["name"],
                        "summary": m["summary"],
                        "status": m["status"],
                        "chainCount": items(m, "chainIds").len()
                    })
                })
                .collect();
            out["l1Health"] = json!({
                "totalUnits": snap.units.len(),
                "unclassified": unclassified,
                "lowConfidence": low_conf
            });
            out["existingModules"] = json!(existing_modules);
            let mut cleanup = vec![];
            for m in local {
                for link in items(m,"chainIds") {
                    if link["chainId"].as_str().is_some_and(|id| !id.is_empty() && !snap.chains.contains_key(id)) {
                        cleanup.push(json!({"moduleId":m["id"],"chainId":link["chainId"],
                            "locked": m["confirmedBy"] != "agent" || m["locked"] == true}));
                    }
                }
            }
            out["staleLinks"] = json!(cleanup);
        }
        return Ok(out);
    }

    let drafts = extra
        .entry("moduleDrafts".into())
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("无效的模块草稿")?;
    let response = match op {
        "module_plan_propose" => {
            ensure!(
                args["revision"] == snap.revision,
                "工程已变化，请重新读取规划上下文"
            );
            let modules: Vec<Module> = serde_json::from_value(args["modules"].clone())?;
            snap.validate_evidence(&modules)?;
            let merged = snap.merge(&modules)?;
            let proposal = digest(&json!([snap.revision, modules]));
            let assigned: usize = modules.iter().map(|m| m.chain_ids.len()).sum();
            if args["apply"] == true {
                drafts.remove(project);
                extra.insert("modules".into(), json!(merged));
                json!({
                    "projectId": project,
                    "proposalId": proposal,
                    "applied": true,
                    "moduleCount": modules.len(),
                    "assigned": assigned
                })
            } else {
                let chain_digests = snap.chain_digests(&modules);
                drafts.insert(
                    project.to_owned(),
                    json!({
                        "revision": snap.revision,
                        "l1Revision": snap.l1_revision,
                        "proposalId": proposal,
                        "chainDigests": chain_digests,
                        "modules": modules
                    }),
                );
                json!({
                    "projectId": project,
                    "proposalId": proposal,
                    "applied": false,
                    "moduleCount": modules.len(),
                    "assigned": assigned
                })
            }
        }
        "module_plan_discard" => {
            let draft = drafts.get(project).context("没有待确认提案")?;
            ensure!(
                args["proposalId"] == draft["proposalId"],
                "提案已替换，请刷新"
            );
            drafts.remove(project);
            json!({"discarded":true})
        }
        "module_plan_apply" => {
            let draft = pending.context("当前工程没有待应用的提案")?;
            ensure!(
                args["proposalId"] == draft["proposalId"],
                "提案已替换，请重新核对 proposalId"
            );
            let modules: Vec<Module> = serde_json::from_value(draft["modules"].clone())?;
            ensure!(
                draft["proposalId"] == digest(&json!([draft["revision"], modules])),
                "提案内容已变化"
            );
            // Object-level conflict check: allow applying if untouched chains changed,
            // only reject if any chain referenced by this proposal changed or disappeared.
            if draft["revision"] != snap.revision {
                let saved_digests = draft["chainDigests"]
                    .as_object()
                    .context("提案缺少对象级摘要，请重新规划")?;
                for (cid, old_hash) in saved_digests {
                    let current_fc = snap
                        .chains
                        .get(cid.as_str())
                        .with_context(|| format!("提案涉及的功能链路已不存在：{cid}"))?;
                    ensure!(
                        old_hash.as_str() == Some(digest(current_fc).as_str()),
                        "提案涉及的功能链路 `{cid}` 已变化，请重新规划"
                    );
                }
            }
            let merged = snap.merge(&modules)?;
            drafts.remove(project);
            extra.insert("modules".into(), json!(merged));
            json!({
                "projectId": project,
                "applied": true,
                "proposalId": draft["proposalId"],
                "updatedModules": modules.len()
            })
        }
        _ => anyhow::bail!("未知模块规划操作"),
    };
    Ok(response)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_plan_protects_other_projects_and_manual_assignments() {
        let saved = json!([
            {"id":"locked","projectId":"p","confirmedBy":"human","chainIds":[{"chainId":"a"}]},
            {"id":"other","projectId":"q","confirmedBy":"agent","chainIds":[{"chainId":"x"}]},
            {"id":"old","projectId":"p","confirmedBy":"agent","chainIds":[{"chainId":"b"},{"chainId":"c"}]}
        ]);
        let snap = Snapshot {
            project: "p",
            revision: String::new(),
            l1_revision: String::new(),
            units: HashMap::new(),
            confirmed: saved.as_array().unwrap(),
            chains: BTreeMap::from([
                ("a", &Value::Null),
                ("b", &Value::Null),
                ("c", &Value::Null),
            ]),
        };
        let plan = |id: &str, chain: &str| -> Module {
            serde_json::from_value(json!({
                "id": id,
                "name": "业务",
                "summary": "说明",
                "rationale": "依据",
                "chainIds": [{"chainId": chain, "name": "功能"}],
                "evidence": [{"kind": "chain", "id": chain}]
            }))
            .unwrap()
        };
        for (id, chain) in [
            ("other", "b"),
            ("locked", "b"),
            ("new", "a"),
            ("new", "x"),
            ("auto:p", "c"),
        ] {
            assert!(snap.merge(&[plan(id, chain)]).is_err());
        }
        assert!(snap.merge(&[plan("one", "b"), plan("two", "b")]).is_err());
        let rows = snap.merge(&[plan("new", "b")]).unwrap();
        assert_eq!(&rows[..2], &snap.confirmed[..2]);
        assert_eq!(rows[2]["chainIds"], json!([{"chainId":"c"}]));
        assert_eq!(rows[3]["chainIds"][0]["chainId"], "b");
        let updated = snap.merge(&[plan("old", "b")]).unwrap();
        assert_eq!(items(&updated[2], "chainIds").len(), 2);
    }
}
