//! Cross-project business domains reference existing modules without changing L3 ownership.
use crate::{query::items, workbench};
use anyhow::{bail, ensure, Context, Result};
pub use codial_domain::hierarchy::EvidenceRef;
use codial_domain::{
    hierarchy::{BusinessDomain as Domain, DomainMember as Member},
    workspace::WorkspaceConfig,
};
use serde_json::{json, Value};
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

fn filter_domains_for_projects(domains: &[Value], valid_projects: &HashSet<&str>) -> (Vec<Value>, bool) {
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
pub fn prune_projects(cfg: &mut WorkspaceConfig, valid_projects: &HashSet<&str>) -> bool {
    let mut changed = false;
    if let Some(boards) = cfg.extra.get_mut("projectWorkbenches").and_then(Value::as_array_mut) {
        for board in boards {
            if let Some(ids) = board["projectIds"].as_array_mut() {
                let before = ids.len();
                ids.retain(|id| id.as_str().is_some_and(|p| valid_projects.contains(p)));
                changed |= before != ids.len();
            }
            let (domains, removed) = filter_domains_for_projects(items(board, "businessDomains"), valid_projects);
            if removed {
                board["businessDomains"] = json!(domains);
                changed = true;
            }
            if draft_references_removed_project(&board["businessDomainDraft"], valid_projects) {
                board.as_object_mut().unwrap().remove("businessDomainDraft");
                changed = true;
            }
        }
    }
    if let Some(domains) = cfg
        .extra
        .get("businessDomains")
        .and_then(Value::as_array)
        .cloned()
    {
        let (filtered, mutated) = filter_domains_for_projects(&domains, valid_projects);
        if mutated {
            cfg.extra.insert("businessDomains".into(), json!(filtered));
            changed = true;
        }
    }
    if let Some(draft) = cfg.extra.get("businessDomainDraft") {
        if draft_references_removed_project(draft, valid_projects) {
            cfg.extra.remove("businessDomainDraft");
            changed = true;
        }
    }
    changed
}

pub fn decorate(mut g: Value, cfg: &WorkspaceConfig) -> Value {
    let valid_owned: HashSet<String> = items(&g, "projects")
        .iter()
        .filter_map(|p| p["id"].as_str().map(str::to_owned))
        .collect();
    let valid_projects: HashSet<&str> = valid_owned.iter().map(String::as_str).collect();
    let raw_domains = cfg
        .extra
        .get("businessDomains")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let (domains, _) = if valid_projects.is_empty() && cfg.projects.is_empty() {
        (raw_domains.to_vec(), false)
    } else {
        filter_domains_for_projects(raw_domains, &valid_projects)
    };
    g["businessDomains"] = json!(domains);
    g["l3Completion"] = json!(l3_completion(&g));
    let revision = digest(&g);
    g["revision"] = json!(revision);
    if let Some(p) = cfg.extra.get("businessDomainDraft") {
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

pub fn update(cfg: &mut WorkspaceConfig, facts: &Value, op: &str, args: &Value) -> Result<Value> {
    let g = workbench::project(facts, cfg);
    if !items(&g,"workbenches").is_empty() || args.get("workbenchId").is_some() {
        return crate::portfolio::boards::update_domain(cfg, g, op, args);
    }
    update_graph(cfg, g, op, args)
}

pub(crate) fn update_graph(cfg: &mut WorkspaceConfig, g: Value, op: &str, args: &Value) -> Result<Value> {
    let mut current = items(&g, "businessDomains").to_vec();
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
                cfg.extra.insert("businessDomains".into(), json!(current));
                return Ok(json!({"deleted": true}));
            }
            if manual {
                let value = validate(&g, &json!([args["domain"]]), false)?;
                let merged = merge_domains(&current, &value, "human");
                validate_core_uniqueness(&g, &merged)?;
                (value, "human")
            } else {
                let domains = validate(&g, &args["domains"], true)?;
                let preview = merge_domains(&current, &domains, "agent");
                validate_core_uniqueness(&g, &preview)?;
                let id = digest(&json!([g["revision"], domains]));
                if args["apply"] == true {
                    cfg.extra.remove("businessDomainDraft");
                    cfg.extra.insert("businessDomains".into(), json!(preview));
                    return Ok(json!({"proposalId": id, "applied": true}));
                }
                let draft = json!({
                    "proposalId": id,
                    "revision": g["revision"],
                    "domains": domains
                });
                cfg.extra.insert("businessDomainDraft".into(), draft);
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

            for rem_id in items(args, "removeDomainIds").iter().filter_map(Value::as_str) {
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
                let dom_id = rm["domainId"].as_str().context("removeMembers 缺少 domainId")?;
                let pid = rm["projectId"].as_str().context("removeMembers 缺少 projectId")?;
                let mid = rm["moduleId"].as_str().context("removeMembers 缺少 moduleId")?;
                let dom = preview
                    .iter_mut()
                    .find(|d| d["id"] == dom_id)
                    .with_context(|| format!("业务域不存在：{dom_id}"))?;
                ensure!(
                    dom["confirmedBy"] == "agent",
                    "不可修改人工业务域 {}",
                    dom["name"].as_str().unwrap_or(dom_id)
                );
                if let Some(members) = dom["members"].as_array_mut() {
                    members.retain(|m| !(m["projectId"] == pid && m["moduleId"] == mid));
                }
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

            let modules_map: HashMap<_, _> = items(&g, "modules")
                .iter()
                .map(|m| (m["id"].as_str().unwrap_or_default(), m))
                .collect();

            for add in items(args, "addMembers") {
                let dom_id = add["domainId"].as_str().context("addMembers 缺少 domainId")?;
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
                let member_val = serde_json::to_value(&member)?;
                let members = dom["members"].as_array_mut().context("业务域缺少 members")?;
                if let Some(existing) = members
                    .iter_mut()
                    .find(|m| m["moduleId"] == member.module_id && m["projectId"] == member.project_id)
                {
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
                let checked = validate(&g, &json!(upserts), true)?;
                preview = merge_domains(&preview, &checked, "agent");
            }

            validate_core_uniqueness(&g, &preview)?;
            let id = digest(&json!([g["revision"], preview]));
            cfg.extra.remove("businessDomainDraft");
            cfg.extra.insert("businessDomains".into(), json!(preview));
            return Ok(json!({"proposalId": id, "applied": true, "domainCount": preview.len()}));
        }
        "apply" | "approve" | "discard" => {
            let draft = g.get("pending").context("没有待确认提案")?;
            ensure!(
                draft["proposalId"] == args["proposalId"],
                "提案已变化，请刷新"
            );
            if op == "discard" {
                cfg.extra.remove("businessDomainDraft");
                return Ok(json!({"discarded": true}));
            }
            ensure!(
                draft["revision"] == g["revision"]
                    && draft["proposalId"] == digest(&json!([g["revision"], draft["domains"]])),
                "提案已过期，请重新规划"
            );
            let checked = validate(&g, &draft["domains"], true)?;
            let by = if op == "approve" { "human" } else { "agent" };
            let preview = merge_domains(&current, &checked, by);
            validate_core_uniqueness(&g, &preview)?;
            cfg.extra.remove("businessDomainDraft");
            (checked, by)
        }
        _ => bail!("未知业务域操作"),
    };
    let merged = merge_domains(&current, &changes, by);
    cfg.extra.insert("businessDomains".into(), json!(merged));
    Ok(json!({"applied": true}))
}

pub fn context(g: &Value, op: &str, args: &Value) -> Result<Value> {
    if op == "business_domains" {
        let boards: Vec<_> = items(g, "workbenches").iter()
            .map(|b| json!({"id":b["id"],"name":b["name"],"projectIds":b["projectIds"]})).collect();
        return Ok(json!({
            "workbenches": boards,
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
    let assigned_modules: HashSet<&str> = items(g, "businessDomains")
        .iter()
        .flat_map(|d| items(d, "members"))
        .filter_map(|m| m["moduleId"].as_str())
        .collect();
    let dirty_modules: HashSet<&str> = items(g, "businessDomains")
        .iter()
        .filter(|d| d["dirty"] == true)
        .flat_map(|d| items(d, "members"))
        .filter_map(|m| m["moduleId"].as_str())
        .collect();
    let mut modules: Vec<&Value> = items(g, "modules")
        .iter()
        .filter(|m| {
            let mid = m["id"].as_str().unwrap_or_default();
            let is_auto = mid.starts_with("auto:");
            match filter_mode {
                "unassigned" => !is_auto && !assigned_modules.contains(mid),
                "dirty" => dirty_modules.contains(mid),
                _ => true,
            }
        })
        .collect();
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
        out["businessDomains"] = g["businessDomains"].clone();
        if let Some(p) = g.get("pending") {
            out["pending"] = p.clone();
        }
    }
    Ok(out)
}
