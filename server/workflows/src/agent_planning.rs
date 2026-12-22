use crate::{analysis_sync, WorkspaceServices};
use codial_agent::{build_history_summary, ChatRecord};
use codial_foundation::{ProjectId, Result};

/// Builds a concise, incremental planning prompt using the latest cross-module sync summary.
pub fn build_incremental_plan_prompt(
    svcs: &WorkspaceServices,
    target_project: Option<&ProjectId>,
    prior_chat: Option<&ChatRecord>,
) -> Result<String> {
    let snap = analysis_sync::read_snapshot(svcs)?;
    let scope = match target_project {
        Some(pid) => format!("工程「{pid}」"),
        None => "当前项目工作台".to_owned(),
    };
    let history = prior_chat
        .and_then(build_history_summary)
        .map(|h| format!("\n\n{h}"))
        .unwrap_or_default();
    Ok(format!(
        "请对{scope}执行按需增量规划（跳过人工锁定项与已同步项）：\n\
         - 当前待复核 L1 单元：{}\n\
         - 当前自动推断 L3 模块：{}\n\
         - 当前待更新 L5 业务域：{}\n\
         请先调用 codial_sync_state 核对最新状态，仅处理待处理项。{history}",
        snap.sync_summary.l1_pending,
        snap.sync_summary.l3_auto_modules,
        snap.sync_summary.l5_dirty_domains
    ))
}
