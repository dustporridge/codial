//! Server-side semantic action prompt templates for Codial platform slash commands
//! (`sync_workspace`, `sync_project`, `spec_create` / `spec_plan`, `spec_update`, `spec_run`).

use codial_found::config::WorkspaceConfig;
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformAction {
    Workspace,
    Project,
    SyncModuleNote,
    Create,
    Update,
    Run,
}
impl PlatformAction {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "sync_workspace" => Self::Workspace,
            "sync_project" => Self::Project,
            "sync_module_note" => Self::SyncModuleNote,
            "spec_plan" | "spec_create" => Self::Create,
            "spec_update" => Self::Update,
            "spec_run" => Self::Run,
            _ => return None,
        })
    }
}

const NOTE_DOC_FORMAT: &str = "\
   - `## 定位与边界`：节点是什么、管什么、不管什么（workspace=项目定位与系统边界；project=工程职责与技术边界；module=模块业务职责与边界）；\n\
   - `## 当前结构`：内部组织现状（workspace=工程列表、模块拓扑与跨工程协作；project=技术栈/核心模块分工/构建启动测试命令；module=核心功能链路与内部层次分工）；\n\
   - `## 契约与依赖`：对外协作与依赖（workspace=跨工程接口契约与共享存储；project=暴露接口/端口/上下游依赖；module=暴露入口、依赖的外部服务/表/其他模块）；\n\
   - `## 约束与决策`：关键设计取舍、业务不变量、已知陷阱与待演进项；\n\
   - `## 变更记录`：按时间倒序增量追加里程碑演进（只记影响定位/结构/契约/约束的变更，保留最近 10~15 条防膨胀），格式为 `- CH<n> [spec:<specId>] YYYY-MM-DD 一句话摘要`（无关联 Spec 时用 `[sync]`），2 空格缩进子行写 2~3 条要点；\n\
   - 前 4 节每次同步**原地刷新为最新现状**，每个一级节下的要点统一使用 `### 简短标题` + 下方简洁正文，方便桌面端折叠浏览；";

