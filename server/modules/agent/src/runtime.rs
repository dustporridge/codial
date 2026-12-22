use crate::domain::{AuthMethodInfo, PromptRequest, RuntimeEvent, ToolApprovalDecision};
use codial_shared::Result;
use std::{future::Future, pin::Pin};
use tokio::sync::mpsc;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct RuntimeSessionHandle {
    pub runtime_session_id: String,
}

/// Narrow runtime interface implemented by `codial-agent::acp` (or mock runtimes in tests).
/// `codial-agent` never imports any ACP SDK types.
pub trait AgentRuntime: Send + Sync {
    fn list_auth_methods(&self, agent_id: &str) -> BoxFuture<'_, Result<Vec<AuthMethodInfo>>>;

    fn authenticate(
        &self,
        agent_id: &str,
        method_id: &str,
        target_version: Option<&str>,
    ) -> BoxFuture<'_, Result<()>>;

    fn open_session(
        &self,
        agent_id: &str,
        workspace_root: &str,
    ) -> BoxFuture<'_, Result<RuntimeSessionHandle>>;

    fn send_prompt(
        &self,
        session: &RuntimeSessionHandle,
        request: PromptRequest,
        events: mpsc::UnboundedSender<RuntimeEvent>,
    ) -> BoxFuture<'_, Result<()>>;

    fn approve_tool(
        &self,
        session: &RuntimeSessionHandle,
        tool_call_id: &str,
        decision: ToolApprovalDecision,
    ) -> BoxFuture<'_, Result<()>>;

    fn cancel(&self, session: &RuntimeSessionHandle) -> BoxFuture<'_, Result<()>>;

    fn close_session(&self, session: &RuntimeSessionHandle) -> BoxFuture<'_, Result<()>>;
}
