use crate::{query::filter, Workspace};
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
            _ => Self::All,
        }
    }

    fn read_tools(self) -> &'static [&'static str] {
        match self {
            Self::Plan => &[
                "layer_status",
                "classify_queue",
                "module_plan_context",
                "business_domains",
                "business_domain_plan_context",
                "contract_matches",
                "unit_digest",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Project => &[
                "layer_status",
                "classify_queue",
                "module_plan_context",
                "unit_digest",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Classify => &[
                "layer_status",
                "classify_queue",
                "unit_digest",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Module => &[
                "layer_status",
                "module_plan_context",
                "unit_digest",
                "source_excerpt",
                "skill_list",
                "skill_get",
            ],
            Self::Domain => &[
                "layer_status",
                "business_domains",
                "business_domain_context",
                "business_domain_plan_context",
                "contract_matches",
                "skill_list",
                "skill_get",
            ],
            Self::Dev => &[
                "layer_status",
                "spec_read",
                "spec_check",
                "change_summary",
                "relations",
                "functional_chains",
                "contract_matches",
                "exit_points",
                "project_profile",
                "unit_digest",
                "business_domains",
                "business_domain_context",
                "target_context",
                "annotations_list",
                "skill_list",
                "skill_get",
            ],
            Self::All => &[
                "layer_status",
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
                "spec_read",
                "spec_check",
                "unit_digest",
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
            Self::Plan => &[
                "classify_units",
                "classify_revert",
                "module_plan_propose",
                "module_plan_apply",
                "business_domain_plan_propose",
                "business_domain_plan_apply",
                "layer_feedback",
            ],
            Self::Project => &[
                "classify_units",
                "classify_revert",
                "module_plan_propose",
                "module_plan_apply",
                "layer_feedback",
            ],
            Self::Classify => &["classify_units", "classify_revert"],
            Self::Module => &[
                "module_plan_propose",
                "module_plan_apply",
                "layer_feedback",
            ],
            Self::Domain => &[
                "business_domain_plan_propose",
                "business_domain_plan_apply",
                "layer_feedback",
            ],
            Self::Dev => &[
                "spec_write",
                "scan",
                "doc_create",
                "skill_create",
                "annotation_set",
                "layer_feedback",
            ],
            Self::All => &[
                "scan",
                "classify_units",
                "classify_revert",
                "spec_write",
                "business_domain_plan_propose",
                "business_domain_plan_apply",
                "module_plan_propose",
                "module_plan_apply",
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

fn schema(name: &str) -> Value {
    let string = json!({"type":"string"});
    let target = json!({"type":"object","properties":{"unitId":string,"method":string},"required":["unitId"]});
    let evidence_arr = json!({
        "type": "array",
        "minItems": 1,
        "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["kind", "id"],
            "properties": {
                "kind": string,
                "id": string
            }
        }
    });
    let mut fields = json!({});
    let mut required = vec![];
    match name {
        "layer_status" => {
            fields["projectId"] = string.clone();
        }
        "unit_digest" => {
            required.push("unitId");
            fields["method"] = string.clone();
        }
        "source_excerpt" => {
            required.extend(["unitId", "reason"]);
            fields["method"] = string.clone();
            fields["reason"] = json!({"type":"string","description":"说明缺少哪项结构化依据，为何需要查看该方法源码切片"});
        }
        "layer_feedback" => {
            required.extend(["fromLayer", "toLayer", "targets", "issue"]);
            fields["fromLayer"] = json!({"enum":["L1","L2","L3","L4","L5"]});
            fields["toLayer"] = json!({"enum":["L0","L1","L2","L3","L4"]});
            fields["targets"] = json!({
                "type":"array","minItems":1,
                "items":{"type":"object","required":["kind","id"],"properties":{"kind":{"enum":["unit","chain","module"]},"id":string}}
            });
            fields["issue"] = string.clone();
            fields["suggestion"] = json!({"type":"object"});
            fields["evidence"] = evidence_arr.clone();
        }
        "change_summary" => {}
        "spec_read" | "spec_check" => required.extend(["projectId", "moduleId"]),
        "spec_write" => {
            required.extend(["projectId", "moduleId", "revision", "kind", "content"]);
            fields["kind"] = json!({"enum":["project","engineering","module","spec","dev"]});
        }
        "business_domains" => {}
        "business_domain_context" => required.push("id"),
        "business_domain_plan_apply" => required.push("proposalId"),
        "business_domain_plan_propose" => {
            required.extend(["revision", "domains"]);
            fields["apply"] = json!({"type":"boolean","description":"设为 true 时校验通过后一步直接应用生效，跳过单独 apply 往返"});
            fields["domains"] = json!({
                "type":"array","minItems":1,
                "items":{
                    "type":"object","additionalProperties":false,
                    "required":["id","name","summary","rationale","members","evidence"],
                    "properties":{
                        "id":string,"name":string,"summary":string,"rationale":string,
                        "evidence": evidence_arr.clone(),
                        "members":{
                            "type":"array","minItems":1,
                            "items":{
                                "type":"object","additionalProperties":false,
                                "required":["projectId","moduleId","scope"],
                                "properties":{
                                    "projectId":string,
                                    "moduleId":string,
                                    "scope":{"enum":["all","selected"]},
                                    "role":{"enum":["core","support"]},
                                    "chainIds":{"type":"array","items":string}
                                }
                            }
                        }
                    }
                }
            });
        }
        "business_domain_plan_context" => {
            fields["offset"] = json!({"type":"integer","minimum":0});
            fields["limit"] = json!({"type":"integer","minimum":1,"maximum":50});
        }
        "module_plan_context" => {
            required.push("projectId");
            fields["offset"] = json!({"type":"integer","minimum":0});
            fields["limit"] = json!({"type":"integer","minimum":1,"maximum":60});
            fields["filter"] = json!({"enum":["all","unassigned","auto"]});
        }
        "module_plan_propose" => {
            required.extend(["projectId", "revision", "modules"]);
            fields["apply"] = json!({"type":"boolean","description":"设为 true 时校验通过后一步直接应用生效，跳过单独 apply 往返"});
            fields["modules"] = json!({
                "type":"array","minItems":1,
                "items":{
                    "type":"object","additionalProperties":false,
                    "required":["id","name","summary","rationale","chainIds","evidence"],
                    "properties":{
                        "id":{"type":"string","description":"沿用已确认的 Agent 模块 ID，或使用工程唯一的新 ID，不能使用 auto: 前缀"},
                        "name":string,"summary":string,"rationale":string,
                        "evidence": evidence_arr.clone(),
                        "chainIds":{
                            "type":"array","minItems":1,
                            "items":{
                                "type":"object","additionalProperties":false,
                                "required":["chainId","name"],
                                "properties":{"chainId":string,"name":string,"group":string}
                            }
                        }
                    }
                }
            });
        }
        "module_plan_apply" => required.extend(["projectId", "proposalId"]),
        "skill_get" => {
            fields["name"] = string.clone();
            required.push("name");
        }
        "skill_list" => {}
        "project_profile" => required.push("projectId"),
        "exit_points" | "contract_matches" => {
            for &k in codial_application::query::BOUNDARY_FILTERS {
                fields[k] = if matches!(k, "offset" | "limit") {
                    json!({"type":"integer","minimum":0})
                } else {
                    string.clone()
                };
            }
        }
        "classify_units" => {
            fields["decisions"] = json!({
                "type":"array","minItems":1,
                "items":{
                    "type":"object",
                    "properties":{
                        "target":target,
                        "role":{"type":"object","properties":{"category":{"enum":["component","support","data","unclassified"]},"layer":{"enum":["entry","function","foundation"]}},"required":["category"]},
                        "reason":string,
                        "step":string,
                        "confidence":{"type":"number","minimum":0,"maximum":1},
                        "fingerprint":string,
                        "evidence": evidence_arr
                    },
                    "required":["target","role","reason","fingerprint","evidence"]
                }
            });
            required.push("decisions");
        }
        "classify_revert" => {
            fields["targets"] = json!({"type":"array","items":target});
            required.push("targets");
        }
        "skill_create" | "doc_create" | "annotation_set" => {
            fields = json!({"target":{"type":"object","properties":{"kind":string,"id":string},"required":["kind","id"]},"goal":string,"summary":string,"status":string,"progress":{"type":"number"}});
            required.push("target");
            if name != "annotation_set" {
                let label = if name == "doc_create" { "title" } else { "id" };
                fields[label] = string.clone();
                fields["content"] = string.clone();
                fields["kind"] = string.clone();
                fields["description"] = string.clone();
                required.push(label);
            }
        }
        "target_context" => required.extend(["kind", "id"]),
        "intent_set" => required.push("content"),
        "activity_revert" => required.push("entryId"),
        "classify_queue" => {
            fields = json!({
                "projectId": string,
                "stack": string,
                "mode": {"enum": ["review", "all"]},
                "reasonTag": {"enum": ["upstream-feedback", "stale-override", "unclassified", "low-confidence", "conflicted-methods", "confirmed"]},
                "offset": {"type": "integer", "minimum": 0},
                "limit": {"type": "integer", "minimum": 1, "maximum": 50}
            });
        }
        "classify_explain" => required.push("unitId"),
        "relations" => required.push("id"),
        "search" => required.push("q"),
        "scan" => {
            for k in ["projects", "stacks"] {
                fields[k] = json!({"type":"array","items":string});
            }
        }
        _ => {
            for key in [
                "projectId",
                "kind",
                "id",
                "stack",
                "unitId",
                "chainId",
                "layer",
                "category",
                "dimension",
                "action",
                "actor",
                "target",
            ] {
                fields[key] = string.clone();
            }
        }
    }
    for key in &required {
        if fields[*key].is_null() {
            fields[*key] = string.clone();
        }
    }
    let read = Profile::All.read_tools().contains(&name);
    let description = match name {
        "layer_status" => "读取各层健康度概要（<2KB）：解析问题、L1 待复核数、L3 自动模块数、L5 草案与待处理反馈。规划前第一步先调用。",
        "unit_digest" => "按 unitId 读取单个类的完整结构摘要（类/方法注释首句、签名、注解、调用解析状态、读写表、规模、带层级的上下游邻居及判定依据），替代读源码。",
        "source_excerpt" => "受控按需源码摘录：仅在结构化摘要不足以判断时调用。按 unitId + method 返回最多 80 行精确方法切片，必填 reason，禁止用于批量扫描源码。",
        "layer_feedback" => "上行反馈：上层分析发现下层分类/链路/模块错误时提交结构化反馈，进入下层复核队列，不在上层强行绕过。",
        "change_summary" => "读取最近一次代码扫描的单元、链路、模块、契约变化及受影响的业务域，按需复核新增功能归属。",
        "spec_read" => "获取项目、工程、模块档案，需求、开发文档及各自 revision、当前功能、业务域和依赖。",
        "spec_check" => "核对当前模块任务、验收清单、代码功能和依赖。仅汇报清单，不代表测试通过。",
        "spec_write" => "按 spec_read 对应文档 revision 保存 Markdown。档案保留三节，决策只追加。需求 spec 和开发 dev 用 status: active、相同 change 和 Markdown 复选框。验收归档由用户确认。",
        "business_domains" => "列出跨工程业务域、各工程 L3 完成度及待审核草案。人工业务域不可覆盖。",
        "business_domain_context" => "按业务域 id 查看工程、成员、域内功能关系及失效引用。",
        "business_domain_plan_context" => "按模块分页读取跨工程业务域规划证据与出边，保持 revision 一致，按 nextOffset 翻页至 null。不读取类、方法与源码。",
        "business_domain_plan_propose" => "提交增量业务域提案，替换上一份草案。仅引用已确认模块（禁用 auto:*），核心成员用 role: core（单功能全局唯一主域），共享能力用 role: support，必填可校验 evidence ID。",
        "business_domain_plan_apply" => "仅在用户明确要求应用时，按 proposalId 应用指定业务域草案，保留未提及项与人工项。",
        "module_plan_context" => "分页读取工程功能、锚点方法摘要、链路质量、L1 健康度、人工锁和待应用提案。按 nextOffset 翻页至 null，优先处理未归属/自动链路。",
        "module_plan_propose" => "用最新 revision 提交工程级业务模块增量提案。按业务职责归纳核心实现方法，必填可校验 evidence ID。每条链路仅一个主归属，跳过 locked。返回 proposalId，尚未应用。",
        "module_plan_apply" => "按 projectId 和 proposalId 应用指定业务模块提案（支持对象级冲突校验）。保留未涉及的链路和人工确认项。",
        "skill_list" => "List enabled Codial skills for this agent",
        "skill_get" => "Read instructions for a selected Codial skill by name",
        "project_profile" => "查询工程入口、核心、出口、资源与已匹配的上下游工程",
        "exit_points" => "从工程、单元、方法或链路查询出口位置和上游方法",
        "contract_matches" => "查询 HTTP 出口对应的服务入口、匹配依据与候选，支持反查",
        "classify_queue" => "分页列出待复核单元（含类/方法精简摘要、带层级的上下游邻居和指纹），可直接据此批量裁决，无需逐个读源码。",
        "classify_explain" => "查询静态判定、单元与方法裁决及是否过期",
        "classify_units" => "批量提交 Agent 分类裁决。必须携带当前 fingerprint、reason 与可校验 evidence ID，不能覆盖人工确认。",
        "classify_revert" => "撤销指定 Agent 分类",
        "functional_chains" => "按 projectId 或 chainId 查询功能。Spring 优先核对直接入口、directTables 与核心方法，calledChainIds 是依赖，indirect 入口仅表示间接触达",
        "scan" => "增量扫描当前工作区，返回统计信息",
        _ => name,
    };
    json!({
        "name": format!("codial_{name}"),
        "description": format!("Codial {description}"),
        "inputSchema": {"type": "object", "properties": fields, "required": required},
        "annotations": {"readOnlyHint": read}
    })
}

fn call(ws: &Workspace, name: &str, args: Value) -> anyhow::Result<Value> {
    if matches!(name, "skill_list" | "skill_get") {
        let id = std::env::var("CODIAL_AGENT_ID").unwrap_or_default();
        let catalog = codial_infra::capabilities::load()?.resolve(&id);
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
        "layer_status" => ws.layer_status(&ws.load()?, args["projectId"].as_str())?,
        "unit_digest" => ws.unit_digest(
            &ws.load()?,
            args["unitId"].as_str().unwrap_or_default(),
            args["method"].as_str(),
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
        "change_summary" => crate::http::incremental::latest(&ws),
        "spec_read" | "spec_write" | "spec_check" => {
            crate::spec::handle(&ws, &ws.load()?, &name[5..], &args)?
        }
        "business_domains" | "business_domain_context" | "business_domain_plan_context" => {
            let graph = codial_application::workbench::project(&ws.load()?, &ws.config);
            codial_application::business_domains::context(&graph, name, &args)?
        }
        "business_domain_plan_propose" => {
            ws.configure("business-domains/propose", args, &ws.load()?)?
                .1
        }
        "business_domain_plan_apply" => {
            ws.configure("business-domains/apply", args, &ws.load()?)?.1
        }
        "module_plan_context" | "module_plan_propose" | "module_plan_apply" => {
            ws.module_plan(name, &args)?
        }
        "scan" => {
            let previous = ws.load()?;
            let mut data = ws.scan_with(serde_json::from_value(args)?)?;
            crate::http::incremental::publish(&ws, &previous, &mut data);
            ws.status(&data)
        }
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
    let params = &request["params"];
    let read_list = profile.read_tools();
    let write_list = profile.write_tools();
    match request["method"].as_str() {
        Some("initialize") => Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "codial", "version": env!("CARGO_PKG_VERSION")}
        })),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => {
            let tools: Vec<_> = read_list
                .iter()
                .chain(write_list.iter().filter(|_| !read_only))
                .map(|name| schema(name))
                .collect();
            Ok(json!({"tools": tools}))
        }
        Some("tools/call") => {
            let key = params["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("codial_"))
                .filter(|k| read_list.contains(k) || (!read_only && write_list.contains(k)))
                .ok_or((-32602, "Unknown tool".into()))?;
            match call(
                ws,
                key,
                params.get("arguments").cloned().unwrap_or(json!({})),
            ) {
                Ok(result) => Ok(json!({"content": [{"type": "text", "text": result.to_string()}]})),
                Err(error) => Ok(
                    json!({"isError": true, "content": [{"type": "text", "text": format!("{error:#}")}]}),
                ),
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
                Err((code, message)) => response["error"] = json!({"code": code, "message": message}),
            }
        }
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use codial_application::workspace::init;
    use codial_infra::LocalStore;
    use std::sync::Arc;

    fn test_workspace() -> (tempfile::TempDir, Workspace) {
        let tmp = tempfile::tempdir().expect("create tempdir");
        init(&LocalStore, tmp.path(), &[]).expect("init workspace");
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore)).expect("open ws");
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
        let all_rw = list(Profile::All, false);
        assert!(!all_rw.iter().any(|n| n.contains("work_domain")));
        assert!(!all_rw.iter().any(|n| n == "codial_facts" || n == "codial_propose_domains"));

        let classify = list(Profile::Classify, false);
        assert!(classify.contains(&"codial_classify_queue".to_owned()));
        assert!(classify.contains(&"codial_source_excerpt".to_owned()));
        assert!(!classify.contains(&"codial_module_plan_propose".to_owned()));

        let domain = list(Profile::Domain, false);
        assert!(domain.contains(&"codial_business_domain_plan_context".to_owned()));
        assert!(!domain.contains(&"codial_source_excerpt".to_owned()));
        assert!(!domain.contains(&"codial_unit_digest".to_owned()));
    }

    #[test]
    fn business_domain_and_module_planning_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let spring =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../application/tests/spring");
        init(&LocalStore, tmp.path(), &[spring]).unwrap();
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore)).unwrap();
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
            assert!(call_tool(Profile::Domain, "codial_business_domain_plan_propose", bad).is_err());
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
