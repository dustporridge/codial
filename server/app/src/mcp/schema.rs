use super::*;
pub(super) fn schema(name: &str) -> Value {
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
        "spec_targets" => fields["query"] = string.clone(),
        "spec_create" => {
            required.extend(["workspaceId", "title", "spec", "execution", "associations"]);
            fields["associations"] = json!({
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["role", "kind"],
                    "properties": {
                        "role": {"type": "string", "enum": ["core", "collaborator", "reference"]},
                        "kind": {"type": "string", "enum": ["workspace", "project", "domain", "module"]},
                        "projectId": string,
                        "domainId": string,
                        "moduleId": string
                    }
                }
            });
        }
        "spec_update" => {
            required.push("specId");
            fields["specId"] = string.clone();
            fields["revision"] = json!({"type": "integer", "minimum": 1, "description": "可选，传入最新 revision 防止并发覆盖"});
            fields["title"] = string.clone();
            fields["spec"] = json!({"type": "string", "description": "更新后的完整需求文档 Markdown"});
            fields["execution"] = json!({"type": "string", "description": "更新后的完整开发文档 Markdown（可勾选 T* 任务并回写 V* 测试结果）"});
            fields["supplementId"] = json!({"type": "string", "description": "可选，需更新的选配文档类型（如 migration/api/ui）"});
            fields["supplementContent"] = json!({"type": "string", "description": "与 supplementId 配套的选配文档正文"});
            fields["done"] = json!({"type": "array", "items": string, "description": "可选，已完成任务编号列表，如 [\"T1\",\"T2\"]"});
            fields["markRunning"] = json!({"type": "boolean", "description": "设为 true 时自动将待执行 Spec 推进为执行中（running）"});
        }
        "spec_get" | "spec_context" => {
            fields["specId"] = string.clone();
            required.push("specId");
        }
        "note_sync_state" => {
            fields["kind"] = json!({"type": "string", "enum": ["workspace", "project", "domain"], "description": "可选，指定单个节点类型；省略时返回全部三层节点（工作台/工程/业务域）的增量同步队列"});
            fields["projectId"] = json!({"type": "string", "description": "当 kind=project 时必填"});
            fields["domainId"] = json!({"type": "string", "description": "当 kind=domain 时必填"});
            fields["includeClean"] = json!({"type": "boolean", "description": "可选，设为 true 时也返回 clean 节点的正文与事实摘要（默认仅返回 missing/stale 节点详情以节省上下文）"});
        }
        "note_save" => {
            let note_item = json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "content"],
                "properties": {
                    "kind": {"type": "string", "enum": ["workspace", "project", "domain"]},
                    "projectId": string,
                    "domainId": string,
                    "content": {"type": "string", "description": "完整的结构化 Markdown 状态文档正文（使用 ## 一级节与 ### 简短标题 + 正文）"},
                    "revision": {"type": "string", "description": "可选，传入 note_sync_state 返回的 revision 用于乐观锁校验"}
                }
            });
            fields["kind"] = json!({"type": "string", "enum": ["workspace", "project", "domain"], "description": "单节点写入时传入；批量写入时改用 items 数组"});
            fields["projectId"] = string.clone();
            fields["domainId"] = string.clone();
            fields["content"] = json!({"type": "string", "description": "单节点写入时的完整结构化 Markdown 正文"});
            fields["revision"] = json!({"type": "string", "description": "可选，单节点写入时的乐观锁 revision"});
            fields["items"] = json!({"type": "array", "minItems": 1, "items": note_item, "description": "批量写入多个节点状态文档"});
        }
        "ui_list" => {
            fields["projectId"] = string.clone();
        }
        "ui_get" => {
            fields["designId"] = string.clone();
            fields["version"] = json!({"type":"integer","minimum":1});
            required.push("designId");
        }
        "ui_save_revision" => {
            fields["designId"] = json!({"type":"string","description":"已有 UI 设计 ID；留空时将按 title 新建一个 UI 设计节点"});
            fields["title"] = string.clone();
            fields["kind"] = json!({"type":"string","enum":["page","component"]});
            fields["sourceType"] = json!({"type":"string","enum":["prototype","external_link","image"]});
            fields["projectId"] = string.clone();
            fields["targetUnitId"] = string.clone();
            fields["targetUnitName"] = string.clone();
            fields["html"] = json!({"type":"string","description":"完整可预览的自包含 HTML/CSS/JS 原型代码"});
            fields["externalUrl"] = string.clone();
            fields["imageDataUrl"] = string.clone();
            fields["note"] = string.clone();
            fields["description"] = string.clone();
            fields["specId"] = string.clone();
        }
        "ui_update" => {
            fields["designId"] = string.clone();
            fields["title"] = string.clone();
            fields["kind"] = json!({"type":"string","enum":["page","component"]});
            fields["sourceType"] = json!({"type":"string","enum":["prototype","external_link","image"]});
            fields["projectId"] = string.clone();
            fields["targetUnitId"] = string.clone();
            fields["targetUnitName"] = string.clone();
            fields["externalUrl"] = string.clone();
            fields["status"] = json!({"type":"string","enum":["draft","approved","synced"]});
            fields["specId"] = string.clone();
            fields["description"] = string.clone();
            required.push("designId");
        }
        "layer_status" | "sync_state" => {
            fields["projectId"] = string.clone();
        }
        "method_context" | "unresolved_calls" => {
            fields = json!({
                "offset":{"type":"integer","minimum":0},
                "limit":{"type":"integer","minimum":1,"maximum":50},
                "snapshot":{"type":"string","description":"可选，翻页时传入首页返回的 snapshot 以校验快照未变化"}
            });
            if name == "method_context" {
                fields["unitId"] = string.clone();
                fields["method"] = string.clone();
                fields["direction"] = json!({"enum":["incoming","outgoing"]});
                required.extend(["unitId", "method"]);
            } else {
                fields["projectId"] = string.clone();
                required.push("projectId");
            }
        }
        "unit_digest" => {
            required.push("unitId");
            fields["method"] = string.clone();
            for field in ["methodOffset", "callOffset"] {
                fields[field] = json!({"type":"integer","minimum":0});
            }
            for field in ["methodLimit", "callLimit"] {
                fields[field] = json!({"type":"integer","minimum":1,"maximum":50});
            }
        }
        "source_excerpt" => {
            required.extend(["unitId", "reason"]);
            fields["method"] = string.clone();
            fields["reason"] = json!({"type":"string","description":"说明缺少哪项结构化依据，为何需要查看该方法源码切片"});
        }
        "layer_feedback" => {
            fields["resolveId"] = string.clone();
            fields["resolution"] = string.clone();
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
                                "required":["projectId","moduleId","coverage"],
                                "properties":{
                                    "projectId":string,
                                    "moduleId":string,
                                    "coverage":{"enum":["all","selected"]},
                                    "role":{"enum":["core","support"]},
                                    "chainIds":{"type":"array","items":string}
                                }
                            }
                        }
                    }
                }
            });
        }
        "business_domain_plan_patch" => {
            required.push("revision");
            fields["addMembers"] = json!({
                "type":"array",
                "items":{
                    "type":"object","additionalProperties":false,
                    "required":["domainId","member"],
                    "properties":{
                        "domainId":string,
                        "member":{
                            "type":"object","additionalProperties":false,
                            "required":["projectId","moduleId","coverage"],
                            "properties":{
                                "projectId":string,
                                "moduleId":string,
                                "coverage":{"enum":["all","selected"]},
                                "role":{"enum":["core","support"]},
                                "chainIds":{"type":"array","items":string}
                            }
                        }
                    }
                }
            });
            fields["removeMembers"] = json!({
                "type":"array",
                "items":{
                    "type":"object","additionalProperties":false,
                    "required":["domainId","projectId","moduleId"],
                    "properties":{"domainId":string,"projectId":string,"moduleId":string}
                }
            });
            fields["removeDomainIds"] = json!({"type":"array","items":string});
            fields["upsertDomains"] = json!({"type":"array","items":{"type":"object"}});
        }
        "business_domain_plan_context" => {
            fields["offset"] = json!({"type":"integer","minimum":0});
            fields["limit"] = json!({"type":"integer","minimum":1,"maximum":50});
            fields["filter"] = json!({"enum":["all","unassigned","dirty"],"description":"增量规划优先传 unassigned 或 dirty，避免全量拉取已确认模块"});
        }
        "module_plan_context" => {
            required.push("projectId");
            fields["offset"] = json!({"type":"integer","minimum":0});
            fields["limit"] = json!({"type":"integer","minimum":1,"maximum":60});
            fields["filter"] = json!({"enum":["all","unassigned","auto","changed","pending"],"description":"pending 包含新链路及业务边界已变化且未人工锁定的链路。"});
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
        "module_plan_cleanup" => {
            required.extend(["projectId","revision","links"]);
            fields["links"] = json!({"type":"array","minItems":1,"items":{"type":"object","required":["moduleId","chainId"],"properties":{"moduleId":string,"chainId":string}}});
        }
        "module_plan_apply" => required.extend(["projectId", "proposalId"]),
        "skill_get" => {
            fields["name"] = string.clone();
            required.push("name");
        }
        "skill_list" => {}
        "project_profile" => required.push("projectId"),
        "exit_points" | "contract_matches" => {
            for &k in codial_classifier::query::BOUNDARY_FILTERS {
                fields[k] = if matches!(k, "offset" | "limit") {
                    json!({"type":"integer","minimum":0})
                } else {
                    string.clone()
                };
            }
        }
        "review_responsibility" => {
            fields = json!({"chainId":string,"methodId":string,"fingerprint":string,"reason":string,"role":{"enum":["core","helper"]},"validateOnly":{"type":"boolean"}});
            required.extend(["chainId", "methodId", "fingerprint", "reason", "role"]);
        }
        "classify_units" => {
            fields["validateOnly"] =
                json!({"type":"boolean","description":"仅校验整批，不写入。正式提交会重新校验。"});
            let mut evidence_arr = evidence_arr;
            evidence_arr["description"]=json!("每项裁决独立提供非空数组。可将队列或摘要的 evidenceRef 放入数组，reason 说明该证据如何支持判断。");
            evidence_arr["items"]["properties"]["kind"] =
                json!({"type":"string","enum":codial_classifier::CLASSIFY_EVIDENCE_KINDS});
            evidence_arr["items"]["properties"]["id"] = json!({"type":"string","minLength":1,"description":"unit 用目标自身或直接相邻的同工程 unitId，method 用 unitId#完整方法键（methods[].key），table 用目标单元的表键。"});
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
                "mode": {"enum": ["review", "human", "all"], "description":"review 仅含 Agent 可处理任务。human 只读查看需要人工复核的单元。all 包括已确认和排除项。"},
                "cursor":{"type":"string","description":"边读边写时首传空串，按 unitId 顺序续传 nextCursor，至 null 停止。与 offset 互斥，重扫后重新开始。"},
                "reasonTag": {"enum": codial_classifier::incremental::REVIEW_REASONS},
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
    let read =
        Profile::All.read_tools().contains(&name) || Profile::Spec.read_tools().contains(&name);
    let description = match name {
        "layer_status" => "读取各层健康度概要（<2KB）：解析问题、L1 待复核数、L3 自动模块数、L5 草案与待处理反馈。规划前第一步先调用。",
        "sync_state" => "读取分层同步状态。pending 和 needsAgent 只统计 Agent 任务，humanPending 单列人工复核。复用、继承和内部漂移仅供统计。分层写入后重新读取再决定下一层。",
        "method_context"=>"按 unitId 和完整方法键读取声明、签名及调用点。direction 选择 incoming 或 outgoing，按 calls.nextOffset 翻页。",
        "unresolved_calls"=>"按工程分页查看未确定唯一目标的调用点。可能包含外部依赖，不能直接认定为解析错误。",
        "unit_digest" => "按 unitId 读取单个类的完整结构摘要（类/方法注释首句、签名、注解、调用解析状态、读写表、规模、带层级的上下游邻居及判定依据），替代读源码。",
        "source_excerpt" => "受控按需源码摘录：仅在结构化摘要不足以判断时调用。按 unitId + method 返回最多 80 行精确方法切片，必填 reason，禁止用于批量扫描源码。",
        "layer_feedback" => "上行反馈：上层分析发现下层分类/链路/模块错误时提交结构化反馈，提供 fromLayer、toLayer、targets、issue。L1 复核后自动关闭，其他层处理完成后用 resolveId、resolution 关闭。",
        "change_summary" => "读取最近一次代码扫描的单元、链路、模块、契约变化及受影响的业务域，按需复核新增功能归属。",
        "spec_targets" => "查询当前工作区的 workspaceId 和可绑定的真实节点列表（每项含 kind 及对应 projectId/domainId/moduleId，空工作区也始终返回工作区自身 kind=workspace 节点），可用 query 按节点标签筛选。",
        "spec_create" => "仅新建独立草稿，严禁执行。用 spec_targets 返回的 workspaceId 与节点字段（associations 每项传 role、kind 及对应 projectId/domainId/moduleId），至少一个 core（全新空工作区可直接传 {\"role\":\"core\",\"kind\":\"workspace\"}）。需求文档 spec 包含标准 5 节（## 背景、## 目标、## 功能需求、## 验收标准、## 非目标），开发文档 execution 包含标准 5 节（## 设计、## 改造方案、## 任务清单、## 测试、## 风险与回滚）。二级条目可使用「### 主题：一句话摘要」或「### 主题」紧跟「> 概括：一句话摘要」。保留追踪行：- FR1 内容、- AC1 [FR1] 内容、- [ ] T1 [AC1] [N1] 内容、- [ ] V1 [AC1] `测试文件路径` — 说明。相同草稿重试返回原 ID。",
        "spec_update" => "更新已有 Spec 的需求文档、开发文档、补充文档或执行进度（勾选 T* 任务、在 ## 测试 回写 V* 的 PASS/FAIL 结果，并在需要时通过 markRunning: true 推进为 running）。不可将 Spec 设为 done 或 archived，由人工收尾。",
        "spec_get" => "读取 Spec 当前版本、状态、需求、开发与选配文档及 FR、AC、任务、测试、节点之间的引用。",
        "spec_context" => "按独立 specId 读取关联工程知识与功能摘要，仅供设计讨论。",
        "note_sync_state" => "读取项目整体(workspace)、各工程(project)、跨工程业务域(domain)三层节点状态文档的按需增量同步队列（区分 missing / stale / clean），或读取单个节点的状态文档与最新事实摘要。",
        "note_save" => "直接保存或批量同步一个或多个三层节点（workspace / project / domain）的结构化状态文档，落盘后自动更新事实指纹为最新状态。",
        "business_domains" => "列出跨工程业务域、各工程 L3 完成度及待审核草案。人工业务域不可覆盖。",
        "business_domain_context" => "按业务域 id 查看工程、成员、域内功能关系及失效引用。",
        "business_domain_plan_context" => "分别用 unassigned 和 dirty 按模块分页读取跨工程业务域规划证据、变更原因与出边，保持 revision 一致，按 nextOffset 翻页至 null。不读取类、方法与源码。",
        "business_domain_plan_propose" => "提交增量业务域提案，替换上一份草案。仅引用已确认模块（禁用 auto:*），核心成员用 role: core（单功能全局唯一主域），共享能力用 role: support。evidence 用 module（完整模块 ID）、feature、chain、edge 或 contract。",
        "business_domain_plan_patch" => "对跨工程业务域执行局部增量补丁（addMembers / removeMembers / upsertDomains / removeDomainIds），无需重传未受影响的业务域，自动清除 dirty 标记并校验 core 唯一性。",
        "business_domain_plan_apply" => "仅在用户明确要求应用时，按 proposalId 应用指定业务域草案，保留未提及项与人工项。",
        "module_plan_context" => "分页读取工程功能、锚点方法摘要、链路质量、L1 健康度、人工锁和待应用提案。按 nextOffset 翻页至 null，用 pending 读取未归属及边界变化的可处理链路，跳过人工锁及纯内部漂移。",
        "module_plan_propose" => "用最新 revision 提交工程级业务模块增量提案。按业务职责归纳核心实现方法。evidence 仅接受 chain 或 feature（chainId）、unit（anchorUnitId）、table 的真实 ID。每条链路仅一个主归属，跳过 locked。apply:true 直接应用，否则返回待应用 proposalId。",
        "module_plan_cleanup" => "按上下文 revision 归档 staleLinks 中已消失且未锁定的模块引用。",
        "module_plan_apply" => "按 projectId 和 proposalId 应用指定业务模块提案（支持对象级冲突校验）。保留未涉及的链路和人工确认项。",
        "skill_list" => "List enabled Codial skills for this agent",
        "skill_get" => "Read instructions for a selected Codial skill by name",
        "project_profile" => "查询工程入口、核心、出口、资源与已匹配的上下游工程",
        "exit_points" => "从工程、单元、方法或链路查询出口位置和上游方法",
        "contract_matches" => "查询 HTTP 出口对应的服务入口、匹配依据与候选，支持反查",
        "classify_queue" => "按单元分页读取复核任务。默认 total 对应 L1 pending。humanLocked 保护类裁决，lockedMethods 保护对应方法。边读边写从空串 cursor 开始，续传 nextCursor 直到 null。",
        "classify_explain" => "查询静态判定、单元与方法裁决及是否过期",
        "review_responsibility"=>"按 method_context 返回的 featureRoles.chainId、declaration.evidenceRef.id 和 fingerprint 复核功能内部方法职责。先 validateOnly 预检。不能改变功能锚点或其他功能。",
        "classify_units" => "批量提交 Agent 分类裁决。可用 validateOnly=true 预检。每条 decisions[i] 必须携带当前 fingerprint、reason 与 evidence 数组（可引用 [evidenceRef]）。不能覆盖人工确认。",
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
