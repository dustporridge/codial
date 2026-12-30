//! Cross-project business domains reference existing modules without changing L3 ownership.

use crate::incremental::DomainChanges;
use crate::model::records::items;
pub use crate::planning::EvidenceRef;
use crate::planning::{BusinessDomain as Domain, DomainMember as Member};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};

fn digest(v: &Value) -> String {
    blake3::hash(v.to_string().as_bytes()).to_hex()[..32].to_owned()
}

pub(crate) fn l3_completion(g: &Value) -> Vec<Value> {
    let mut per_project: HashMap<&str, (usize, usize)> = HashMap::new();
    for p in items(g, "projects") {
        if let Some(pid) = p["id"].as_str() {
            per_project.entry(pid).or_insert((0, 0));
        }
    }
    for m in items(g, "modules") {
        let pid = m["projectId"].as_str().unwrap_or_default();
        let entry = per_project.entry(pid).or_insert((0, 0));
        if m["id"].as_str().is_some_and(|id| id.starts_with("auto:")) {
            entry.1 += 1;
        } else {
            entry.0 += 1;
        }
    }
    let mut rows: Vec<_> = per_project
        .into_iter()
        .map(|(pid, (confirmed, auto))| {
            json!({
                "projectId": pid,
                "confirmedModules": confirmed,
                "autoModules": auto,
                "totalModules": confirmed + auto
            })
        })
        .collect();
    rows.sort_by(|a, b| a["projectId"].as_str().cmp(&b["projectId"].as_str()));
    rows
}

fn filter_domains_for_projects(
    domains: &[Value],
    valid_projects: &HashSet<&str>,
) -> (Vec<Value>, bool) {
    let mut out = Vec::with_capacity(domains.len());
    let mut changed = false;
    for raw in domains {
        let mut d = raw.clone();
        let mut removed_projects = HashSet::new();
        let mut removed_modules = HashSet::new();
        let orig_members = items(&d, "members").len();
        if let Some(members) = d["members"].as_array_mut() {
            members.retain(|m| {
                let pid = m["projectId"].as_str().unwrap_or_default();
                let keep = valid_projects.contains(pid);
                if !keep {
                    if !pid.is_empty() {
                        removed_projects.insert(pid.to_owned());
                    }
                    if let Some(mid) = m["moduleId"].as_str() {
                        removed_modules.insert(mid.to_owned());
                    }
                }
                keep
            });
        }
        let after_members = items(&d, "members");
        let member_removed = after_members.len() != orig_members;
        let has_core = after_members
            .iter()
            .any(|m| m["role"].as_str().unwrap_or("core") != "support");
        if after_members.is_empty() || !has_core {
            changed = true;
            continue;
        }
        if member_removed {
            changed = true;
            if let Some(evs) = d["evidence"].as_array_mut() {
                evs.retain(|ev| {
                    let id = ev["id"].as_str().unwrap_or_default();
                    if removed_modules.contains(id) {
                        return false;
                    }
                    !removed_projects.iter().any(|pid| {
                        id.starts_with(&format!("{pid}:"))
                            || id.starts_with(&format!("fc:{pid}:"))
                            || id.starts_with(&format!("auto:{pid}:"))
                    })
                });
            }
            d["dirty"] = json!(true);
        }
        out.push(d);
    }
    (out, changed)
}

fn draft_references_removed_project(draft: &Value, valid_projects: &HashSet<&str>) -> bool {
    items(draft, "domains").iter().any(|d| {
        items(d, "members").iter().any(|m| {
            let pid = m["projectId"].as_str().unwrap_or_default();
            !valid_projects.contains(pid)
        })
    })
}

/// Remove references to deleted projects from persisted business domains and drafts.
/// Domains that lose all `core` members are removed automatically; surviving domains
/// that lost members are marked `dirty: true`.
pub fn prune_projects(extra: &mut BTreeMap<String, Value>, valid_projects: &HashSet<&str>) -> bool {
    let mut changed = false;
    if let Some(domains) = extra
        .get("businessDomains")
        .and_then(Value::as_array)
        .cloned()
    {
        let (filtered, mutated) = filter_domains_for_projects(&domains, valid_projects);
        if mutated {
            extra.insert("businessDomains".into(), json!(filtered));
            changed = true;
        }
    }
    if let Some(draft) = extra.get("businessDomainDraft") {
        if draft_references_removed_project(draft, valid_projects) {
            extra.remove("businessDomainDraft");
            changed = true;
        }
    }
    changed
}

