use super::*;
pub use crate::application::TurnIntent;
use crate::application::{admit, Admission, Outcome};
use crate::managed::turns::{ChatStore, Receipt};
pub(super) fn spawn_turn_recorder(root: PathBuf, session: Arc<AcpSession>, chat_id: String) {
    let mut rx = session.subscribe();
    let weak = Arc::downgrade(&session);
    tokio::spawn(async move {
        let mut assistant_id = format!("msg-{}-a", acp_chats::now_millis());
        let mut text = String::new();
        let mut thought = String::new();
        let mut tool_calls: Vec<ChatToolCallRecord> = Vec::new();
        let mut diffs: Vec<ChatDiffRecord> = Vec::new();

        let flush = |root: &Path,
                     chat_id: &str,
                     assistant_id: &str,
                     text: &str,
                     thought: &str,
                     tool_calls: &[ChatToolCallRecord],
                     diffs: &[ChatDiffRecord],
                     outcome: &str,
                     request: &str|
         -> anyhow::Result<()> {
            let session = weak.upgrade().ok_or_else(|| anyhow::anyhow!("closed"))?;
            let Ok(Some(mut record)) = acp_chats::get(root, chat_id) else {
                anyhow::bail!("chat missing");
            };
            let now = acp_chats::now_millis();
            if !(text.is_empty() && thought.is_empty() && tool_calls.is_empty() && diffs.is_empty())
            {
                let msg = ChatMessageRecord {
                    agent_id: Some(session.agent_id.clone()),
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
            }
            chat_sync::commit_receipt(
                root,
                &record,
                &session.agent_id,
                &session.native_session_id,
                &session.cwd,
                session.profile,
                outcome == "completed",
                Some((request, outcome)),
            )
        };

        let mut lag = false;
        loop {
            let ev = match rx.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    lag = true;
                    continue;
                }
                Err(_) => break,
            };
            match ev {
                StreamEvent::Message { text: chunk } => {
                    text.push_str(&chunk);
                }
                StreamEvent::Thought { text: chunk } => {
                    thought.push_str(&chunk);
                }
                StreamEvent::ToolCall {
                    tool_call_id,
                    title,
                    status,
                    kind,
                } => {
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
                    if let Some(session) = weak.upgrade() {
                        let turn = session.turn.lock().unwrap().take();
                        if let Some(turn) = turn.filter(|t| t.dispatched) {
                            let reason = match &ev {
                                StreamEvent::Done { stop_reason } => stop_reason.as_deref(),
                                _ => None,
                            };
                            let outcome = Outcome::classify(reason, lag);
                            let result = flush(
                                &root,
                                &chat_id,
                                &assistant_id,
                                &text,
                                &thought,
                                &tool_calls,
                                &diffs,
                                outcome.name(),
                                &turn.id,
                            );
                            session.continuity.store(
                                outcome == Outcome::Completed && result.is_ok(),
                                Ordering::Release,
                            );
                            if let Err(e) = result {
                                tracing::warn!("chat save: {e}");
                            }
                        }
                        session.recording.store(false, Ordering::Release);
                        session.recorded.notify_waiters();
                    }
                    lag = false;
                    assistant_id = format!("msg-{}-a", acp_chats::now_millis());
                    text.clear();
                    thought.clear();
                    tool_calls.clear();
                    diffs.clear();
                }
                StreamEvent::PermissionRequest { .. } => {}
            }
        }
    });
}

impl AcpManager {
    pub async fn queue_turn(
        &self,
        session: Arc<AcpSession>,
        intent: TurnIntent,
    ) -> Result<Option<Receipt>> {
        let TurnIntent {
            request_id,
            digest,
            user_text,
            target,
            content,
            prefix,
        } = intent;
        if let Some(id) = session.chat_id() {
            let siblings: Vec<_> = self
                .sessions
                .read()
                .await
                .values()
                .filter(|s| {
                    s.workspace_root == session.workspace_root && s.chat_id().as_ref() == Some(&id)
                })
                .cloned()
                .collect();
            for child in siblings {
                child.wait_for_recording().await;
            }
        }
        let _guard = self.turn_lock.lock().await;
        if session.chat_id().is_none() {
            let id = new_chat_id();
            session.set_chat_id(Some(id.clone()));
            spawn_turn_recorder(session.workspace_root.clone(), session.clone(), id);
        }
        let id = session.chat_id().unwrap();
        let busy = session.is_busy()
            || self.sessions.read().await.values().any(|s| {
                s.workspace_root == session.workspace_root
                    && s.chat_id().as_ref() == Some(&id)
                    && s.is_busy()
            });
        let store = ChatStore {
            root: &session.workspace_root,
            chat: &id,
        };
        let turn = match admit(&store, request_id, &digest, busy)? {
            Admission::Replay(receipt) => return Ok(Some(receipt)),
            Admission::New(turn) => turn,
        };
        drop(_guard);
        let record = acp_chats::get(&session.workspace_root, &id)?;
        let sync = record
            .as_ref()
            .map(|r| chat_sync::prepare(&session, r))
            .transpose()?
            .flatten();
        let s = session.clone();
        let before = Box::new(move || {
            let current = acp_chats::get(&s.workspace_root, &id)?;
            anyhow::ensure!(
                current.as_ref().map(|r| &r.messages) == record.as_ref().map(|r| &r.messages),
                "对话已变化，请重试"
            );
            let next = Self::record_user_message(current, &s, &user_text, target.as_ref());
            s.turn
                .lock()
                .unwrap()
                .as_mut()
                .context("missing turn")?
                .dispatch(&next)?;
            Ok(())
        });
        *session.turn.lock().unwrap() = Some(turn);
        session.recording.store(true, Ordering::Release);
        if let Err(err) = session.enqueue(content, prefix, sync, Some(before)) {
            session.turn.lock().unwrap().take();
            session.recording.store(false, Ordering::Release);
            session.recorded.notify_waiters();
            return Err(err);
        }
        Ok(None)
    }
    fn record_user_message(
        current: Option<ChatRecord>,
        session: &AcpSession,
        user_text: &str,
        target: Option<&ScopeTarget>,
    ) -> ChatRecord {
        let chat_id = session.chat_id().unwrap_or_else(new_chat_id);
        session.set_chat_id(Some(chat_id.clone()));
        let now = acp_chats::now_millis();
        let mut record = current.unwrap_or_else(|| {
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
            agent_id: Some(session.agent_id.clone()),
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
        record
    }
}
