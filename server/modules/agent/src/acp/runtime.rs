use crate::acp::build_history_summary;
pub use crate::acp::context;
use crate::acp::{auth, client, discover, tasks};
use crate::managed::chat_sync;

use crate::acp::{
    acp_chats::{
        self, ChatDiffRecord, ChatMessageRecord, ChatRecord, ChatSummary, ChatToolCallRecord,
    },
    acp_config::{self, AcpAgentConfig, AcpRegistry, PermissionMode},
};
use anyhow::{Context, Result};
use client::{AcpSession, HandshakeInfo, NativeSessionList, ReplayedMessage, StreamEvent};
use context::{build_context_prefix, resolve_cwd, AcpScope, ScopeTarget};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::RwLock;

use crate::acp::context::WorkspaceTargetInfo;

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);
static CHAT_SEQ: AtomicU64 = AtomicU64::new(1);
const WARM_SESSION_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub session_id: String,
    pub native_session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    pub agent_id: String,
    pub agent_name: String,
    pub scope: AcpScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    pub cwd: String,
    pub busy: bool,
    pub permission_mode: PermissionMode,
    pub capabilities: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_commands: Vec<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub history_rebuilt: bool,
}

impl From<&AcpSession> for SessionInfo {
    fn from(s: &AcpSession) -> Self {
        let latest = s.latest.lock().unwrap_or_else(|e| e.into_inner());
        let mut capabilities = s.capabilities.clone();
        if let Some(opts) = latest
            .get("config_option_update")
            .and_then(|u| u["configOptions"].as_array())
        {
            capabilities["session"]["configOptions"] = opts.clone().into();
        }
        let available_commands = latest
            .get("available_commands_update")
            .and_then(|u| u["availableCommands"].as_array().cloned())
            .unwrap_or_default();
        Self {
            session_id: s.session_id.clone(),
            native_session_id: s.native_session_id.clone(),
            chat_id: s.chat_id(),
            agent_id: s.agent_id.clone(),
            agent_name: s.agent_name.clone(),
            scope: s.scope,
            project_id: s.project_id.clone(),
            module_id: s.module_id.clone(),
            cwd: s.cwd.display().to_string(),
            busy: s.is_busy(),
            permission_mode: s.permission_mode(),
            capabilities,
            available_commands,
            history_rebuilt: false,
        }
    }
}

struct WarmEntry {
    session: Arc<AcpSession>,
    created_at: Instant,
}

#[derive(Default)]
pub struct AcpManager {
    turn_lock: tokio::sync::Mutex<()>,
    pub tasks: tasks::Tasks,
    pub setup: tokio::sync::Mutex<()>,
    pub(super) sessions: RwLock<HashMap<String, Arc<AcpSession>>>,
    warm_sessions: RwLock<HashMap<(String, PathBuf), WarmEntry>>,
    warming: tokio::sync::Mutex<HashSet<(String, PathBuf)>>,
}

fn scope_label(scope: AcpScope) -> &'static str {
    match scope {
        AcpScope::Workspace => "workspace",
        AcpScope::Project => "project",
        AcpScope::Module => "module",
    }
}

fn resolve_agent_config(agent_id: Option<&str>) -> Result<AcpAgentConfig> {
    let reg = acp_config::load()?;
    let wanted = agent_id
        .map(str::to_owned)
        .or_else(|| {
            reg.default_agent_id
                .clone()
                .filter(|id| reg.agents.iter().any(|a| a.id == *id && a.enabled))
        })
        .or_else(|| reg.agents.iter().find(|a| a.enabled).map(|a| a.id.clone()))
        .or_else(|| reg.agents.first().map(|a| a.id.clone()))
        .context("尚未配置可用的 ACP Agent，请先在右侧「Agent 设置」中添加或启用")?;
    let cfg = reg
        .agents
        .into_iter()
        .find(|a| a.id == wanted)
        .context("未找到指定 ACP Agent")?;
    anyhow::ensure!(
        cfg.enabled,
        "该 ACP Agent 已停用，请先在「Agent 设置」中启用"
    );
    Ok(cfg)
}

fn new_chat_id() -> String {
    let seq = CHAT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("chat-{}-{seq}", acp_chats::now_millis())
}