pub fn decorate(mut g: Value, extra: &BTreeMap<String, Value>, no_projects: bool) -> Value {
    let valid_owned: HashSet<String> = items(&g, "projects")
        .iter()
        .filter_map(|p| p["id"].as_str().map(str::to_owned))
        .collect();
    let valid_projects: HashSet<&str> = valid_owned.iter().map(String::as_str).collect();
    let raw_domains = extra
        .get("businessDomains")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let (domains, _) = if valid_projects.is_empty() && no_projects {
        (raw_domains.to_vec(), false)
    } else {
        filter_domains_for_projects(raw_domains, &valid_projects)
    };
    g["businessDomains"] = json!(domains);
    crate::incremental::domains::detect(&mut g, extra);
    g["l3Completion"] = json!(l3_completion(&g));
    let revision = digest(&g);
    g["revision"] = json!(revision);
    if let Some(p) = extra.get("businessDomainDraft") {
        let stale_project =
            !valid_projects.is_empty() && draft_references_removed_project(p, &valid_projects);
        if !stale_project {
            g["pending"] = p.clone();
            g["pending"]["stale"] = json!(p["revision"] != revision);
        }
    }
    g
}

fn validate_evidence(g: &Value, evidence: &[EvidenceRef]) -> Result<()> {
    ensure!(!evidence.is_empty(), "请提供至少一条可校验的证据 ID");
    let module_ids: HashSet<_> = items(g, "modules")
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    let feature_ids: HashSet<_> = items(g, "modules")
        .iter()
        .flat_map(|m| items(m, "features"))
        .filter_map(|f| f["id"].as_str())
        .collect();
    let edge_ids: HashSet<_> = items(g, "edges")
        .iter()
        .filter_map(|e| e["id"].as_str())
        .collect();
    let exit_ids: HashSet<_> = items(g, "edges")
        .iter()
        .filter_map(|e| e["exitId"].as_str())
        .filter(|s| !s.is_empty())
        .collect();
    for ev in evidence {
        let valid = match ev.kind.as_str() {
            "module" => module_ids.contains(ev.id.as_str()),
            "feature" | "chain" => feature_ids.contains(ev.id.as_str()),
            "edge" | "contract" => {
                edge_ids.contains(ev.id.as_str()) || exit_ids.contains(ev.id.as_str())
            }
            _ => false,
        };
        ensure!(
            valid,
            "无效的业务域证据：{}:{}（必须引用当前快照中存在的模块、功能或契约 ID）",
            ev.kind,
            ev.id
        );
    }
    Ok(())
}

fn validate_core_uniqueness(g: &Value, merged_domains: &[Value]) -> Result<()> {
    let modules: HashMap<_, _> = items(g, "modules")
        .iter()
        .map(|m| (m["id"].as_str().unwrap_or_default(), m))
        .collect();
    let mut core_owners: HashMap<(String, String), String> = HashMap::new();
    for d in merged_domains {
        let dom_id = d["id"].as_str().unwrap_or_default();
        let dom_name = d["name"].as_str().unwrap_or(dom_id);
        for m in items(d, "members") {
            let role = m["role"].as_str().unwrap_or("core");
            if role != "core" {
                continue;
            }
            let pid = m["projectId"].as_str().unwrap_or_default();
            let mid = m["moduleId"].as_str().unwrap_or_default();
            let Some(module) = modules.get(mid) else {
                continue;
            };
            let feature_ids: Vec<&str> = if m["scope"] == "selected" {
                items(m, "chainIds")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect()
            } else {
                items(module, "features")
                    .iter()
                    .filter_map(|f| f["id"].as_str())
                    .collect()
            };
            for fid in feature_ids {
                if let Some(prev) =
                    core_owners.insert((pid.to_owned(), fid.to_owned()), dom_name.to_owned())
                {
                    bail!(
                        "功能 `{fid}` 已作为主成员归属业务域「{prev}」，在「{dom_name}」中请将 role 设为 support"
                    );
                }
            }
        }
    }
    Ok(())
}

