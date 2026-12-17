use crate::{query::filter, Workspace};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const READ: &[&str] = &[
    "skill_list",
    "skill_get",
    "status",
    "facts",
    "units",
    "links",
    "entries",
    "chains",
    "tables",
    "modules",
    "search",
    "drift",
    "taxonomy",
    "domains",
    "graph",
    "functional_chains",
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
];
const WRITE: &[&str] = &[
    "scan",
    "classify_units",
    "classify_revert",
    "propose_domains",
    "module_plan_propose",
    "module_plan_apply",
    "apply_domains",
    "doc_create",
    "skill_create",
    "plan_propose",
    "plan_apply",
    "intent_set",
    "annotation_set",
    "activity_revert",
];
fn schema(name: &str) -> Value {
    let string = json!({"type":"string"});
    let target = json!({"type":"object","properties":{"unitId":string,"method":string},"required":["unitId"]});
    let mut fields = json!({});
    let mut required = vec![];
    match name {
        "module_plan_context" => {
            required.push("projectId");
            fields["offset"] = json!({"type":"integer","minimum":0});
            fields["limit"] = json!({"type":"integer","minimum":1,"maximum":100});
        }
        "module_plan_propose" => {
            required.extend(["projectId", "revision", "modules"]);
            fields["modules"] = json!({"type":"array","minItems":1,"items":{
                "type":"object","additionalProperties":false,
                "required":["id","name","summary","rationale","chainIds"],
                "properties":{
                    "id":{"type":"string","description":"沿用已确认的 Agent 模块 ID，或使用工程唯一的新 ID，不能使用 auto: 前缀"},
                    "name":string,"summary":string,"rationale":string,
                    "chainIds":{"type":"array","minItems":1,"items":{
                        "type":"object","additionalProperties":false,"required":["chainId","name"],
                        "properties":{"chainId":string,"name":string,"group":string}
                    }}
                }
            }});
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
            fields["decisions"] = json!({"type":"array","items":{"type":"object","properties":{
                "target":target,"role":{"type":"object","properties":{"category":{"enum":["component","support","data","unclassified"]},"layer":{"enum":["entry","function","foundation"]}},"required":["category"]},
                "reason":string,"step":string,"confidence":{"type":"number","minimum":0,"maximum":1},"fingerprint":string,"evidence":{"type":"array","items":{"type":"object"}}
            },"required":["target","role"]}});
            required.push("decisions");
        }
        "classify_revert" => {
            fields["targets"] = json!({"type":"array","items":target});
            required.push("targets");
        }
        "plan_propose" | "propose_domains" => {
            fields["domains"] = json!({"type":"array","items":{"type":"object","properties":{"id":string,"projectId":string,"name":string,"summary":string,"rationale":string,"chainIds":{"type":"array","items":{"type":"object","properties":{"chainId":string,"name":string,"group":string,"belong":{"enum":["primary","secondary"]}},"required":["chainId"]}}},"required":["id","projectId","chainIds"]}});
            if name == "plan_propose" {
                fields["modules"] = fields["domains"].take();
                fields.as_object_mut().unwrap().remove("domains");
                required.push("modules");
            } else {
                required.push("domains");
            }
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
            fields = json!({"projectId":string,"stack":string,"reasonTag":{"enum":["stale-override","unclassified","low-confidence","conflicted-methods"]}});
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
    let read = READ.contains(&name);
    let description = match name {
        "module_plan_context" => "分页读取工程功能、当前归属、人工锁和待应用提案。按 nextOffset 翻页至 null，revision 变化时重新读取。调用依赖不代表同模块。",
        "module_plan_propose" => "用最新 revision 提交工程级业务模块增量提案，替换该工程上一次未应用草稿。按业务职责归纳核心实现方法，填写功能名和依据。每条链路仅一个主归属，省略的链路保持原状，跳过 locked。返回 proposalId，尚未应用。",
        "module_plan_apply" => "按 projectId 和 proposalId 应用指定业务模块提案。保留未涉及的链路和人工确认项，拒绝过期提案。",
        "skill_list"=>"List enabled Codial skills for this agent",
        "skill_get"=>"Read instructions for a selected Codial skill by name",
        "project_profile"=>"查询工程入口、核心、出口、资源与已匹配的上下游工程",
        "exit_points"=>"从工程、单元、方法或链路查询出口位置和上游方法",
        "contract_matches"=>"查询 HTTP 出口对应的服务入口、匹配依据与候选，支持反查",
        "classify_queue" => "列出未归类、置信度不足或裁决已过期的单元，附结构指纹",
        "classify_explain" => "查询静态判定、单元与方法裁决及是否过期",
        "classify_units" => {
            "提交 Agent 分类。component 必须指定层级。method 使用队列中的完整方法标识，重载须含参数类型。建议附上指纹，不能覆盖人工确认"
        }
        "classify_revert" => "撤销指定 Agent 分类",
        "functional_chains" => "按 projectId 或 chainId 查询功能。Spring 优先核对直接入口、directTables 与核心方法，calledChainIds 是依赖，indirect 入口仅表示间接触达",
        "propose_domains" => "提交完整模块提案，保留原有已确认归属。用功能 ID 分配主模块，可填写业务名称、功能分组、归纳理由。不要因共享表或跨业务调用合并模块",
        "apply_domains" => "以 Agent 身份应用待处理的模块提案",
        "scan" => "增量扫描当前工作区，返回统计信息",
        _ => name,
    };
    json!({"name":format!("codial_{name}"),"description":format!("Codial {description}"),
        "inputSchema":{"type":"object","properties":fields,"required":required},"annotations":{"readOnlyHint":read}})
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
        return Ok(json!({"name":skill.name,"content":skill.content}));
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
        "module_plan_context" | "module_plan_propose" | "module_plan_apply" => {
            ws.module_plan(name, &args)?
        }
        "scan" => ws.status(&ws.scan_with(serde_json::from_value(args)?)?),
        "classify_units" => ws.agent_review("classify/units", args)?,
        "classify_revert" => ws.agent_review("classify/revert", args)?,
        "plan_propose" => ws.configure("plan/propose", args, &ws.load()?)?.1,
        "plan_apply" => {
            ws.configure("plan/apply", json!({"confirmedBy":"agent"}), &ws.load()?)?
                .1
        }
        "doc_create" => ws.agent_review("annotations/doc", args)?,
        "skill_create" => ws.agent_review("annotations/skill", args)?,
        "annotation_set" => ws.agent_review("annotations", args)?,
        "activity_revert" => ws.agent_review("activity/revert", args)?,
        "propose_domains" => ws.configure("domains", args, &ws.load()?)?.1,
        "apply_domains" => {
            ws.configure("domains/apply", json!({"confirmedBy":"agent"}), &ws.load()?)?
                .1
        }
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
        "facts" => ws.load()?,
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
fn execute(ws: &Workspace, request: &Value, read_only: bool) -> Result<Value, (i32, String)> {
    let params = &request["params"];
    match request["method"].as_str() {
        Some("initialize") => Ok(json!({"protocolVersion":"2025-06-18",
            "capabilities":{"tools":{}},"serverInfo":{"name":"codial","version":env!("CARGO_PKG_VERSION")}})),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => {
            let tools: Vec<_> = READ
                .iter()
                .chain(WRITE.iter().filter(|_| !read_only))
                .map(|name| schema(name))
                .collect();
            Ok(json!({"tools":tools}))
        }
        Some("tools/call") => {
            let key = params["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("codial_"))
                .filter(|k| READ.contains(k) || (!read_only && WRITE.contains(k)))
                .ok_or((-32602, "Unknown tool".into()))?;
            match call(
                ws,
                key,
                params.get("arguments").cloned().unwrap_or(json!({})),
            ) {
                Ok(result) => Ok(json!({"content":[{"type":"text","text":result.to_string()}]})),
                Err(error) => Ok(
                    json!({"isError":true,"content":[{"type":"text","text":format!("{error:#}")}]}),
                ),
            }
        }
        _ => Err((-32601, "Unknown method".into())),
    }
}

pub fn run(ws: &Workspace, read_only: bool) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?).unwrap_or(Value::Null);
        if request.get("id").is_none() && request["method"].is_string() {
            continue;
        }
        let mut response = json!({"jsonrpc":"2.0","id":request["id"]});
        if request.is_null() {
            response["error"] = json!({"code":-32700,"message":"Parse error"});
        } else if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
            response["error"] = json!({"code":-32600,"message":"Invalid request"});
        } else {
            match execute(ws, &request, read_only) {
                Ok(v) => response["result"] = v,
                Err((code, message)) => response["error"] = json!({"code":code,"message":message}),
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
        let init_res = execute(&ws, &json!({"method": "initialize"}), true).unwrap();
        assert_eq!(init_res["serverInfo"]["name"], "codial");
        assert!(execute(&ws, &json!({"method": "ping"}), true).is_ok());
    }

    #[test]
    fn mcp_tools_list_respects_read_only_mode() {
        let (_tmp, ws) = test_workspace();
        let ro = execute(&ws, &json!({"method": "tools/list"}), true).unwrap();
        let rw = execute(&ws, &json!({"method": "tools/list"}), false).unwrap();

        let ro_names: Vec<&str> = ro["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        let rw_names: Vec<&str> = rw["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();

        assert_eq!(ro_names.len(), READ.len());
        assert_eq!(rw_names.len(), READ.len() + WRITE.len());
        assert!(!ro_names.contains(&"codial_scan"));
        assert!(rw_names.contains(&"codial_scan"));
        assert!(ro_names.contains(&"codial_module_plan_context"));
        assert!(!ro_names.contains(&"codial_module_plan_apply"));
        assert!(rw_names.contains(&"codial_module_plan_propose"));
    }

    #[test]
    fn project_module_planning_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let spring =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../application/tests/spring");
        init(&LocalStore, tmp.path(), &[spring]).unwrap();
        let ws = Workspace::open(tmp.path().to_owned(), Arc::new(LocalStore)).unwrap();
        ws.scan().unwrap();
        let invoke = |tool: &str, args: Value| {
            let req = json!({"method":"tools/call","params":{"name":format!("codial_module_plan_{tool}"),"arguments":args}});
            let res = execute(&ws, &req, false).unwrap();
            let text = res["content"][0]["text"].as_str().unwrap();
            if res["isError"] == true {
                Err(text.to_string())
            } else {
                Ok(serde_json::from_str::<Value>(text).unwrap())
            }
        };
        let page = json!({"projectId":"project-1","limit":1});
        let ctx = invoke("context", page.clone()).unwrap();
        assert_eq!(ctx["total"], 5);
        assert_eq!(ctx["nextOffset"], 1);
        let chain = &ctx["chains"][0]["chainId"];
        let second = invoke("context", json!({"projectId":"project-1","offset":1})).unwrap();
        assert_ne!(second["chains"][0]["chainId"], *chain);
        assert_eq!(second["revision"], ctx["revision"]);
        let mut proposal = json!({"projectId":"project-1","revision":ctx["revision"],"modules":[{
            "id":"mall-feature","name":"业务","summary":"测试模块","rationale":"按直接入口归类",
            "chainIds":[{"chainId":chain,"name":"功能一"}]
        }]});
        let first = invoke("propose", proposal.clone()).unwrap();
        let preview = invoke("context", page.clone()).unwrap();
        assert_eq!(preview["pending"]["proposalId"], first["proposalId"]);
        assert_eq!(preview["chains"][0]["current"]["status"], "automatic");
        assert_eq!(preview["chains"][0]["proposed"]["featureName"], "功能一");
        proposal["modules"][0]["name"] = json!("新模块");
        let next = invoke("propose", proposal.clone()).unwrap();
        let apply = |p: &Value| {
            invoke(
                "apply",
                json!({"projectId":"project-1","proposalId":p["proposalId"]}),
            )
        };
        assert!(apply(&first).is_err());
        assert_eq!(apply(&next).unwrap()["applied"], true);
        assert!(apply(&next).is_err());
        assert!(invoke("propose", proposal).is_err());
        let result = invoke("context", page).unwrap();
        assert_eq!(result["chains"][0]["current"]["name"], "新模块");
        assert_eq!(result["chains"][0]["current"]["featureName"], "功能一");
        assert!(result["pending"].is_null());
    }

    #[test]
    fn mcp_tools_call_rejects_write_in_readonly_and_runs_read() {
        let (_tmp, ws) = test_workspace();
        let blocked = execute(
            &ws,
            &json!({"method": "tools/call", "params": {"name": "codial_scan", "arguments": {}}}),
            true,
        );
        assert!(blocked.is_err());

        let status = execute(
            &ws,
            &json!({"method": "tools/call", "params": {"name": "codial_status", "arguments": {}}}),
            true,
        )
        .unwrap();
        assert!(status.get("isError").is_none());
        let text = status["content"][0]["text"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(text).unwrap();
        assert_eq!(parsed["totals"]["projects"], 0);
    }
}