mod execution;
mod registry;
mod relations;
use execution::spawn_turn_recorder;
pub use execution::TurnIntent;
impl AcpManager {
    /// Background pre-warm a single idle ACP session for `(agent_id, ws.root)` so the first user
    /// message starts with zero cold-start latency.
    pub async fn warm_session(
        self: &Arc<Self>,
        agent_id: Option<&str>,
        ws: Arc<WorkspaceTargetInfo>,
        snapshot: Arc<Value>,
        read_only: bool,
    ) -> &'static str {
        let Ok(cfg) = resolve_agent_config(agent_id) else {
            return "skipped";
        };
        let key = (cfg.id.clone(), ws.root.clone());
        {
            let mut guard = self.warm_sessions.write().await;
            guard.retain(|_, entry| {
                let alive =
                    entry.created_at.elapsed() < WARM_SESSION_TTL && !entry.session.is_closed();
                if !alive {
                    entry.session.close();
                }
                alive
            });
            if guard.contains_key(&key) {
                return "ready";
            }
        }
        {
            let mut warming = self.warming.lock().await;
            if !warming.insert(key.clone()) {
                return "warming";
            }
        }

        let manager = Arc::clone(self);
        let key_for_task = key.clone();
        tokio::spawn(async move {
            let target = ScopeTarget {
                scope: AcpScope::Workspace,
                project_id: None,
                module_id: None,
                profile: None,
            };
            let cwd = resolve_cwd(&ws, &target);
            let prefix = build_context_prefix(&ws, &snapshot, &target);
            let session_id = format!("acp-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
            let perm_mode = acp_config::load()
                .map(|r| r.permission_mode)
                .unwrap_or_default();
            match client::spawn_session(
                session_id,
                cfg,
                ws.root.clone(),
                read_only,
                perm_mode,
                target,
                cwd,
                prefix,
            )
            .await
            {
                Ok(session) => {
                    let mut guard = manager.warm_sessions.write().await;
                    if let Some(old) = guard.insert(
                        key_for_task.clone(),
                        WarmEntry {
                            session,
                            created_at: Instant::now(),
                        },
                    ) {
                        old.session.close();
                    }
                }
                Err(err) => {
                    tracing::debug!(error = %err, "background ACP warm_session skipped");
                }
            }
            manager.warming.lock().await.remove(&key_for_task);
        });
        "warming"
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_session(
        &self,
        agent_id: Option<&str>,
        target: ScopeTarget,
        ws: &WorkspaceTargetInfo,
        snapshot: &Value,
        read_only: bool,
        chat_id: Option<String>,
        permission_mode: Option<PermissionMode>,
    ) -> Result<SessionInfo> {
        let cfg = resolve_agent_config(agent_id)?;
        let effective_mode = permission_mode.unwrap_or_else(|| {
            acp_config::load()
                .map(|r| r.permission_mode)
                .unwrap_or_default()
        });

        let spec_mode = target.effective_profile() == "spec";
        let read_only = read_only || spec_mode;
        let effective_mode = if spec_mode {
            PermissionMode::Auto
        } else {
            effective_mode
        };
        let cwd = resolve_cwd(ws, &target);
        let saved_record = match &chat_id {
            Some(id) => acp_chats::get(&ws.root, id)?,
            None => None,
        };
        let binding = saved_record
            .as_ref()
            .map(|r| chat_sync::child(&ws.root, r, &cfg.id, target.effective_profile()))
            .transpose()?
            .flatten();
        let rev = match &saved_record {
            Some(r) => chat_sync::revision(&acp_chats::writer(&ws.root)?, &r.summary.id)?,
            None => 1,
        };
        // 1. Reuse existing live session bound to the same chat + agent.
        if let Some(cid) = chat_id.as_deref() {
            let existing = {
                let guard = self.sessions.read().await;
                guard
                    .values()
                    .find(|s| {
                        !s.is_closed()
                            && (s.cwd == cwd || s.cwd == ws.root)
                            && s.history_revision.load(Ordering::Acquire) == rev
                            && s.profile == target.effective_profile()
                            && s.read_only == read_only
                            && s.workspace_root == ws.root
                            && s.agent_id == cfg.id
                            && s.chat_id().as_deref() == Some(cid)
                    })
                    .cloned()
            };
            if let Some(session) = existing {
                if permission_mode.is_some() {
                    session.set_permission_mode(effective_mode);
                }
                return Ok(SessionInfo::from(session.as_ref()));
            }
        }

        let base_prefix = build_context_prefix(ws, snapshot, &target);
        let mut prefix = base_prefix.clone();

        let resolved_chat_id = chat_id.unwrap_or_else(new_chat_id);
        let mut resumed_session: Option<Arc<AcpSession>> = None;
        if let Some(binding) = binding {
            if !binding.native.is_empty() {
                if binding.cwd == cwd || binding.cwd == ws.root {
                    let native_id = binding.native.as_str();
                    let resume_cwd = binding.cwd;
                    let session_id = format!("acp-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
                    match client::load_session(
                        session_id,
                        cfg.clone(),
                        ws.root.clone(),
                        read_only,
                        effective_mode,
                        target.clone(),
                        resume_cwd,
                        base_prefix,
                        native_id.to_owned(),
                    )
                    .await
                    {
                        Ok((loaded, _replayed)) => {
                            tracing::info!(
                                session_id = %loaded.session_id,
                                native_session_id = %loaded.native_session_id,
                                chat_id = %resolved_chat_id,
                                agent_id = %loaded.agent_id,
                                "resumed native ACP session via session/load"
                            );
                            resumed_session = Some(loaded);
                        }
                        Err(err) => {
                            tracing::warn!(
                                chat_id = %resolved_chat_id,
                                native_session_id = %native_id,
                                agent_id = %cfg.id,
                                error = %err,
                                "native session/load failed; creating a new child for history sync"
                            );
                        }
                    }
                }
            }
        }

        let resumed = resumed_session.is_some();
        let history_rebuilt = !resumed
            && saved_record
                .as_ref()
                .is_some_and(|r| !r.messages.is_empty());
        let session = if let Some(loaded) = resumed_session {
            loaded
        } else {
            if matches!(target.effective_profile(), "spec" | "spec-plan") {
                if let Some(ref record) = saved_record {
                    if let Some(history) = build_history_summary(record) {
                        prefix = format!("{prefix}\n\n{history}");
                    }
                }
            }

            // 2. Claim a warm session if available for the same (agent_id, cwd) or (agent_id, ws.root).
            let claimed = if target.effective_profile() != "plan" {
                None
            } else {
                let mut guard = self.warm_sessions.write().await;
                let key_exact = (cfg.id.clone(), cwd.clone());
                let key_root = (cfg.id.clone(), ws.root.clone());
                let entry = guard.remove(&key_exact).or_else(|| guard.remove(&key_root));
                entry.and_then(|e| {
                    if e.created_at.elapsed() < WARM_SESSION_TTL
                        && !e.session.is_closed()
                        && e.session.read_only == read_only
                    {
                        Some(e.session)
                    } else {
                        e.session.close();
                        None
                    }
                })
            };

            if let Some(warm) = claimed {
                tracing::info!(
                    session_id = %warm.session_id,
                    agent_id = %warm.agent_id,
                    "claimed pre-warmed ACP session"
                );
                warm.set_permission_mode(effective_mode);
                warm
            } else {
                let session_id = format!("acp-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
                client::spawn_session(
                    session_id,
                    cfg,
                    ws.root.clone(),
                    read_only,
                    effective_mode,
                    target,
                    cwd,
                    prefix,
                )
                .await?
            }
        };

        session.continuity.store(resumed, Ordering::Release);
        session.history_revision.store(rev, Ordering::Release);
        session.set_chat_id(Some(resolved_chat_id.clone()));
        spawn_turn_recorder(ws.root.clone(), session.clone(), resolved_chat_id);

        let mut info = SessionInfo::from(session.as_ref());
        info.history_rebuilt = history_rebuilt;
        tracing::info!(
            session_id = %info.session_id,
            agent_id = %info.agent_id,
            cwd = %info.cwd,
            history_rebuilt = info.history_rebuilt,
            "ACP session ready"
        );
        self.sessions
            .write()
            .await
            .insert(info.session_id.clone(), session);
        Ok(info)
    }

    pub async fn open_child_cli(&self, root: &Path, chat: &str, agent: &str) -> Result<()> {
        let cfg = resolve_agent_config(Some(agent))?;
        let record = acp_chats::get(root, chat)?.context("主会话不存在")?;
        let list = chat_sync::overview(root, None)?;
        let row = list
            .iter()
            .find(|c| c["id"] == record.summary.id)
            .context("找不到会话")?;
        let child = row["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["agentId"] == agent)
            .context("无原生绑定")?;
        let id = child["nativeId"].as_str().context("无原生 ID")?;
        let cwd = PathBuf::from(child["cwd"].as_str().context("无工作目录")?).canonicalize()?;
        anyhow::ensure!(
            cwd.starts_with(root.canonicalize()?),
            "工作目录在当前工作区外"
        );
        anyhow::ensure!(
            !self
                .sessions
                .read()
                .await
                .values()
                .any(|s| s.workspace_root == root
                    && s.chat_id().as_deref() == Some(chat)
                    && s.is_busy()),
            "请等待当前对话完成"
        );
        client::open_child_cli(&cfg, &cwd, id).await
    }

    pub async fn active_chat_sessions(&self) -> HashMap<String, String> {
        let guard = self.sessions.read().await;
        guard
            .values()
            .filter(|s| !s.is_closed())
            .filter_map(|s| s.chat_id().map(|cid| (cid, s.session_id.clone())))
            .collect()
    }

    pub async fn find_session_by_chat(&self, chat_id: &str) -> Option<SessionInfo> {
        let guard = self.sessions.read().await;
        guard
            .values()
            .filter(|s| !s.is_closed() && s.chat_id().as_deref() == Some(chat_id))
            .max_by_key(|s| s.is_busy())
            .map(|s| SessionInfo::from(s.as_ref()))
    }

    pub async fn close_chat_sessions(&self, chat_id: &str) {
        let closing: Vec<Arc<AcpSession>> = {
            let mut guard = self.sessions.write().await;
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, s)| s.chat_id().as_deref() == Some(chat_id))
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        for session in closing {
            session.close();
        }
    }

    /// Query the agent's native `session/list` via an existing live/warm connection if available,
    /// falling back to a lightweight one-shot ACP handshake.
    pub async fn list_native_sessions(
        &self,
        agent_id: Option<&str>,
        cwd: Option<PathBuf>,
        cursor: Option<String>,
    ) -> Result<NativeSessionList> {
        let cfg = resolve_agent_config(agent_id)?;
        let live = {
            let guard = self.sessions.read().await;
            guard
                .values()
                .find(|s| !s.is_closed() && !s.is_busy() && s.agent_id == cfg.id)
                .cloned()
        };
        if let Some(session) = live {
            if let Ok(list) = session
                .list_native_sessions(cwd.clone(), cursor.clone())
                .await
            {
                return Ok(list);
            }
        }
        let warm = {
            let guard = self.warm_sessions.read().await;
            guard
                .iter()
                .find(|((aid, _), e)| {
                    aid == &cfg.id
                        && !e.session.is_closed()
                        && e.created_at.elapsed() < WARM_SESSION_TTL
                })
                .map(|(_, e)| e.session.clone())
        };
        if let Some(session) = warm {
            if let Ok(list) = session
                .list_native_sessions(cwd.clone(), cursor.clone())
                .await
            {
                return Ok(list);
            }
        }
        client::list_native_sessions(&cfg, cwd, cursor).await
    }

    /// Load an agent-native session via ACP `session/load`, returning the live session and replayed messages.
    #[allow(clippy::too_many_arguments)]
    pub async fn load_native_session(
        &self,
        agent_id: Option<&str>,
        native_session_id: String,
        native_cwd: Option<PathBuf>,
        target: ScopeTarget,
        ws: &WorkspaceTargetInfo,
        snapshot: &Value,
        read_only: bool,
        permission_mode: Option<PermissionMode>,
    ) -> Result<(SessionInfo, Vec<ReplayedMessage>)> {
        let cfg = resolve_agent_config(agent_id)?;
        let effective_mode = permission_mode.unwrap_or_else(|| {
            acp_config::load()
                .map(|r| r.permission_mode)
                .unwrap_or_default()
        });
        // Close any existing live session bound to the same native_session_id to avoid duplicates.
        let closing: Vec<Arc<AcpSession>> = {
            let mut guard = self.sessions.write().await;
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, s)| s.agent_id == cfg.id && s.native_session_id == native_session_id)
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        for s in closing {
            s.close();
        }

        let cwd = native_cwd
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| resolve_cwd(ws, &target));
        let prefix = build_context_prefix(ws, snapshot, &target);
        let session_id = format!("acp-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
        let (session, replayed) = client::load_session(
            session_id.clone(),
            cfg,
            ws.root.clone(),
            read_only,
            effective_mode,
            target,
            cwd,
            prefix,
            native_session_id,
        )
        .await?;
        let info = SessionInfo::from(session.as_ref());
        self.sessions.write().await.insert(session_id, session);
        Ok((info, replayed))
    }

    pub async fn list_sessions(&self) -> Vec<SessionInfo> {
        self.sessions
            .read()
            .await
            .values()
            .filter(|s| !s.is_closed())
            .map(|s| SessionInfo::from(s.as_ref()))
            .collect()
    }

    pub async fn get_session(&self, id: &str) -> Result<Arc<AcpSession>> {
        let session = self
            .sessions
            .read()
            .await
            .get(id)
            .cloned()
            .context("ACP 会话不存在或已关闭")?;
        if session.is_closed() {
            self.sessions.write().await.remove(id);
            anyhow::bail!("ACP 会话不存在或已关闭");
        }
        Ok(session)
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

    /// 进程退出时清理全部活跃与预热 ACP 会话，避免孤儿 Agent 子进程残留。
    pub async fn shutdown_all(&self) {
        self.tasks.shutdown();
        let sessions: Vec<Arc<AcpSession>> = {
            let mut guard = self.sessions.write().await;
            guard.drain().map(|(_, s)| s).collect()
        };
        let warm: Vec<Arc<AcpSession>> = {
            let mut guard = self.warm_sessions.write().await;
            guard.drain().map(|(_, e)| e.session).collect()
        };
        if !sessions.is_empty() || !warm.is_empty() {
            tracing::info!(
                active = sessions.len(),
                warm = warm.len(),
                "shutting down ACP sessions"
            );
            for session in sessions.into_iter().chain(warm) {
                session.close();
            }
        }
    }
}