fn validate_scope(module: &Value, m: &Member) -> Result<()> {
    let features: HashSet<_> = items(module, "features")
        .iter()
        .filter_map(|f| f["id"].as_str())
        .collect();
    let mut selected = HashSet::new();
    ensure!(
        match m.scope.as_str() {
            "all" => m.chain_ids.is_empty(),
            "selected" =>
                !m.chain_ids.is_empty()
                    && m.chain_ids
                        .iter()
                        .all(|id| features.contains(id.as_str()) && selected.insert(id)),
            _ => false,
        },
        "成员范围无效，功能必须归属所选模块且不能重复"
    );
    Ok(())
}

fn validate(g: &Value, raw: &Value, agent: bool) -> Result<Value> {
    let domains: Vec<Domain> = serde_json::from_value(raw.clone())?;
    ensure!(!domains.is_empty(), "至少需要一个业务域");
    let modules: HashMap<_, _> = items(g, "modules")
        .iter()
        .map(|m| (m["id"].as_str().unwrap_or_default(), m))
        .collect();
    let mut ids = HashSet::new();
    for d in &domains {
        ensure!(
            !d.id.trim().is_empty() && d.id.trim() == d.id && ids.insert(&d.id),
            "业务域 ID 重复或为空"
        );
        ensure!(
            !d.name.trim().is_empty() && !d.members.is_empty(),
            "请填写业务域名称并选择模块"
        );
        if agent {
            ensure!(
                !d.rationale.trim().is_empty() && !d.summary.trim().is_empty(),
                "请提供业务域说明和归纳依据"
            );
            validate_evidence(g, &d.evidence)?;
            ensure!(
                !items(g, "businessDomains")
                    .iter()
                    .any(|v| v["id"] == d.id && v["confirmedBy"] != "agent"),
                "不可覆盖人工业务域 {}",
                d.name
            );
        }
        let mut seen = HashSet::new();
        for m in &d.members {
            if agent {
                ensure!(
                    !m.module_id.starts_with("auto:"),
                    "业务域提案不可引用未确认的自动模块 `{}`，请先完成该工程的 L3 业务模块规划",
                    m.module_id
                );
            }
            ensure!(
                matches!(m.role.as_str(), "core" | "support"),
                "成员角色无效：{}（仅支持 core 或 support）",
                m.role
            );
            let module = modules
                .get(m.module_id.as_str())
                .context("模块不存在，请刷新")?;
            ensure!(
                module["projectId"] == m.project_id && seen.insert(&m.module_id),
                "模块重复或工程不匹配"
            );
            validate_scope(module, m)?;
        }
    }
    Ok(serde_json::to_value(domains)?)
}

fn merge_domains(existing: &[Value], incoming: &Value, by: &str) -> Vec<Value> {
    let mut merged = existing.to_vec();
    for d in incoming.as_array().cloned().unwrap_or_default() {
        let mut d = d;
        d["confirmedBy"] = json!(by);
        if let Some(obj) = d.as_object_mut() {
            obj.remove("dirty");
        }
        if let Some(v) = merged.iter_mut().find(|v| v["id"] == d["id"]) {
            *v = d;
        } else {
            merged.push(d);
        }
    }
    merged
}

