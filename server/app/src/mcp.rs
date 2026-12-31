mod schema;
use crate::{query::filter, Workspace};
use schema::schema;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

static EXCERPT_COUNT: AtomicUsize = AtomicUsize::new(0);
const EXCERPT_SOFT_BUDGET: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    All,
    Plan,
    Project,
    Classify,
    Module,
    Domain,
    Dev,
    Spec,
    SpecPlan,
}

impl Profile {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "plan" => Self::Plan,
            "project" => Self::Project,
            "classify" => Self::Classify,
            "module" => Self::Module,
            "domain" => Self::Domain,
            "dev" => Self::Dev,
            "spec" => Self::Spec,
            "spec-plan" => Self::SpecPlan,
            _ => Self::All,
        }
    }

    fn read_tools(self) -> &'static [&'static str] {
        match self {
            Self::SpecPlan => &[
                "spec_targets",
                "spec_get",
                "spec_context",
                "note_sync_state",
                "project_profile",
                "functional_chains",
                "business_domains",
                "business_domain_context",
                "contract_matches",
                "relations",
                "unit_digest",
            ],
            Self::Spec => &[
                "spec_get",
                "spec_context",
                "note_sync_state",
                "project_profile",
                "functional_chains",
                "business_domain_context",
                "contract_matches",
                "relations",
            ],
            Self::Plan => &[
                "spec_targets",
                "spec_get",
                "spec_context",
                "note_sync_state",
                "layer_status",
                "sync_state",
                "classify_queue",
                "module_plan_context",
                "business_domains",
                "business_domain_plan_context",
                "contract_matches",
                "unit_digest",
                "method_context",
                "unresolved_calls",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Project => &[
                "layer_status",
                "sync_state",
                "classify_queue",
                "module_plan_context",
                "unit_digest",
                "method_context",
                "unresolved_calls",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Classify => &[
                "layer_status",
                "sync_state",
                "classify_queue",
                "unit_digest",
                "method_context",
                "unresolved_calls",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Module => &[
                "layer_status",
                "sync_state",
                "module_plan_context",
                "unit_digest",
                "method_context",
                "unresolved_calls",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Domain => &[
                "layer_status",
                "sync_state",
                "note_sync_state",
                "business_domains",
                "business_domain_context",
                "business_domain_plan_context",
                "contract_matches",
                "skill_list",
                "skill_get",
            ],
            Self::Dev => &[
                "layer_status",
                "sync_state",
                "spec_targets",
                "spec_get",
                "spec_context",
                "note_sync_state",
                "change_summary",
                "relations",
                "functional_chains",
                "contract_matches",
                "exit_points",
                "project_profile",
                "unit_digest",
                "method_context",
                "unresolved_calls",
                "business_domains",
                "business_domain_context",
                "target_context",
                "annotations_list",
                "skill_list",
                "skill_get",
                "ui_list",
                "ui_get",
            ],
            Self::All => &[
                "spec_targets",
                "spec_get",
                "spec_context",
                "note_sync_state",
                "ui_list",
                "ui_get",
                "layer_status",
                "sync_state",
                "skill_list",
                "skill_get",
                "status",
                "units",
                "links",
                "entries",
                "chains",
                "tables",
                "modules",
                "search",
                "drift",
                "taxonomy",
                "graph",
                "functional_chains",
                "change_summary",
                "unit_digest",
                "method_context",
                "unresolved_calls",
                "source_excerpt",
                "business_domains",
                "business_domain_context",
                "business_domain_plan_context",
                "module_plan_context",
                "project_profile",
                "exit_points",
                "contract_matches",
                "classify_queue",
                "classify_explain",
                "activity_list",
                "plan_get",
                "intent_get",
                "annotations_list",
                "target_context",
                "relations",
            ],
        }
    }

    fn write_tools(self) -> &'static [&'static str] {
        match self {
            Self::Spec => &[],
            Self::SpecPlan => &["spec_create", "spec_update", "note_save"],
            Self::Plan => &[
                "spec_create",
                "scan",
                "spec_update",
                "note_save",
                "review_responsibility",
                "classify_units",
                "classify_revert",
                "module_plan_propose",
                "module_plan_apply", "module_plan_cleanup",
                "business_domain_plan_propose",
                "business_domain_plan_patch",
                "business_domain_plan_apply",
                "layer_feedback",
            ],
            Self::Project => &[
                "review_responsibility",
                "scan",
                "classify_units",
                "classify_revert",
                "module_plan_propose",
                "module_plan_apply", "module_plan_cleanup",
                "layer_feedback",
            ],
            Self::Classify => &["review_responsibility", "classify_units", "classify_revert"],
            Self::Module => &["module_plan_propose", "module_plan_apply", "module_plan_cleanup", "layer_feedback"],
            Self::Domain => &[
                "note_save",
                "business_domain_plan_propose",
                "business_domain_plan_patch",
                "business_domain_plan_apply",
                "layer_feedback",
            ],
            Self::Dev => &[
                "spec_create",
                "spec_update",
                "note_save",
                "scan",
                "doc_create",
                "skill_create",
                "annotation_set",
                "layer_feedback",
                "ui_save_revision",
                "ui_update",
            ],
            Self::All => &[
                "spec_create",
                "spec_update",
                "note_save",
                "ui_save_revision",
                "ui_update",
                "scan",
                "review_responsibility",
                "classify_units",
                "classify_revert",
                "business_domain_plan_propose",
                "business_domain_plan_patch",
                "business_domain_plan_apply",
                "module_plan_propose",
                "module_plan_apply", "module_plan_cleanup",
                "layer_feedback",
                "doc_create",
                "skill_create",
                "intent_set",
                "annotation_set",
                "activity_revert",
            ],
        }
    }
}

fn call(ws: &Workspace, name: &str, args: Value) -> anyhow::Result<Value> {
    if matches!(
        name,
        "ui_list" | "ui_get" | "ui_save_revision" | "ui_update"
    ) {
        let store = codial_ui::UiDesignStore::for_workspace(&ws.root);
        return match name {
            "ui_list" => {
                let items = store.list(args["projectId"].as_str())?;
                Ok(json!({ "designs": items }))
            }
            "ui_get" => {
                let id = args["designId"]
                    .as_str()
                    .or_else(|| args["id"].as_str())
                    .unwrap_or_default();
                let version = args["version"].as_i64();
                let detail = store.get(id, version)?;
                Ok(json!(detail))
            }
            "ui_save_revision" => {
                let id_opt = args["designId"]
                    .as_str()
                    .or_else(|| args["id"].as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(id) = id_opt {
                    let detail = store.save_revision(
                        id,
                        codial_ui::SaveUiRevisionInput {
                            source_type: args["sourceType"]
                                .as_str()
                                .map(codial_ui::UiSourceType::parse),
                            html: args["html"].as_str().unwrap_or_default().to_string(),
                            image_data_url: args["imageDataUrl"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            external_url: args["externalUrl"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            note: args["note"].as_str().unwrap_or_default().to_string(),
                            created_by: Some("agent".to_string()),
                        },
                    )?;
                    Ok(json!(detail))
                } else {
                    let detail = store.create(codial_ui::CreateUiDesignInput {
                        id: None,
                        title: args["title"].as_str().unwrap_or_default().to_string(),
                        kind: args["kind"]
                            .as_str()
                            .map(codial_ui::UiDesignKind::parse)
                            .unwrap_or_default(),
                        source_type: args["sourceType"]
                            .as_str()
                            .map(codial_ui::UiSourceType::parse)
                            .unwrap_or_default(),
                        project_id: args["projectId"].as_str().map(str::to_string),
                        target_unit_id: args["targetUnitId"].as_str().map(str::to_string),
                        target_unit_name: args["targetUnitName"].as_str().map(str::to_string),
                        external_url: args["externalUrl"].as_str().map(str::to_string),
                        spec_id: args["specId"].as_str().map(str::to_string),
                        description: args["description"].as_str().unwrap_or_default().to_string(),
                        initial_html: args["html"].as_str().map(str::to_string),
                        initial_image_data_url: args["imageDataUrl"].as_str().map(str::to_string),
                        initial_note: args["note"].as_str().map(str::to_string),
                        created_by: Some("agent".to_string()),
                    })?;
                    Ok(json!(detail))
                }
            }
            "ui_update" => {
                let id = args["designId"]
                    .as_str()
                    .or_else(|| args["id"].as_str())
                    .unwrap_or_default();
                let detail = store.update(
                    id,
                    codial_ui::UpdateUiDesignInput {
                        title: args["title"].as_str().map(str::to_string),
                        kind: args["kind"].as_str().map(codial_ui::UiDesignKind::parse),
                        source_type: args["sourceType"]
                            .as_str()
                            .map(codial_ui::UiSourceType::parse),
                        project_id: args
                            .get("projectId")
                            .map(|v| v.as_str().map(str::to_string)),
                        target_unit_id: args
                            .get("targetUnitId")
                            .map(|v| v.as_str().map(str::to_string)),
                        target_unit_name: args
                            .get("targetUnitName")
                            .map(|v| v.as_str().map(str::to_string)),
                        external_url: args
                            .get("externalUrl")
                            .map(|v| v.as_str().map(str::to_string)),
                        status: args["status"]
                            .as_str()
                            .map(codial_ui::UiDesignStatus::parse),
                        spec_id: args.get("specId").map(|v| v.as_str().map(str::to_string)),
                        description: args["description"].as_str().map(str::to_string),
                    },
                )?;
                Ok(json!(detail))
            }
            _ => unreachable!(),
        };
    }
    if matches!(name, "spec_get" | "spec_context") {
        let r = codial_app::workflows::spec_bridge::current(
            &ws.root,
            args["specId"].as_str().unwrap_or_default(),
        )?;
        return if name == "spec_context" {
            codial_app::workflows::spec_bridge::spec_context(ws, &ws.load()?, &r)
        } else {
            Ok(r.view())
        };
    }
    if matches!(name, "skill_list" | "skill_get") {
        let id = std::env::var("CODIAL_AGENT_ID").unwrap_or_default();
        let catalog = codial_agent::managed::capabilities::load()?.resolve(&id);
        if name == "skill_list" {
            return Ok(json!(catalog
                .skills
                .iter()
                .map(|s| &s.name)
                .collect::<Vec<_>>()));
        }
        let skill = catalog
            .skills
            .iter()
            .find(|s| args["name"] == s.name)
            .ok_or_else(|| anyhow::anyhow!("技能不存在或未启用"))?;
        return Ok(json!({"name": skill.name, "content": skill.content}));
    }
    let ws = ws.reopen()?;
    anyhow::ensure!(args.is_object(), "工具参数必须为对象");
    let q = || {
        let mut fields = args.clone();
        for k in ["offset", "limit"] {
            if let Some(n) = fields[k].as_u64() {
                fields[k] = json!(n.to_string());
            }
        }
        serde_json::from_value(fields).map_err(anyhow::Error::from)
    };
    Ok(match name {
        "spec_targets" => {
            use codial_app::workflows::spec_bridge as spec;
            let query = args["query"].as_str().unwrap_or("").to_lowercase();
            let targets = spec::scopes(&ws, &ws.load()?)
                .into_iter()
                .filter(|t| t.label.to_lowercase().contains(&query))
                .map(|t| {
                    let mut item = serde_json::to_value(&t.scope).unwrap_or_else(|_| json!({}));
                    if let Some(map) = item.as_object_mut() {
                        map.insert("label".to_owned(), json!(t.label));
                    }
                    item
                })
                .collect::<Vec<_>>();
            json!({"workspaceId":spec::key(&ws),"targets":targets})
        }
        "spec_create" => {
            use codial_app::workflows::spec_bridge as spec;
            let r = spec::create_draft(&ws, args)?;
            json!({"specId":r["id"],"title":r["definition"]["title"],"stage":r["stage"],"revision":r["revision"],"nodes":r["trace"]["nodes"]})
        }
        "spec_update" => {
            use codial_app::workflows::spec_bridge as spec;
            let r = spec::update_draft(&ws, args)?;
            json!({"specId":r["id"],"title":r["definition"]["title"],"stage":r["stage"],"revision":r["revision"],"done":r["done"],"nodes":r["trace"]["nodes"]})
        }
        "note_sync_state" => {
            use codial_app::workflows::spec_bridge as spec;
            spec::note_sync_state(&ws, &ws.load()?, &args)?
        }
        "note_save" => {
            use codial_app::workflows::spec_bridge as spec;
            spec::note_save(&ws, &ws.load()?, args)?
        }
        "layer_status" => ws.layer_status(&ws.load()?, args["projectId"].as_str())?,
        "sync_state" => ws.sync_state(&ws.load()?, args["projectId"].as_str())?,
        "method_context" | "unresolved_calls" => {
            codial_classifier::facts::query(&ws.load()?, &args, name == "unresolved_calls")?
        }
        "unit_digest" => ws.unit_digest(
            &ws.load()?,
            args["unitId"].as_str().unwrap_or_default(),
            args["method"].as_str(),
            &args,
        )?,
        "source_excerpt" => {
            let mut out = ws.source_excerpt(
                &ws.load()?,
                args["unitId"].as_str().unwrap_or_default(),
                args["method"].as_str(),
                args["reason"].as_str().unwrap_or_default(),
            )?;
            let used = EXCERPT_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
            out["sessionExcerptsUsed"] = json!(used);
            if used > EXCERPT_SOFT_BUDGET {
                out["budgetWarning"] = json!(format!(
                    "本次会话已调用源码摘录 {used} 次（建议上限 {EXCERPT_SOFT_BUDGET} 次），请优先依据结构摘要或保留待复核"
                ));
            }
            out
        }
        "layer_feedback" => ws.submit_layer_feedback(args, &ws.load()?)?,
        "change_summary" => crate::impact::latest(&ws),
        "business_domains" | "business_domain_context" | "business_domain_plan_context" => {
            let graph = codial_app::workflows::workbench_view::project(&ws.load()?, &ws.config);
            codial_app::workflows::business_domains::context(&graph, name, &args)?
        }
        "business_domain_plan_propose" => {
            ws.configure(
                "business-domains/propose",
                normalize_domain_plan_args(args),
                &ws.load()?,
            )?
            .1
        }
        "business_domain_plan_patch" => {
            ws.configure(
                "business-domains/patch",
                normalize_domain_plan_args(args),
                &ws.load()?,
            )?
            .1
        }
        "business_domain_plan_apply" => {
            ws.configure("business-domains/apply", args, &ws.load()?)?.1
        }
        "module_plan_context" | "module_plan_propose" | "module_plan_apply" | "module_plan_cleanup" => {
            ws.module_plan(name, &args)?
        }
        "scan" => {
            let previous = ws.load()?;
            let mut data = ws.scan_with(serde_json::from_value(args)?)?;
            crate::impact::publish(&ws, &previous, &mut data);
            ws.status(&data)
        }
        "review_responsibility" => ws.agent_review("review/responsibility", args)?,
        "classify_units" => ws.agent_review("classify/units", args)?,
        "classify_revert" => ws.agent_review("classify/revert", args)?,
        "doc_create" => ws.agent_review("annotations/doc", args)?,
        "skill_create" => ws.agent_review("annotations/skill", args)?,
        "annotation_set" => ws.agent_review("annotations", args)?,
        "activity_revert" => ws.agent_review("activity/revert", args)?,
        "intent_set" => ws.configure("intent", args, &ws.load()?)?.1,
        "classify_queue" | "classify_explain" | "activity_list" | "annotations_list"
        | "target_context" => {
            let key = match name {
                "classify_queue" => "classify/queue",
                "classify_explain" => "classify/explain",
                "activity_list" => "activity",
                "annotations_list" => "annotations",
                _ => "target-context",
            };
            ws.review_read(key, &q()?, &ws.load()?)?
        }
        "status" => ws.status(&ws.load()?),
        "relations" => {
            crate::relations::project(&ws.load()?, args["id"].as_str().unwrap_or_default())
                .ok_or_else(|| anyhow::anyhow!("未知单元"))?
        }
        "units" | "entries" | "links" | "chains" | "tables" | "modules" => {
            Value::Array(filter(&ws.load()?, name, &q()?))
        }
        _ => ws.inspect(
            match name {
                "functional_chains" => "functional-chains",
                "project_profile" => "project-profile",
                "exit_points" => "exit-points",
                "contract_matches" => "contract-matches",
                "intent_get" => "intent",
                "plan_get" => "plan",
                s => s,
            },
            &q()?,
            &ws.load()?,
        )?,
    })
}

fn execute(
    ws: &Workspace,
    request: &Value,
    read_only: bool,
    profile: Profile,
) -> Result<Value, (i32, String)> {
    use codial_agent::managed::chat_sync;
    let grant = std::env::var(chat_sync::GRANT)
        .ok()
        .filter(|v| v.len() == 48 && !matches!(profile, Profile::Spec | Profile::SpecPlan));
    let params = &request["params"];
    let tools_for_scope = || {
        profile
            .read_tools()
            .iter()
            .chain(profile.write_tools().iter().filter(|_| !read_only))
    };
    match request["method"].as_str() {
        Some("initialize") => Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "codial", "version": env!("CARGO_PKG_VERSION")}
        })),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => {
            let mut tools: Vec<_> = tools_for_scope().map(|name| schema(name)).collect();
            if grant.is_some() {
                for (name,desc,properties,required) in [
                  ("codial_chat_context","读取当前交接任务、已有记忆和必读区间",json!({}),json!([])),
                  ("codial_chat_history","按 nextSeq 顺序读取交接历史",json!({"fromSeq":{"type":"integer"},"toSeq":{"type":"integer"},"limit":{"type":"integer"}}),json!(["fromSeq"])),
                  ("codial_chat_sync_complete","提交共享记忆，六个数组为 goals constraints decisions completed pending affectedFiles",json!({"syncId":{"type":"string"},"summary":{"type":"object"}}),json!(["syncId","summary"])),
                ] {
                    tools.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}));
                }
            }
            Ok(json!({"tools": tools}))
        }
        Some("tools/call") => {
            if let Some(token) = grant.as_deref() {
                let name = params["name"].as_str().unwrap_or("");
                if chat_sync::TOOLS.contains(&name)
                    || chat_sync::active(&ws.root, token).map_err(|e| (-32603, e.to_string()))?
                {
                    let (err, text) =
                        match chat_sync::call(&ws.root, token, name, &params["arguments"]) {
                            Ok(v) => (false, v.to_string()),
                            Err(e) => (true, e.to_string()),
                        };
                    return Ok(json!({"isError":err,"content":[{"type":"text","text":text}]}));
                }
            }
            let key = params["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("codial_"))
                .filter(|k| tools_for_scope().any(|allowed| allowed == k))
                .ok_or((-32602, "Unknown tool".into()))?;
            match call(
                ws,
                key,
                params.get("arguments").cloned().unwrap_or(json!({})),
            ) {
                Ok(result) => {
                    Ok(json!({"content": [{"type": "text", "text": result.to_string()}]}))
                }
                Err(error) => {
                    let mut out = json!({"isError": true, "content": [{"type": "text", "text": format!("{error:#}")}]});
                    if let Some(issue) =
                        error.downcast_ref::<codial_classifier::review::ReviewIssue>()
                    {
                        out["structuredContent"] = json!({"error":{"code":issue.0,"path":issue.1,"suggestedTool":issue.2,"retryable":issue.0!="human_locked"}});
                    }
                    Ok(out)
                }
            }
        }
        _ => Err((-32601, "Unknown method".into())),
    }
}