/// Expands a semantic platform action into the full structured Agent prompt while
/// keeping user-facing chat history clean via `displayContent`.
pub fn expand_action_prompt(
    action: &str,
    config: &WorkspaceConfig,
    project_id: Option<&str>,
    module_id: Option<&str>,
    spec_id: Option<&str>,
    user_content: &str,
) -> String {
    let ids: Vec<&str> = config.projects.iter().map(|p| p.id.0.as_str()).collect();
    let extra = user_content.trim();
    let extra_note = if extra.is_empty() || extra.starts_with('✦') {
        String::new()
    } else {
        format!("\n\n补充说明：\n{extra}")
    };
    let Some(kind) = PlatformAction::parse(action) else {
        return user_content.to_owned();
    };
    match kind {
        PlatformAction::Workspace => format!(
            "请对当前项目工作台执行【按需增量】分层同步与节点状态文档同步，并直接应用生效（跳过人工锁定项与已同步项，禁止用本地文件/搜索工具扫描源码，仅在摘要不足时按需调用 codial_source_excerpt）：\n\
1. 先调用 `codial_sync_state` 查看 L1/L3 增量状态。若 needsScan 为真，先调用 codial_scan，projects 取 scanProjects，再重新读取同步状态。仍待扫描时停止使用旧快照并汇报。若 `needsAgent` 为 false，跳过第 2~3 步直接进入第 4 步；\n\
2. 仅处理 `l1.pending > 0` 的工程，按工程从空串 cursor 开始读取 `codial_classify_queue`，按 nextCursor 分页并批量提交 `codial_classify_units`，保留类和方法的人工锁。写入后重新调用 `codial_sync_state`，按最新状态决定下一层；\n\
3. 按顺序处理独立待办，每次写入后重读同步状态。对 responsibilityReviews 中未锁定的方法读取 codial_method_context 并用 codial_review_responsibility 复核。对 l3.cleanupPending 大于零的工程读取 codial_module_plan_context 首页，核实后以 revision 和未锁定的 staleLinks 中的 moduleId、chainId 作为 links 调用 codial_module_plan_cleanup 归档。不要把已删除的链路提交归属。仅处理 `l3.pending > 0` 的工程，调用 `codial_module_plan_context(projectId, filter: \"pending\")`，在同一 revision 下按 nextOffset 翻页。只复核未归属和业务边界变化的链路，核实后用 `codial_module_plan_propose`（apply: true，附可校验 evidence ID）提交归属，即使仍属原模块也需确认变化。保留其余归属。写入后重新调用 `codial_sync_state`，若相同任务无进展则单列原因并停止重试；\n\
4. 调用 `codial_note_sync_state` 获取当前已开启自动更新的节点（工作台 `workspace` / 工程 `project` / 模块 `module`，按工作区自动更新开关过滤）状态文档同步队列（区分 `missing` / `stale` / `clean`）：\n\
   - 若 `needsHuman` 为 true，单独汇报 `summary.humanPending`，保留人工裁决。仅在没有人工待办、`needsAgent` 和文档 `needsSync` 均为 false 时汇报全部已同步。\n\
   - **仅处理 `missing` 与 `stale` 节点，直接跳过 `clean` 节点**；结合每个节点返回的最新 `facts`、关联已完成 Spec（`completedSpecs`）与已有旧文档（保留准确的人工沉淀结论，不编造、不抄录冗长类/文件清单），统一采用固定 5 节结构化 Markdown 规范编写或增量修订：\n\
{NOTE_DOC_FORMAT}\n\
   - 调用 `codial_note_save`（支持 `items` 批量提交）将更新后的状态文档直接落盘生效。\n\
全程一步到位无需中途停下等待确认；完成后简洁汇报本次增量变更涉及的分类、模块与状态文档。\n\
当前工作区为 {}，项目工作台涵盖全部工程 {}。{}",
            config.name,
            json!(ids),
            extra_note
        ),
        PlatformAction::Project => {
            let pid = project_id.unwrap_or_default();
            let pname = config
                .projects
                .iter()
                .find(|p| p.id.0 == pid)
                .and_then(|p| p.name.as_deref())
                .unwrap_or(pid);
            format!(
                "请对工程「{pname}」（projectId: `{pid}`）执行【按需增量】基础分类优化、业务模块规划与工程状态文档同步，并直接应用生效（跳过人工锁定项与已同步项，禁止用本地文件/搜索工具扫描源码，仅在摘要不足时按需调用 codial_source_excerpt）：\n\
1. 先调用 `codial_sync_state(projectId: \"{pid}\")` 查看该工程 L1/L3 增量状态。若 needsScan 为真，先调用 codial_scan，projects 取 scanProjects，再重新读取同步状态。仍待扫描时停止使用旧快照并汇报。若 `needsAgent` 为 false，跳过第 2~3 步直接进入第 4 步；\n\
2. 仅处理 `l1.pending > 0` 的工程，按工程从空串 cursor 开始读取 `codial_classify_queue`，按 nextCursor 分页并批量提交 `codial_classify_units`，保留类和方法的人工锁。写入后重新调用 `codial_sync_state(projectId: \"{pid}\")`，按最新状态决定下一层；\n\
3. 按顺序处理独立待办，每次写入后重读同步状态。对 responsibilityReviews 中未锁定的方法读取 codial_method_context 并用 codial_review_responsibility 复核。对 l3.cleanupPending 大于零的工程读取 codial_module_plan_context 首页，核实后以 revision 和未锁定的 staleLinks 中的 moduleId、chainId 作为 links 调用 codial_module_plan_cleanup 归档。不要把已删除的链路提交归属。仅处理 `l3.pending > 0` 的工程，调用 `codial_module_plan_context(projectId: \"{pid}\", filter: \"pending\")`，在同一 revision 下按 nextOffset 翻页。只复核未归属和业务边界变化的链路，核实后用 `codial_module_plan_propose`（apply: true，附可校验 evidence ID）提交归属，即使仍属原模块也需确认变化。保留其余归属。写入后重新调用 `codial_sync_state(projectId: \"{pid}\")`，若相同任务无进展则单列原因并停止重试；\n\
4. 调用 `codial_note_sync_state(projectId: \"{pid}\")` 检查该工程已开启自动更新的状态文档（按工作区开关包含工程与/或模块文档）：\n\
   - 单列工程 L1 和 L3 的 `humanPending`，保留人工裁决。仅在工程没有待办且返回的文档队列 `needsSync` 为 false 时汇报全部已同步。\n\
   - 对队列中 `missing` 或 `stale` 的节点，结合最新 `facts`、`completedSpecs` 与已有旧文档，按固定 5 节结构化 Markdown 规范编写或增量修订：\n\
{NOTE_DOC_FORMAT}\n\
   - 调用 `codial_note_save` 将更新后的状态文档落盘生效。\n\
完成后简洁汇报本次增量修正的分类、新增归属的业务模块与状态文档更新情况。{extra_note}"
            )
        }
        PlatformAction::SyncModuleNote => {
            let pid = project_id.unwrap_or_default();
            let mid = module_id.unwrap_or_default();
            format!(
                "请为工程 `{pid}` 下的模块 `{mid}` 生成或增量更新模块状态文档，并直接落盘生效（禁止用本地文件/搜索工具扫描源码，仅在摘要不足时按需调用 codial_source_excerpt）：\n\
1. 调用 `codial_note_sync_state(kind: \"module\", projectId: \"{pid}\", moduleId: \"{mid}\", includeClean: true)` 读取该模块的最新事实摘要（`facts`）、已完成关联 Spec（`completedSpecs`）与现有状态文档；\n\
2. 结合最新事实与已有文档（保留准确的人工沉淀结论，不编造、不抄录冗长类/文件清单），按固定 5 节结构化 Markdown 规范编写或更新：\n\
{NOTE_DOC_FORMAT}\n\
3. 调用 `codial_note_save(kind: \"module\", projectId: \"{pid}\", moduleId: \"{mid}\", content: \"...\", revision: \"...\")` 保存落盘。\n\
完成后简洁汇报本次模块状态文档的更新摘要。{extra_note}"
            )
        }
        PlatformAction::Create => format!(
            "请根据以下需求和工程事实规划一份独立 Spec 草稿，等待人工审核，不要直接执行开发或修改业务代码：\n\
1. 仅当需求存在影响架构或边界的关键歧义时先向我确认（最多 3~4 题，次要细节直接按合理默认处理并在 Spec 中注明假设）。提问时请直接输出一个 ```codial-questions JSON 代码块供界面渲染为交互选择卡片（不要再重复输出纯文本选项列表），格式示例：\n\
```codial-questions\n\
{{\"questions\":[{{\"question\":\"问题标题\",\"multiSelect\":false,\"options\":[{{\"label\":\"精炼选项名\",\"description\":\"一句话说明\",\"recommended\":true}},{{\"label\":\"备选方案\"}}]}}]}}\n\
```\n\
2. 明确后调用 codial_spec_targets 获取真实的 workspaceId 与关联节点（每项含 kind 及对应 ID，至少包含一个 core 节点；若工作区尚无工程，可直接传 `{{\"role\":\"core\",\"kind\":\"workspace\"}}`），再调用 codial_spec_create 提交一份独立草稿；\n\
3. 文档需遵循标准 5 节 Markdown 规范（桌面端会固定展示 5 个二级目录，并将子项默认折叠为单行标题、点击展开详情）：\n\
   - 需求文档（spec）包含 5 个二级标题：`## 背景`、`## 目标`、`## 功能需求`（`- FR1 一句话标题` + 2 空格缩进子行写细节）、`## 验收标准`（`- AC1 [FR1] 一句话标题` + 缩进子行写边界条件）、`## 非目标`；\n\
   - 开发文档（execution）包含 5 个二级标题：`## 设计`、`## 改造方案`、`## 任务清单`（`- [ ] T1 [AC1] [N1] 一句话标题` + 2 空格缩进子行写涉及文件与具体改动）、`## 测试`（`- [ ] V1 [AC1] [projectId] \\`path/to/test\\` — 一句话说明` 及缩进子行 `- cmd:` / `- result: PENDING`）、`## 风险与回滚`；\n\
   - **严格保持主行精炼（≤25 字）**：`FR* / AC* / T* / V*` 主行只写一句话标题，禁止把大段实现细节、多个文件路径堆在主行，细节统一写在 2 空格缩进子行；\n\
   - 概述类章节（背景/目标/设计/改造方案/风险与回滚/非目标）按要点使用 `### 简短标题` + 下方正文详情，便于折叠浏览；\n\
4. 提交后汇报返回的 Spec ID 并停下等待人工审核。\n\n需求描述：\n{}",
            extra
        ),
        PlatformAction::Update => {
            let sid = spec_id.unwrap_or_default();
            format!(
                "请先调用 codial_spec_get(specId: \"{sid}\") 读取该 Spec 的最新需求文档、开发文档与选配文档，根据以下修改意见修订 Spec（不要修改业务源码）：\n\
1. 若修改意见存在关键歧义，先通过 ```codial-questions JSON 代码块向我确认；\n\
2. 明确后保持标准 5 节 Markdown 结构、`FR*` / `AC*` / `T*` / `V*` 追踪编号完整，并保持「主行一句话标题 + 缩进子行写详情 / 概述章节用 ### 标题」的可折叠格式，调用 codial_spec_update(specId: \"{sid}\", ...) 提交更新后的文档；\n\
3. 更新完成后简洁汇报本次修改要点。{extra_note}"
            )
        }
        PlatformAction::Run => {
            let sid = spec_id.unwrap_or_default();
            format!(
                "请先调用 codial_spec_get(specId: \"{sid}\") 读取该 Spec 的最新需求文档、开发文档与任务清单，直接按方案执行未完成的任务（即使当前状态为 draft 也直接开工，无需因未确认而暂停；仅当遇到无法自行决策的严重阻塞时再向我确认）：\n\
1. 开始执行时或每完成阶段性任务后，调用 codial_spec_update(specId: \"{sid}\", markRunning: true, execution: \"...\", done: [...]) 同步更新状态与进度；\n\
2. 按开发文档任务清单逐项落地代码修改，每完成一项运行相关测试，并在 `execution` 的 `## 任务清单` 勾选 `- [x] T*`（保留主行标题与缩进子行格式），在 `## 测试` 章节按 `- [x] V1 [AC1] [projectId] \\`测试文件路径\\` — 一句话说明` 与 `- result: PASS/FAIL (...) @ 日期` 格式登记关联测试文件及真实结果，并通过 codial_spec_update 写回（全部 `T*` 完成且全部 `V*` 通过时服务端将自动流转为 `done`）；\n\
3. 完成后调用 codial_change_summary 核对实际影响范围；若本次改动影响了关联的 `workspace` / `project` 节点的定位、结构、契约或约束，按需调用 `codial_note_sync_state` 与 `codial_note_save` 原地刷新对应节点现状并在 `## 变更记录` 顶部追加一条 `- CH<n> [spec:{sid}] YYYY-MM-DD 一句话摘要`，最后简洁汇报完成情况与测试结果。{extra_note}"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codial_found::config::{ProjectConfig, ProjectId, WorkspaceConfig};
    use std::path::PathBuf;

    fn sample_cfg() -> WorkspaceConfig {
        WorkspaceConfig {
            name: "demo".into(),
            projects: vec![ProjectConfig {
                id: ProjectId("backend".into()),
                name: Some("后端服务".into()),
                path: PathBuf::from("backend"),
                scan: None,
                extra: Default::default(),
            }],
            extra: Default::default(),
        }
    }

    #[test]
    fn expands_platform_actions_with_optional_notes() {
        let cfg = sample_cfg();
        let wb = expand_action_prompt("sync_workspace", &cfg, None, None, None, "✦ codial · 工作台");
        assert!(wb.contains("codial_sync_state"));
        assert!(wb.contains("codial_note_sync_state"));
        assert!(wb.contains("codial_note_save"));
        assert!(!wb.contains("补充说明"));

        let sync =
            expand_action_prompt("sync_project", &cfg, Some("backend"), None, None, "重点检查订单");
        assert!(sync.contains("codial_sync_state(projectId: \"backend\")"));
        assert!(sync.contains("codial_note_sync_state(projectId: \"backend\")"));
        let mod_note = expand_action_prompt(
            "sync_module_note",
            &cfg,
            Some("backend"),
            Some("mod-order"),
            None,
            "",
        );
        assert!(mod_note.contains("kind: \"module\""));
        assert!(mod_note.contains("moduleId: \"mod-order\""));
        for prompt in [&wb, &sync] {
            let (before, after) = prompt.split_once("codial_classify_units").unwrap();
            assert!(before.contains("codial_sync_state"));
            let (middle, last) = after.split_once("codial_module_plan_propose").unwrap();
            assert!(middle.contains("codial_sync_state"));
            assert!(middle.contains("filter: \"pending\""));
            assert!(last
                .split_once("codial_note_sync_state")
                .unwrap()
                .0
                .contains("codial_sync_state"));
        }
        assert!(!wb.contains("codial_business_domain_plan"));
        assert!(!sync.contains("codial_business_domain_plan"));
        assert!(sync.contains("后端服务"));
        assert!(sync.contains("重点检查订单"));

        let run = expand_action_prompt("spec_run", &cfg, None, None, Some("spec-1"), "先做 T1");
        assert!(run.contains("codial_spec_get(specId: \"spec-1\")"));
        assert!(run.contains("先做 T1"));
    }
}