pub fn update(
    extra: &mut BTreeMap<String, Value>,
    g: Value,
    op: &str,
    args: &Value,
) -> Result<Value> {
    let result = apply_update(extra, &g, op, args)?;
    crate::incremental::domains::confirm(extra, &g, op, args);
    Ok(result)
}
fn apply_update(
    extra: &mut BTreeMap<String, Value>,
    g: &Value,
    op: &str,
    args: &Value,
) -> Result<Value> {
    ensure!(
        args.get("workbenchId").is_none(),
        "工作区已统一为一个工作台，请刷新客户端"
    );
    let mut current = items(g, "businessDomains").to_vec();
    let manual = op == "save";
    let (changes, by) = match op {
        "save" | "delete" | "propose" => {
            ensure!(
                args["revision"] == g["revision"],
                "工作台已变化，请刷新后重试"
            );
            if op == "delete" {
                let before = current.len();
                current.retain(|v| v["id"] != args["id"]);
                ensure!(before != current.len(), "业务域不存在");
                extra.insert("businessDomains".into(), json!(current));
                return Ok(json!({"deleted": true}));
            }
            if manual {
                let value = validate(g, &json!([args["domain"]]), false)?;
                let merged = merge_domains(&current, &value, "human");
                validate_core_uniqueness(g, &merged)?;
                (value, "human")
            } else {
                let domains = validate(g, &args["domains"], true)?;
                let preview = merge_domains(&current, &domains, "agent");
                validate_core_uniqueness(g, &preview)?;
                let id = digest(&json!([g["revision"], domains]));
                if args["apply"] == true {
                    extra.remove("businessDomainDraft");
                    extra.insert("businessDomains".into(), json!(preview));
                    return Ok(json!({"proposalId": id, "applied": true}));
                }
                let draft = json!({
                    "proposalId": id,
                    "revision": g["revision"],
                    "domains": domains
                });
                extra.insert("businessDomainDraft".into(), draft);
                return Ok(json!({"proposalId": id, "applied": false}));
            }
        }
        "patch" => {
            ensure!(
                args["revision"] == g["revision"],
                "工作台已变化，请刷新后重试"
            );
            let mut preview = current.clone();
            let mut touched_domains = HashSet::new();

            for rem_id in items(args, "removeDomainIds")
                .iter()
                .filter_map(Value::as_str)
            {
                if let Some(existing) = preview.iter().find(|d| d["id"] == rem_id) {
                    ensure!(
                        existing["confirmedBy"] == "agent",
                        "不可删除人工业务域 {}",
                        existing["name"].as_str().unwrap_or(rem_id)
                    );
                }
                preview.retain(|d| d["id"] != rem_id);
            }

            for rm in items(args, "removeMembers") {
                let dom_id = rm["domainId"]
                    .as_str()
                    .context("removeMembers 缺少 domainId")?;
                let pid = rm["projectId"]
                    .as_str()
                    .context("removeMembers 缺少 projectId")?;
                let mid = rm["moduleId"]
                    .as_str()
                    .context("removeMembers 缺少 moduleId")?;
                let dom = preview
                    .iter_mut()
                    .find(|d| d["id"] == dom_id)
                    .with_context(|| format!("业务域不存在：{dom_id}"))?;
                ensure!(
                    dom["confirmedBy"] == "agent",
                    "不可修改人工业务域 {}",
                    dom["name"].as_str().unwrap_or(dom_id)
                );
                let members = dom["members"].as_array_mut().context("业务域缺少成员")?;
                let before = members.len();
                members.retain(|m| !(m["projectId"] == pid && m["moduleId"] == mid));
                ensure!(members.len() < before, "业务域成员不存在，请刷新后重试");
                if let Some(obj) = dom.as_object_mut() {
                    obj.remove("dirty");
                }
                touched_domains.insert(dom_id.to_owned());
            }

            preview.retain(|d| {
                let dom_id = d["id"].as_str().unwrap_or_default();
                if !touched_domains.contains(dom_id) {
                    return true;
                }
                items(d, "members")
                    .iter()
                    .any(|m| m["role"].as_str().unwrap_or("core") != "support")
            });

            let modules_map: HashMap<_, _> = items(g, "modules")
                .iter()
                .map(|m| (m["id"].as_str().unwrap_or_default(), m))
                .collect();

            for add in items(args, "addMembers") {
                let dom_id = add["domainId"]
                    .as_str()
                    .context("addMembers 缺少 domainId")?;
                let member: Member = serde_json::from_value(add["member"].clone())?;
                ensure!(
                    !member.module_id.starts_with("auto:"),
                    "业务域不可引用未确认的自动模块 `{}`",
                    member.module_id
                );
                ensure!(
                    matches!(member.role.as_str(), "core" | "support"),
                    "成员角色无效：{}",
                    member.role
                );
                let module = modules_map
                    .get(member.module_id.as_str())
                    .context("模块不存在，请刷新")?;
                ensure!(
                    module["projectId"] == member.project_id,
                    "模块与工程不匹配：{}",
                    member.module_id
                );
                let dom = preview
                    .iter_mut()
                    .find(|d| d["id"] == dom_id)
                    .with_context(|| format!("业务域不存在：{dom_id}"))?;
                ensure!(
                    dom["confirmedBy"] == "agent",
                    "不可修改人工业务域 {}",
                    dom["name"].as_str().unwrap_or(dom_id)
                );
                validate_scope(module, &member)?;
                let member_val = serde_json::to_value(&member)?;
                let members = dom["members"]
                    .as_array_mut()
                    .context("业务域缺少 members")?;
                if let Some(existing) = members.iter_mut().find(|m| {
                    m["moduleId"] == member.module_id && m["projectId"] == member.project_id
                }) {
                    ensure!(*existing != member_val, "成员未变化，请显式提交域复核结果");
                    *existing = member_val;
                } else {
                    members.push(member_val);
                }
                if let Some(obj) = dom.as_object_mut() {
                    obj.remove("dirty");
                }
            }

            let upserts = items(args, "upsertDomains");
            if !upserts.is_empty() {
                let checked = validate(g, &json!(upserts), true)?;
                preview = merge_domains(&preview, &checked, "agent");
            }

            validate_core_uniqueness(g, &preview)?;
            let id = digest(&json!([g["revision"], preview]));
            extra.remove("businessDomainDraft");
            extra.insert("businessDomains".into(), json!(preview));
            return Ok(json!({"proposalId": id, "applied": true, "domainCount": preview.len()}));
        }
        "apply" | "approve" | "discard" => {
            let draft = g.get("pending").context("没有待确认提案")?;
            ensure!(
                draft["proposalId"] == args["proposalId"],
                "提案已变化，请刷新"
            );
            if op == "discard" {
                extra.remove("businessDomainDraft");
                return Ok(json!({"discarded": true}));
            }
            ensure!(
                draft["revision"] == g["revision"]
                    && draft["proposalId"] == digest(&json!([g["revision"], draft["domains"]])),
                "提案已过期，请重新规划"
            );
            let checked = validate(g, &draft["domains"], true)?;
            let by = if op == "approve" { "human" } else { "agent" };
            let preview = merge_domains(&current, &checked, by);
            validate_core_uniqueness(g, &preview)?;
            extra.remove("businessDomainDraft");
            (checked, by)
        }
        _ => bail!("未知业务域操作"),
    };
    let merged = merge_domains(&current, &changes, by);
    extra.insert("businessDomains".into(), json!(merged));
    Ok(json!({"applied": true}))
}