pub fn run(ws: &Workspace, read_only: bool, profile: Profile) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?).unwrap_or(Value::Null);
        if request.get("id").is_none() && request["method"].is_string() {
            continue;
        }
        let mut response = json!({"jsonrpc": "2.0", "id": request["id"]});
        if request.is_null() {
            response["error"] = json!({"code": -32700, "message": "Parse error"});
        } else if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
            response["error"] = json!({"code": -32600, "message": "Invalid request"});
        } else {
            match execute(ws, &request, read_only, profile) {
                Ok(v) => response["result"] = v,
                Err((code, message)) => {
                    response["error"] = json!({"code": code, "message": message})
                }
            }
        }
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(())
}

fn normalize_domain_member(member: &mut Value) {
    let Some(map) = member.as_object_mut() else {
        return;
    };
    if let Some(cov) = map.remove("coverage") {
        map.entry("scope".to_owned()).or_insert(cov);
    } else if !map.contains_key("scope") {
        map.insert("scope".to_owned(), json!("all"));
    }
}

fn normalize_domain_plan_args(mut args: Value) -> Value {
    for key in ["domains", "upsertDomains"] {
        if let Some(domains) = args.get_mut(key).and_then(Value::as_array_mut) {
            for domain in domains.iter_mut() {
                if let Some(members) = domain.get_mut("members").and_then(Value::as_array_mut) {
                    for member in members.iter_mut() {
                        normalize_domain_member(member);
                    }
                }
            }
        }
    }
    if let Some(adds) = args.get_mut("addMembers").and_then(Value::as_array_mut) {
        for add in adds.iter_mut() {
            if let Some(member) = add.get_mut("member") {
                normalize_domain_member(member);
            }
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use codial_app::workflows::workspace::init;

    fn test_workspace() -> (tempfile::TempDir, Workspace) {
        let tmp = tempfile::tempdir().expect("create tempdir");
        init(tmp.path(), &[]).expect("init workspace");
        let ws = Workspace::open(tmp.path().to_owned()).expect("open ws");
        (tmp, ws)
    }

    #[test]
    fn mcp_initialize_and_ping_succeed() {
        let (_tmp, ws) = test_workspace();
        let init_res = execute(&ws, &json!({"method": "initialize"}), true, Profile::All).unwrap();
        assert_eq!(init_res["serverInfo"]["name"], "codial");
        assert!(execute(&ws, &json!({"method": "ping"}), true, Profile::All).is_ok());
    }

    #[test]
    fn spec_planning_creates_only_a_valid_idempotent_draft() {
        let (_tmp, ws) = test_workspace();
        let profile = Profile::parse("spec-plan");
        let targets = call(&ws, "spec_targets", json!({})).unwrap();
        let draft = json!({
            "workspaceId": targets["workspaceId"],
            "title": "任务中断",
            "associations": [{"role": "core", "kind": targets["targets"][0]["kind"]}],
            "spec": "- FR1 中断任务\n- AC1 [FR1] 重复中断不报错",
            "execution": "- T1 [AC1] [N1] 检查中断状态"
        });
        let legacy_draft = json!({
            "workspaceKey": targets["workspaceId"],
            "title": "任务中断",
            "associations": [{"role": "core", "scope": {"kind": targets["targets"][0]["kind"]}}],
            "spec": "- FR1 中断任务\n- AC1 [FR1] 重复中断不报错",
            "execution": "- T1 [AC1] [N1] 检查中断状态"
        });
        let send = |p, ro, args: Value| {
            execute(
                &ws,
                &json!({"method":"tools/call","params":{"name":"codial_spec_create","arguments":args}}),
                ro,
                p,
            )
        };
        assert!(send(Profile::Spec, false, draft.clone()).is_err());
        assert!(send(profile, true, draft.clone()).is_err());
        for (k, v) in [
            ("action", json!("start")),
            ("workspaceId", json!("other")),
            (
                "associations",
                json!([{"role":"core","kind":"project","projectId":"gone"}]),
            ),
            ("associations", json!([])),
            ("spec", json!("no FR")),
            ("execution", json!("- T1 [AC1] [N2] missing node")),
        ] {
            let mut bad = draft.clone();
            bad[k] = v;
            assert_eq!(send(profile, false, bad).unwrap()["isError"], true);
        }
        let first = send(profile, false, draft.clone()).unwrap();
        assert_eq!(first, send(profile, false, draft.clone()).unwrap());
        assert_eq!(first, send(profile, false, legacy_draft).unwrap());
        let created: Value =
            serde_json::from_str(first["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(created["stage"], "draft");
        let mut changed = draft;
        changed["execution"] = json!("- T1 [AC1] [N1] 不同的任务");
        assert_eq!(send(profile, false, changed).unwrap()["isError"], true);
        let index = codial_app::workflows::spec_bridge::operate(
            &ws,
            &ws.load().unwrap(),
            json!({}),
            false,
            false,
            true,
        )
        .unwrap();
        assert_eq!(index["list"].as_array().unwrap().len(), 1);
        let detail = codial_app::workflows::spec_bridge::operate(
            &ws,
            &ws.load().unwrap(),
            json!({"id":created["specId"]}),
            false,
            false,
            true,
        )
        .unwrap();
        assert_eq!(detail["history"].as_array().unwrap().len(), 1);

        // Verify codial_spec_update transitions draft -> running while tests are pending,
        // and auto-transitions to done once all tasks and tests pass.
        let running = call(
            &ws,
            "spec_update",
            json!({
                "specId": created["specId"],
                "markRunning": true,
                "execution": "## 任务清单\n- [x] T1 [AC1] [N1] 检查中断状态\n\n## 测试\n- [ ] V1 [AC1] `tests/cancel.rs` — 幂等取消\n  - result: PENDING"
            }),
        )
        .unwrap();
        assert_eq!(running["stage"], "running");
        assert_eq!(running["done"], json!(["T1"]));
        assert_eq!(running["revision"], 2);

        let completed = call(
            &ws,
            "spec_update",
            json!({
                "specId": created["specId"],
                "execution": "## 任务清单\n- [x] T1 [AC1] [N1] 检查中断状态\n\n## 测试\n- [x] V1 [AC1] `tests/cancel.rs` — 幂等取消\n  - result: PASS (1/1)"
            }),
        )
        .unwrap();
        assert_eq!(completed["stage"], "done");
        assert_eq!(completed["done"], json!(["T1"]));
        assert_eq!(completed["revision"], 3);
    }

    #[test]
    fn mcp_schemas_avoid_sensitive_redaction_field_names() {
        fn is_sensitive(field: &str) -> bool {
            let low = field.to_ascii_lowercase();
            matches!(
                low.as_str(),
                "scope"
                    | "secret"
                    | "token"
                    | "password"
                    | "passwd"
                    | "credential"
                    | "credentials"
                    | "cookie"
                    | "auth"
                    | "authorization"
                    | "session"
                    | "sessionid"
            ) || low.ends_with("key")
                || low.ends_with("secret")
                || low.ends_with("token")
        }
        fn walk(tool: &str, node: &Value, path: &str, bad: &mut Vec<String>) {
            if let Some(props) = node.get("properties").and_then(Value::as_object) {
                for (k, v) in props {
                    let next = if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    };
                    if is_sensitive(k) {
                        bad.push(format!("{tool}:{next}"));
                    }
                    walk(tool, v, &next, bad);
                }
            }
            if let Some(items) = node.get("items") {
                walk(tool, items, &format!("{path}[]"), bad);
            }
        }
        let (_tmp, ws) = test_workspace();
        let listed = execute(&ws, &json!({"method": "tools/list"}), false, Profile::All).unwrap();
        let mut violations = Vec::new();
        for tool in listed["tools"].as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            walk(name, &tool["inputSchema"], "", &mut violations);
        }
        assert!(
            violations.is_empty(),
            "MCP schemas contain fields prone to upstream CLI redaction: {violations:?}"
        );
    }

    #[test]
    fn mcp_profiles_isolate_tools_and_drop_legacy() {
        let (_tmp, ws) = test_workspace();
        let list = |profile: Profile, ro: bool| -> Vec<String> {
            let res = execute(&ws, &json!({"method": "tools/list"}), ro, profile).unwrap();
            res["tools"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|t| t["name"].as_str().map(str::to_owned))
                .collect()
        };
        let spec = list(Profile::Spec, false);
        assert_eq!(spec, list(Profile::Spec, true));
        assert!(spec.contains(&"codial_spec_get".to_owned()));
        assert!(spec.contains(&"codial_spec_context".to_owned()));
        assert!(!spec.contains(&"codial_spec_write".to_owned()));
        let all_rw = list(Profile::All, false);
        assert!(!all_rw.iter().any(|n| n.contains("work_domain")));
        assert!(!all_rw
            .iter()
            .any(|n| n == "codial_facts" || n == "codial_propose_domains"));

        let classify = list(Profile::Classify, false);
        assert!(classify.contains(&"codial_classify_queue".to_owned()));
        assert!(classify.contains(&"codial_source_excerpt".to_owned()));
        assert!(!classify.contains(&"codial_module_plan_propose".to_owned()));

        let domain = list(Profile::Domain, false);
        assert!(domain.contains(&"codial_business_domain_plan_context".to_owned()));
        assert!(!domain.contains(&"codial_source_excerpt".to_owned()));
        assert!(!domain.contains(&"codial_unit_digest".to_owned()));

        let plan = list(Profile::Plan, false);
        assert!(plan.contains(&"codial_spec_targets".to_owned()));
        assert!(plan.contains(&"codial_spec_create".to_owned()));
        assert!(plan.contains(&"codial_spec_get".to_owned()));
        let dev = list(Profile::Dev, false);
        assert!(dev.contains(&"codial_spec_targets".to_owned()));
        assert!(dev.contains(&"codial_spec_create".to_owned()));
    }

    #[test]
    fn feature_review_keeps_calls_and_human_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let spring = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spring");
        init(tmp.path(), &[spring]).unwrap();
        let ws = Workspace::open(tmp.path().to_owned()).unwrap();
        let facts = ws.scan().unwrap();
        let chain = facts["functionalChains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["anchorMethod"] == "cancel")
            .unwrap();
        let mid = chain["helperMethodIds"][0].as_str().unwrap();
        let (uid, key) = mid.rsplit_once('#').unwrap();
        let query = json!({"unitId":uid,"method":key});
        let ctx = call(&ws, "method_context", query.clone()).unwrap();
        let mut args = json!({"chainId":chain["id"],"methodId":mid,"role":"core","reason":"business rule","fingerprint":ctx["fingerprint"],"validateOnly":true});
        assert_eq!(
            call(&ws, "review_responsibility", args.clone()).unwrap()["updated"],
            0
        );
        assert_eq!(
            ws.load().unwrap()["functionalChains"],
            facts["functionalChains"]
        );
        args["validateOnly"] = json!(false);
        call(&ws, "review_responsibility", args.clone()).unwrap();
        let updated = call(&ws, "method_context", query).unwrap();
        assert!(updated["featureRoles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["chainId"] == chain["id"] && f["responsibility"]["role"] == "core"));
        assert_eq!(ws.load().unwrap()["methodEdges"], facts["methodEdges"]);
        args["role"] = json!("helper");
        ws.review_write("review/responsibility", args.clone())
            .unwrap();
        assert!(call(&ws, "review_responsibility", args)
            .unwrap_err()
            .to_string()
            .contains("human_locked"));
    }

    #[test]
    fn classify_units_accepts_queue_evidence_and_rejects_invalid_batches_atomically() {
        let tmp = tempfile::tempdir().unwrap();
        let spring = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spring");
        init(tmp.path(), &[spring]).unwrap();
        let ws = Workspace::open(tmp.path().to_owned()).unwrap();
        ws.scan().unwrap();
        let call = |name: &str, args: Value| {
            let req = json!({"method":"tools/call","params":{"name":name,"arguments":args}});
            let res = execute(&ws, &req, false, Profile::Classify).unwrap();
            let text = res["content"][0]["text"].as_str().unwrap();
            if res["isError"] == true {
                Err(text.to_owned())
            } else {
                Ok(serde_json::from_str::<Value>(text).unwrap())
            }
        };
        let queue = call(
            "codial_classify_queue",
            json!({"projectId":"project-1","mode":"all"}),
        )
        .unwrap();
        let rows = queue["items"].as_array().unwrap();
        let row = rows
            .iter()
            .find(|r| r["methods"][0]["key"].is_string())
            .unwrap();
        let id = row["unitId"].as_str().unwrap();
        assert_eq!(row["evidenceRef"], json!({"kind":"unit","id":id}));
        let decision = json!({"target":{"unitId":id},"role":{"category":"support"},
            "fingerprint":row["fingerprint"],"reason":"按当前声明和调用复核",
            "evidence":[row["evidenceRef"]]});
        let submit =
            |decisions: Value| call("codial_classify_units", json!({"decisions":decisions}));
        let digest = || call("codial_unit_digest", json!({"unitId":id})).unwrap();
        let original = digest();
        let preview = call(
            "codial_classify_units",
            json!({"validateOnly":true,"decisions":[decision]}),
        )
        .unwrap();
        assert_eq!(preview["validated"], 1);
        assert_eq!(preview["updated"], 0);
        assert_eq!(digest()["decisions"], original["decisions"]);
        assert_eq!(submit(json!([decision])).unwrap()["updated"], 1);
        let saved = digest();
        assert_eq!(saved["decisions"][1]["evidence"], decision["evidence"]);
        assert_eq!(saved["decisions"][1]["source"], "agent");
        assert_eq!(saved["evidenceRef"], row["evidenceRef"]);
        let schema = schema("classify_units");
        assert_eq!(
            schema["inputSchema"]["properties"]["decisions"]["items"]["properties"]["evidence"]
                ["items"]["properties"]["kind"]["enum"],
            json!(["unit", "method", "table"])
        );
        let mut stale = decision.clone();
        stale["fingerprint"] = json!("stale");
        assert!(submit(json!([stale]))
            .unwrap_err()
            .contains("分类依据已变化"));
        let mut change = decision.clone();
        change["role"] = json!({"category":"data"});
        let key = row["methods"][0]["key"].as_str().unwrap();
        let mut method = decision.clone();
        method["target"]["method"] = json!(key);
        method["role"] = json!({"category":"component","layer":"function"});
        for invalid in [
            json!([]),
            json!(null),
            json!("unit"),
            json!([{"kind":"unit","id":"missing"}]),
            json!([{"kind":"method","id":format!("{id}#absent")}]),
            json!([{"kind":"unknown","id":id}]),
            json!([{"kind":"unit","id":" "}]),
        ] {
            method["evidence"] = invalid;
            let error = submit(json!([change, method])).unwrap_err();
            assert!(error.contains("decisions[1].evidence"), "{error}");
        }
        method.as_object_mut().unwrap().remove("evidence");
        assert!(submit(json!([change, method]))
            .unwrap_err()
            .contains("decisions[1].evidence"));
        assert_eq!(digest()["decisions"], saved["decisions"]);
        method["evidence"] = json!([{"kind":"method","id":format!("{id}#{key}")}]);
        assert_eq!(submit(json!([method])).unwrap()["updated"], 1);
    }

    #[test]
    fn business_domain_and_module_planning_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let spring = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spring");
        init(tmp.path(), &[spring]).unwrap();
        let ws = Workspace::open(tmp.path().to_owned()).unwrap();
        ws.scan().unwrap();

        let call_tool = |profile: Profile, name: &str, args: Value| {
            let req = json!({"method": "tools/call", "params": {"name": name, "arguments": args}});
            let res = execute(&ws, &req, false, profile).unwrap();
            let text = res["content"][0]["text"].as_str().unwrap();
            if res["isError"] == true {
                Err(text.to_owned())
            } else {
                Ok(serde_json::from_str::<Value>(text).unwrap())
            }
        };

        // 1. L3 module planning first (confirm a non-auto module)
        let mctx = call_tool(
            Profile::Module,
            "codial_module_plan_context",
            json!({"projectId": "project-1", "limit": 5}),
        )
        .unwrap();
        assert_eq!(mctx["total"], 5);
        assert!(mctx["chains"][0].get("anchorFile").is_none());
        let chain_id = mctx["chains"][0]["chainId"].as_str().unwrap().to_owned();
        let proposal = json!({
            "projectId": "project-1",
            "revision": mctx["revision"],
            "modules": [{
                "id": "mall-order",
                "name": "订单业务",
                "summary": "订单管理模块",
                "rationale": "按直接入口归类",
                "evidence": [{"kind": "chain", "id": chain_id}],
                "chainIds": [{"chainId": chain_id, "name": "核心功能"}]
            }]
        });
        let prop_res = call_tool(Profile::Module, "codial_module_plan_propose", proposal).unwrap();
        let apply_res = call_tool(
            Profile::Module,
            "codial_module_plan_apply",
            json!({"projectId": "project-1", "proposalId": prop_res["proposalId"]}),
        )
        .unwrap();
        assert_eq!(apply_res["applied"], true);

        // 2. L5 business domain planning: reject auto:* module, accept confirmed module
        let catalog = call_tool(Profile::Domain, "codial_business_domains", json!({})).unwrap();
        assert!(catalog["businessDomains"].is_array());
        let dctx = call_tool(
            Profile::Domain,
            "codial_business_domain_plan_context",
            json!({"limit": 10}),
        )
        .unwrap();
        let confirmed = dctx["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "mall-order")
            .unwrap();
        let auto_mod = dctx["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"].as_str().is_some_and(|s| s.starts_with("auto:")));
        if let Some(am) = auto_mod {
            let bad = json!({
                "revision": dctx["revision"],
                "domains": [{
                    "id": "bd-bad",
                    "name": "非法自动域",
                    "summary": "测试",
                    "rationale": "测试",
                    "evidence": [{"kind": "module", "id": am["id"]}],
                    "members": [{"projectId": am["projectId"], "moduleId": am["id"], "scope": "all"}]
                }]
            });
            assert!(
                call_tool(Profile::Domain, "codial_business_domain_plan_propose", bad).is_err()
            );
        }

        let bd_prop = call_tool(
            Profile::Domain,
            "codial_business_domain_plan_propose",
            json!({
                "revision": dctx["revision"],
                "domains": [{
                    "id": "bd-order",
                    "name": "订单履约",
                    "summary": "跨工程订单履约域",
                    "rationale": "以订单模块为核心能力",
                    "evidence": [{"kind": "module", "id": confirmed["id"]}],
                    "members": [{"projectId": confirmed["projectId"], "moduleId": confirmed["id"], "scope": "all", "role": "core"}]
                }]
            }),
        )
        .unwrap();
        let bd_apply = call_tool(
            Profile::Domain,
            "codial_business_domain_plan_apply",
            json!({"proposalId": bd_prop["proposalId"]}),
        )
        .unwrap();
        assert_eq!(bd_apply["applied"], true);

        // 3. L0 digest + bounded source_excerpt + layer_status
        let status = call_tool(Profile::Classify, "codial_layer_status", json!({})).unwrap();
        assert!(status["l0"]["totalUnits"].as_u64().unwrap() > 0);
        let facts = ws.load().unwrap();
        let uid = facts["units"][0]["id"].as_str().unwrap();
        let digest = call_tool(
            Profile::Classify,
            "codial_unit_digest",
            json!({"unitId": uid}),
        )
        .unwrap();
        assert_eq!(digest["unitId"], uid);
        let excerpt = call_tool(
            Profile::Classify,
            "codial_source_excerpt",
            json!({"unitId": uid, "reason": "核对类头部注解与字段"}),
        )
        .unwrap();
        assert!(excerpt["linesReturned"].as_u64().unwrap() > 0);
    }
}
