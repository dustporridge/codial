//! Server-side semantic action prompt templates for Codial platform slash commands
//! (`sync_workspace`, `sync_project`, `spec_create` / `spec_plan`, `spec_run`, `spec_check`).

use codial_found::config::WorkspaceConfig;
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformAction {
    Workspace,
    Project,
    Create,
    Run,
    Check,
}
impl PlatformAction {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "sync_workspace" => Self::Workspace,
            "sync_project" => Self::Project,
            "spec_plan" | "spec_create" => Self::Create,
            "spec_run" => Self::Run,
            "spec_check" => Self::Check,
            _ => return None,
        })
    }
}

/// Expands a semantic platform action into the full structured Agent prompt while
/// keeping user-facing chat history clean via `displayContent`.
pub fn expand_action_prompt(
    action: &str,
    config: &WorkspaceConfig,
    project_id: Option<&str>,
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
            "请对当前项目工作台执行【按需增量】分层同步并直接应用生效（跳过人工锁定项与已同步项，禁止用本地文件/搜索工具扫描源码，仅在摘要不足时按需调用 codial_source_excerpt）：\n\
1. 先调用 codial_sync_state 查看当前工作台的增量状态；若 `needsAgent` 为 false（L1/L3/L5 均无待处理项），直接汇报已同步完成，无需重复规划；\n\
2. 仅对 `l1.pending > 0` 的工程，分页读取 codial_classify_queue 并批量提交 codial_classify_units；\n\
3. 仅对 `l3.pending > 0` 的工程，调用 codial_module_plan_context(projectId, filter: \"auto\") 读取未归属/自动链路，调用 codial_module_plan_propose（带 `apply: true` 与可校验 evidence ID）增量归属，保留已确认模块不变；\n\
4. 若 `l5.unassignedConfirmedModules` 或 `l5.dirtyDomains` 非空，调用 codial_business_domain_plan_context(filter: \"unassigned\" 或 \"dirty\")，优先使用 codial_business_domain_plan_patch 做局部增量补丁（或 codial_business_domain_plan_propose 带 `apply: true` 新建域），不动未受影响的业务域。\n\
全程一步到位无需中途停下等待确认；完成后简洁汇报本次增量变更涉及的分类、模块与业务域。\n\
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
                "请对工程「{pname}」（projectId: `{pid}`）执行【按需增量】基础分类优化与业务模块规划并直接应用生效（跳过人工锁定项与已同步项，禁止用本地文件/搜索工具扫描源码，仅在摘要不足时按需调用 codial_source_excerpt）：\n\
1. 先调用 codial_sync_state(projectId: \"{pid}\")；若 `l1.pending == 0` 且 `l3.pending == 0`，直接汇报该工程已同步无需更新；\n\
2. 仅当 `l1.pending > 0` 时，分页读取 codial_classify_queue 并批量提交 codial_classify_units；\n\
3. 仅当 `l3.pending > 0` 时，调用 codial_module_plan_context(projectId: \"{pid}\", filter: \"auto\") 读取未归属/自动链路，调用 codial_module_plan_propose（带 `apply: true` 与可校验 evidence ID）增量归属并直接生效，保留已确认模块不变。\n\
完成后简洁汇报本次增量修正的分类与新增归属的业务模块。{extra_note}"
            )
        }
        PlatformAction::Create => format!(
            "请根据以下需求和工程事实规划一份独立 Spec 草稿，等待人工审核，不要直接执行开发或修改业务代码：\n\
1. 需求存在关键歧义时先向我确认；\n\
2. 明确后调用 codial_spec_targets 获取真实的 workspaceKey 与关联节点 scope（至少包含一个 core 节点），再调用 codial_spec_create 提交一份独立草稿；\n\
3. 文档需遵循标准 5 节 Markdown 结构：需求文档（spec）包含 5 个一级目录（背景与现状、目标、功能需求、验收标准、非目标），开发文档（execution）包含 5 个一级目录（总体设计、改造方案、风险与兼容、测试方案、任务清单）；二级条目使用「### 主题」紧跟「> 概括：一句话摘要」；保留追踪行（- FR1 ...、- AC1 [FR1] ...、- [ ] T1 [AC1] [N1] ...）；\n\
4. 提交后汇报返回的 Spec ID 并停下等待人工审核。\n\n需求描述：\n{}",
            extra
        ),
        PlatformAction::Run => {
            let sid = spec_id.unwrap_or_default();
            format!(
                "请先调用 codial_spec_get(specId: \"{sid}\") 读取该 Spec 的最新需求文档、开发文档与任务清单，然后按已确认的方案执行未完成的任务：\n\
1. 若 Spec 尚未确认或需求存在明显歧义，先停下与我确认；\n\
2. 按开发文档任务清单逐项落地代码修改，每完成一项运行相关测试并更新任务勾选状态；\n\
3. 完成后调用 codial_change_summary 核对实际影响范围，必要时更新对应节点的状态文档；不要代替人工验收或归档。{extra_note}"
            )
        }
        PlatformAction::Check => {
            let sid = spec_id.unwrap_or_default();
            format!(
                "请对 Spec（specId: \"{sid}\"）执行只读验收核对：\n\
1. 调用 codial_spec_get(specId: \"{sid}\") 读取全部 FR、AC 验收标准与任务清单；\n\
2. 结合 codial_spec_context、codial_change_summary 及必要源码核对每条需求、设计、测试证据与跨工程依赖；\n\
3. 清晰输出「已实现 / 缺失 / 待验证」清单与证据，禁止修改任何文件，不要代替人工验收或归档。{extra_note}"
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
        let sync =
            expand_action_prompt("sync_project", &cfg, Some("backend"), None, "重点检查订单");
        assert!(sync.contains("codial_sync_state(projectId: \"backend\")"));
        assert!(sync.contains("后端服务"));
        assert!(sync.contains("重点检查订单"));

        let run = expand_action_prompt("spec_run", &cfg, None, Some("spec-1"), "先做 T1");
        assert!(run.contains("codial_spec_get(specId: \"spec-1\")"));
        assert!(run.contains("先做 T1"));

        let check = expand_action_prompt("spec_check", &cfg, None, Some("spec-1"), "✦ spec-check");
        assert!(check.contains("只读验收核对"));
        assert!(!check.contains("补充说明"));
    }
}