pub fn context(g: &Value, op: &str, args: &Value) -> Result<Value> {
    if op == "business_domains" {
        return Ok(json!({
            "revision": g["revision"],
            "l3Completion": g["l3Completion"],
            "businessDomains": g["businessDomains"],
            "pending": g["pending"]
        }));
    }
    if op == "business_domain_context" {
        let domain = items(g, "businessDomains")
            .iter()
            .find(|d| d["id"] == args["id"])
            .context("业务域不存在")?;
        let mut modules = vec![];
        let mut chains = HashSet::new();
        let mut missing = vec![];
        for member in items(domain, "members") {
            if let Some(m) = items(g, "modules")
                .iter()
                .find(|m| m["id"] == member["moduleId"] && m["projectId"] == member["projectId"])
            {
                let mut m = m.clone();
                if member["scope"] == "selected" {
                    m["features"]
                        .as_array_mut()
                        .unwrap()
                        .retain(|f| items(member, "chainIds").contains(&f["id"]));
                    if items(&m, "features").len() != items(member, "chainIds").len() {
                        missing.push(member);
                    }
                }
                chains.extend(
                    items(&m, "features")
                        .iter()
                        .filter_map(|f| f["id"].as_str().map(str::to_owned)),
                );
                modules.push(m);
            } else {
                missing.push(member);
            }
        }
        let edges: Vec<_> = items(g, "edges")
            .iter()
            .filter(|e| {
                ["from", "to"]
                    .iter()
                    .all(|k| e[*k].as_str().is_some_and(|id| chains.contains(id)))
            })
            .collect();
        return Ok(json!({
            "revision": g["revision"],
            "domain": domain,
            "projects": g["projects"],
            "modules": modules,
            "edges": edges,
            "missing": missing
        }));
    }
    // business_domain_plan_context: paginate confirmed modules first, do not repeat domains/pending after page 0
    let filter_mode = args["filter"].as_str().unwrap_or("all");
    let changes = DomainChanges::evaluate(g, None);
    let dirty_ids: HashSet<_> = changes.dirty.iter().map(|d| d.id).collect();
    let is_dirty = |d: &Value| d["id"].as_str().is_some_and(|id| dirty_ids.contains(id));
    let mut modules = match filter_mode {
        "unassigned" => changes.unassigned,
        "dirty" => {
            let dirty_modules: HashSet<_> = items(g, "businessDomains")
                .iter()
                .filter(|d| is_dirty(d))
                .flat_map(|d| items(d, "members"))
                .filter_map(|m| m["moduleId"].as_str())
                .collect();
            items(g, "modules")
                .iter()
                .filter(|m| {
                    m["id"]
                        .as_str()
                        .is_some_and(|id| dirty_modules.contains(id))
                })
                .collect()
        }
        _ => items(g, "modules").iter().collect(),
    };
    modules.sort_by_key(|m| {
        let is_auto = m["id"].as_str().is_some_and(|id| id.starts_with("auto:"));
        (
            is_auto,
            m["projectId"].as_str().unwrap_or_default(),
            m["id"].as_str().unwrap_or_default(),
        )
    });
    let start = args["offset"].as_u64().unwrap_or(0) as usize;
    let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
    ensure!(start <= modules.len(), "分页起点越界");
    let end = (start + limit).min(modules.len());
    let page: Vec<Value> = modules[start..end]
        .iter()
        .map(|m| {
            let is_auto = m["id"].as_str().is_some_and(|id| id.starts_with("auto:"));
            json!({
                "id": m["id"],
                "projectId": m["projectId"],
                "name": m["name"],
                "summary": m["summary"],
                "status": if is_auto { "automatic" } else { "confirmed" },
                "features": m["features"],
                "entries": m["entries"],
                "exits": m["exits"]
            })
        })
        .collect();
    let page_ids: HashSet<_> = page.iter().filter_map(|m| m["id"].as_str()).collect();
    let edges: Vec<_> = items(g, "edges")
        .iter()
        .filter(|e| {
            e["sourceModuleId"]
                .as_str()
                .is_some_and(|id| page_ids.contains(id))
                || (filter_mode != "all"
                    && e["targetModuleId"]
                        .as_str()
                        .is_some_and(|id| page_ids.contains(id)))
        })
        .collect();
    let mut out = json!({
        "revision": g["revision"],
        "projects": g["projects"],
        "l3Completion": g["l3Completion"],
        "modules": page,
        "edges": edges,
        "total": modules.len(),
        "nextOffset": (end < modules.len()).then_some(end)
    });
    if start == 0 {
        out["businessDomains"] = if filter_mode == "all" {
            g["businessDomains"].clone()
        } else {
            // In incremental mode (`unassigned` / `dirty`), keep full details only for
            // dirty domains and send a compact index for untouched domains to save tokens.
            let compact: Vec<Value> = items(g, "businessDomains")
                .iter()
                .map(|d| {
                    if is_dirty(d) {
                        let mut row = d.clone();
                        let reasons = &g["domainChanges"][d["id"].as_str().unwrap_or_default()];
                        if reasons.is_array() {
                            row["dirty"] = json!(true);
                            row["changeReasons"] = reasons.clone();
                        }
                        row
                    } else {
                        json!({
                            "id": d["id"],
                            "name": d["name"],
                            "summary": d["summary"],
                            "memberCount": items(d, "members").len(),
                            "dirty": d["dirty"] == true,
                            "humanLocked": d["confirmedBy"] != "agent"
                        })
                    }
                })
                .collect();
            json!(compact)
        };
        if let Some(p) = g.get("pending") {
            out["pending"] = p.clone();
        }
    }
    Ok(out)
}
