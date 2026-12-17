mod auth;
pub mod client;
pub mod context;
pub mod discover;
pub mod http;
mod mcp_probe;
mod tasks;

use anyhow::{Context, Result};
use client::{AcpSession, HandshakeInfo};
use codial_infra::acp_config::{self, AcpAgentConfig, AcpRegistry};
use context::{build_context_prefix, resolve_cwd, ScopeTarget};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use tokio::sync::RwLock;

use crate::Workspace;

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub scope: context::AcpScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    pub cwd: String,
    pub busy: bool,
    pub capabilities: Value,
}

impl From<&AcpSession> for SessionInfo {
    fn from(s: &AcpSession) -> Self {
        Self {
            session_id: s.session_id.clone(),
            agent_id: s.agent_id.clone(),
            agent_name: s.agent_name.clone(),
            scope: s.scope,
            project_id: s.project_id.clone(),
            module_id: s.module_id.clone(),
            cwd: s.cwd.display().to_string(),
            busy: s.is_busy(),
            capabilities: s.capabilities.clone(),
        }
    }
}

#[derive(Default)]
pub struct AcpManager {
    pub tasks: tasks::Tasks,
    pub setup: tokio::sync::Mutex<()>,
    sessions: RwLock<HashMap<String, Arc<AcpSession>>>,
}

impl AcpManager {
    pub fn list_agents(&self) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((acp_config::load()?, acp_config::presets()))
    }

    pub fn discover_agents(&self) -> Result<Vec<discover::DiscoveredAgent>> {
        let reg = acp_config::load()?;
        Ok(discover::discover_local_agents(&reg))
    }

    pub fn upsert_agent(
        &self,
        agent: AcpAgentConfig,
    ) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((acp_config::upsert(agent)?, acp_config::presets()))
    }

    pub fn remove_agent(&self, id: &str) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((acp_config::remove(id)?, acp_config::presets()))
    }

    pub fn set_default_agent(&self, id: &str) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((acp_config::set_default(id)?, acp_config::presets()))
    }

    pub async fn test_agent(&self, id: &str) -> Result<HandshakeInfo> {
        let reg = acp_config::load()?;
        let cfg = reg
            .agents
            .into_iter()
            .find(|a| a.id == id)
            .context("未找到指定 ACP Agent")?;
        Ok(client::probe(&cfg, None).await)
    }

    pub async fn create_session(
        &self,
        agent_id: Option<&str>,
        target: ScopeTarget,
        ws: &Workspace,
        snapshot: &Value,
        read_only: bool,
    ) -> Result<SessionInfo> {
        let reg = acp_config::load()?;
        let wanted = agent_id
            .map(str::to_owned)
            .or_else(|| reg.default_agent_id.clone())
            .or_else(|| reg.agents.first().map(|a| a.id.clone()))
            .context("尚未配置任何 ACP Agent，请先在顶栏「✦ ACP」中添加")?;
        let cfg = reg
            .agents
            .into_iter()
            .find(|a| a.id == wanted)
            .context("未找到指定 ACP Agent")?;

        let session_id = format!("acp-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
        let cwd = resolve_cwd(ws, &target);
        let prefix = build_context_prefix(ws, snapshot, &target);

        let session = client::spawn_session(
            session_id.clone(),
            cfg,
            ws.root.clone(),
            read_only,
            target,
            cwd,
            prefix,
        )
        .await?;
        let info = SessionInfo::from(session.as_ref());
        tracing::info!(
            session_id = %info.session_id,
            agent_id = %info.agent_id,
            cwd = %info.cwd,
            "ACP session created"
        );
        self.sessions.write().await.insert(session_id, session);
        Ok(info)
    }

    pub async fn list_sessions(&self) -> Vec<SessionInfo> {
        self.sessions
            .read()
            .await
            .values()
            .map(|s| SessionInfo::from(s.as_ref()))
            .collect()
    }

    pub async fn get_session(&self, id: &str) -> Result<Arc<AcpSession>> {
        self.sessions
            .read()
            .await
            .get(id)
            .cloned()
            .context("ACP 会话不存在或已关闭")
    }

    pub async fn close_session(&self, id: &str) -> bool {
        if let Some(session) = self.sessions.write().await.remove(id) {
            tracing::info!(session_id = %id, "ACP session closed");
            session.close();
            true
        } else {
            false
        }
    }

    /// 进程退出时清理全部活跃 ACP 会话，避免孤儿 Agent 子进程残留。
    pub async fn shutdown_all(&self) {
        self.tasks.shutdown();
        let sessions: Vec<Arc<AcpSession>> = {
            let mut guard = self.sessions.write().await;
            guard.drain().map(|(_, s)| s).collect()
        };
        if !sessions.is_empty() {
            tracing::info!(count = sessions.len(), "shutting down active ACP sessions");
            for session in sessions {
                session.close();
            }
        }
    }
}
