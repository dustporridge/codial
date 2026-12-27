use crate::acp::build_history_summary;
pub use crate::acp::context;
use crate::acp::{auth, client, discover, tasks};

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
        let available_commands = s
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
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
            capabilities: s.capabilities.clone(),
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

fn spawn_turn_recorder(root: PathBuf, session: Arc<AcpSession>, chat_id: String) {
    let mut rx = session.subscribe();
    tokio::spawn(async move {
        let mut assistant_id = format!("msg-{}-a", acp_chats::now_millis());
        let mut text = String::new();
        let mut thought = String::new();
        let mut tool_calls: Vec<ChatToolCallRecord> = Vec::new();
        let mut diffs: Vec<ChatDiffRecord> = Vec::new();
        let mut has_output = false;

        let flush = |root: &Path,
                     chat_id: &str,
                     assistant_id: &str,
                     text: &str,
                     thought: &str,
                     tool_calls: &[ChatToolCallRecord],
                     diffs: &[ChatDiffRecord]| {
            if text.is_empty() && thought.is_empty() && tool_calls.is_empty() && diffs.is_empty() {
                return;
            }
            let Ok(Some(mut record)) = acp_chats::get(root, chat_id) else {
                return;
            };
            let now = acp_chats::now_millis();
            let msg = ChatMessageRecord {
                id: assistant_id.to_owned(),
                role: "assistant".to_owned(),
                text: text.to_owned(),
                thought: (!thought.is_empty()).then(|| thought.to_owned()),
                tool_calls: tool_calls.to_vec(),
                diffs: diffs.to_vec(),
                created_at: now,
            };
            if let Some(existing) = record.messages.iter_mut().find(|m| m.id == assistant_id) {
                *existing = msg;
            } else {
                record.messages.push(msg);
            }
            record.summary.message_count = record.messages.len();
            record.summary.updated_at = now;
            if !text.is_empty() {
                record.summary.last_preview = acp_chats::derive_preview(text);
            }
            let _ = acp_chats::save(root, &record);
        };

        while let Ok(ev) = rx.recv().await {
            match ev {
                StreamEvent::Message { text: chunk } => {
                    has_output = true;
                    text.push_str(&chunk);
                }
                StreamEvent::Thought { text: chunk } => {
                    has_output = true;
                    thought.push_str(&chunk);
                }
                StreamEvent::ToolCall {
                    tool_call_id,
                    title,
                    status,
                    kind,
                } => {
                    has_output = true;
                    let item = ChatToolCallRecord {
                        tool_call_id: tool_call_id.clone(),
                        title,
                        status,
                        kind,
                    };
                    if let Some(existing) = tool_calls
                        .iter_mut()
                        .find(|t| t.tool_call_id == tool_call_id)
                    {
                        *existing = item;
                    } else {
                        tool_calls.push(item);
                    }
                }
                StreamEvent::Update { update } => {
                    if let Some(items) = update.get("content").and_then(|v| v.as_array()) {
                        for item in items {
                            if item.get("type").and_then(|v| v.as_str()) == Some("diff") {
                                if let Some(path) = item.get("path").and_then(|v| v.as_str()) {
                                    has_output = true;
                                    let rec = ChatDiffRecord {
                                        path: path.to_owned(),
                                        old_text: item
                                            .get("oldText")
                                            .and_then(|v| v.as_str())
                                            .map(str::to_owned),
                                        new_text: item
                                            .get("newText")
                                            .and_then(|v| v.as_str())
                                            .map(str::to_owned),
                                    };
                                    if let Some(existing) =
                                        diffs.iter_mut().find(|d| d.path == path)
                                    {
                                        *existing = rec;
                                    } else {
                                        diffs.push(rec);
                                    }
                                }
                            }
                        }
                    }
                }
                StreamEvent::Done { .. } | StreamEvent::Error { .. } => {
                    if has_output {
                        flush(
                            &root,
                            &chat_id,
                            &assistant_id,
                            &text,
                            &thought,
                            &tool_calls,
                            &diffs,
                        );
                    }
                    assistant_id = format!("msg-{}-a", acp_chats::now_millis());
                    text.clear();
                    thought.clear();
                    tool_calls.clear();
                    diffs.clear();
                    has_output = false;
                }
                StreamEvent::PermissionRequest { .. } => {}
            }
        }
        if has_output {
            flush(
                &root,
                &chat_id,
                &assistant_id,
                &text,
                &thought,
                &tool_calls,
                &diffs,
            );
        }
    });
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

    pub async fn logout_agent(
        &self,
        id: &str,
        clear_host_cli: bool,
    ) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        let closing: Vec<Arc<AcpSession>> = {
            let mut guard = self.sessions.write().await;
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, s)| s.agent_id == id)
                .map(|(k, _)| k.clone())
                .collect();
            ids.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        for session in closing {
            session.close();
        }
        let warm_closing: Vec<Arc<AcpSession>> = {
            let mut guard = self.warm_sessions.write().await;
            let keys: Vec<(String, PathBuf)> =
                guard.keys().filter(|(aid, _)| aid == id).cloned().collect();
            keys.into_iter()
                .filter_map(|k| guard.remove(&k).map(|e| e.session))
                .collect()
        };
        for session in warm_closing {
            session.close();
        }
        self.tasks.clear_agent(id);

        let reg = acp_config::load()?;
        let existing = reg.agents.iter().find(|a| a.id == id).cloned();
        let pkg_id = existing
            .as_ref()
            .map(|a| a.effective_package_id().to_owned())
            .unwrap_or_else(|| id.to_owned());
        let executable = existing
            .as_ref()
            .map(|a| std::path::PathBuf::from(&a.command))
            .or_else(|| {
                discover::discover_local_agents(&reg)
                    .into_iter()
                    .find(|d| d.id == pkg_id)
                    .and_then(|d| d.executable_path)
            });

        let next_reg = if existing.is_some() {
            acp_config::remove(id)?
        } else {
            reg
        };
        let _ = acp_config::clear_isolated_auth_dir(id);
        if clear_host_cli {
            auth::clear_host_cli_auth(&pkg_id, executable.as_deref()).await?;
        }
        Ok((next_reg, acp_config::presets()))
    }

    pub fn set_default_agent(&self, id: &str) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((acp_config::set_default(id)?, acp_config::presets()))
    }

    pub fn save_settings(
        &self,
        npm_registry: Option<String>,
        proxy_url: Option<String>,
    ) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((
            acp_config::save_settings(npm_registry, proxy_url)?,
            acp_config::presets(),
        ))
    }

    pub fn save_permission_mode(
        &self,
        mode: PermissionMode,
    ) -> Result<(AcpRegistry, Vec<AcpAgentConfig>)> {
        Ok((
            acp_config::save_permission_mode(mode)?,
            acp_config::presets(),
        ))
    }

    pub fn snapshot_from_handshake(info: &HandshakeInfo) -> acp_config::VerifiedSnapshot {
        let verified_at = acp_chats::now_millis();
        acp_config::VerifiedSnapshot {
            verified_at,
            agent_version: info.agent_version.clone(),
            runtime_source: info.runtime.as_ref().map(|r| r.source.to_owned()),
            runtime_version: info.runtime.as_ref().and_then(|r| r.version.clone()),
            runtime_path: info
                .runtime
                .as_ref()
                .and_then(|r| r.path.as_ref().map(|p| p.display().to_string())),
        }
    }

    pub async fn test_agent(&self, id: &str) -> Result<HandshakeInfo> {
        let reg = acp_config::load()?;
        let cfg = reg
            .agents
            .into_iter()
            .find(|a| a.id == id)
            .context("未找到指定 ACP Agent")?;
        let info = client::probe(&cfg, None).await;
        if info.ok {
            let _ = acp_config::record_verification(id, Self::snapshot_from_handshake(&info));
        }
        Ok(info)
    }

    pub async fn test_agent_draft(&self, cfg: &AcpAgentConfig) -> HandshakeInfo {
        client::probe(cfg, None).await
    }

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
        // 1. Reuse existing live session bound to the same chat + agent.
        if let Some(cid) = chat_id.as_deref() {
            let existing = {
                let guard = self.sessions.read().await;
                guard
                    .values()
                    .find(|s| {
                        !s.is_closed()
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

        let cwd = resolve_cwd(ws, &target);
        let base_prefix = build_context_prefix(ws, snapshot, &target);
        let mut prefix = base_prefix.clone();

        let resolved_chat_id = chat_id.unwrap_or_else(new_chat_id);
        let saved_record = acp_chats::get(&ws.root, &resolved_chat_id).ok().flatten();

        // 1. True resume first: when reopening an existing chat with the same agent and a saved
        // native ACP session ID, try ACP `session/load` so the agent keeps full native context
        // (including `/compact` and tool memory). Fall back to summary injection on failure.
        let mut resumed_session: Option<Arc<AcpSession>> = None;
        if let Some(ref record) = saved_record {
            if record.summary.agent_id == cfg.id {
                if let Some(native_id) = record
                    .summary
                    .native_session_id
                    .as_deref()
                    .filter(|s| !s.is_empty())
                {
                    let resume_cwd = record
                        .summary
                        .native_cwd
                        .as_deref()
                        .map(PathBuf::from)
                        .filter(|p| p.is_absolute() && p.is_dir())
                        .unwrap_or_else(|| cwd.clone());
                    let session_id =
                        format!("acp-{}", SESSION_SEQ.fetch_add(1, Ordering::Relaxed));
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
                                "native session/load failed; falling back to new session with history summary"
                            );
                        }
                    }
                }
            }
        }

        let mut history_rebuilt = false;
        let session = if let Some(loaded) = resumed_session {
            loaded
        } else {
            if let Some(ref record) = saved_record {
                if let Some(history) = build_history_summary(record) {
                    prefix = format!("{prefix}\n\n{history}");
                    history_rebuilt = true;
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

    pub fn record_user_message(
        &self,
        root: &Path,
        session: &AcpSession,
        user_text: &str,
        target: Option<&ScopeTarget>,
    ) -> Result<ChatSummary> {
        let chat_id = session.chat_id().unwrap_or_else(new_chat_id);
        session.set_chat_id(Some(chat_id.clone()));
        let now = acp_chats::now_millis();
        let mut record = acp_chats::get(root, &chat_id)?.unwrap_or_else(|| {
            let scope = target.map(|t| t.scope).unwrap_or(session.scope);
            ChatRecord {
                summary: ChatSummary {
                    id: chat_id.clone(),
                    title: acp_chats::derive_title(user_text),
                    agent_id: session.agent_id.clone(),
                    agent_name: session.agent_name.clone(),
                    scope: scope_label(scope).to_owned(),
                    profile: (session.profile == "spec-plan").then(|| session.profile.into()),
                    project_id: target
                        .and_then(|t| t.project_id.clone())
                        .or_else(|| session.project_id.clone()),
                    module_id: target
                        .and_then(|t| t.module_id.clone())
                        .or_else(|| session.module_id.clone()),
                    created_at: now,
                    updated_at: now,
                    message_count: 0,
                    last_preview: String::new(),
                    native_session_id: (!session.native_session_id.is_empty())
                        .then(|| session.native_session_id.clone()),
                    native_cwd: Some(session.cwd.display().to_string()),
                },
                messages: Vec::new(),
            }
        });
        if record.summary.title == "新对话" || record.summary.title.trim().is_empty() {
            record.summary.title = acp_chats::derive_title(user_text);
        }
        record.summary.agent_id = session.agent_id.clone();
        record.summary.agent_name = session.agent_name.clone();
        if !session.native_session_id.is_empty() {
            record.summary.native_session_id = Some(session.native_session_id.clone());
        }
        record.summary.native_cwd = Some(session.cwd.display().to_string());
        record.messages.push(ChatMessageRecord {
            id: format!("msg-{now}-u"),
            role: "user".to_owned(),
            text: user_text.to_owned(),
            thought: None,
            tool_calls: Vec::new(),
            diffs: Vec::new(),
            created_at: now,
        });
        record.summary.message_count = record.messages.len();
        record.summary.updated_at = now;
        record.summary.last_preview = acp_chats::derive_preview(user_text);
        acp_chats::save(root, &record)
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
            .find(|s| !s.is_closed() && s.chat_id().as_deref() == Some(chat_id))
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
                .find(|s| !s.is_closed() && s.agent_id == cfg.id)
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
