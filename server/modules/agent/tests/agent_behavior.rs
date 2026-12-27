use codial_agent::{
    AgentRuntime, AgentService, AuthMethodInfo, BoxFuture, ChatRecord, ChatSummary,
    DirectLoginRequest, PromptRequest, RuntimeEvent, RuntimeSessionHandle, SessionBinding,
    ToolApprovalDecision,
};
use codial_shared::{CodialError, Result, WorkspaceId};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

#[derive(Default)]
struct MockRuntime {
    authed: Mutex<Vec<(String, String)>>,
    denied_tools: Mutex<Vec<String>>,
    cancelled: Mutex<Vec<String>>,
}

impl AgentRuntime for MockRuntime {
    fn list_auth_methods(&self, _agent_id: &str) -> BoxFuture<'_, Result<Vec<AuthMethodInfo>>> {
        Box::pin(async {
            Ok(vec![AuthMethodInfo {
                id: "oauth".into(),
                name: "OAuth Login".into(),
                description: None,
            }])
        })
    }

    fn authenticate(
        &self,
        agent_id: &str,
        method_id: &str,
        _target_version: Option<&str>,
    ) -> BoxFuture<'_, Result<()>> {
        self.authed
            .lock()
            .unwrap()
            .push((agent_id.to_owned(), method_id.to_owned()));
        Box::pin(async { Ok(()) })
    }

    fn open_session(
        &self,
        _agent_id: &str,
        _workspace_root: &str,
    ) -> BoxFuture<'_, Result<RuntimeSessionHandle>> {
        Box::pin(async {
            Ok(RuntimeSessionHandle {
                runtime_session_id: "rt-1".into(),
            })
        })
    }

    fn send_prompt(
        &self,
        _session: &RuntimeSessionHandle,
        _request: PromptRequest,
        events: mpsc::UnboundedSender<RuntimeEvent>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let _ = events.send(RuntimeEvent::ToolCallRequest {
                tool_call_id: "tc-unauthorized".into(),
                tool_name: "shell_exec".into(),
                title: "Unauthorized shell".into(),
            });
            let _ = events.send(RuntimeEvent::TextDelta {
                text: "done".into(),
            });
            let _ = events.send(RuntimeEvent::Done);
            Ok(())
        })
    }

    fn approve_tool(
        &self,
        _session: &RuntimeSessionHandle,
        tool_call_id: &str,
        decision: ToolApprovalDecision,
    ) -> BoxFuture<'_, Result<()>> {
        if matches!(decision, ToolApprovalDecision::Deny { .. }) {
            self.denied_tools
                .lock()
                .unwrap()
                .push(tool_call_id.to_owned());
        }
        Box::pin(async { Ok(()) })
    }

    fn cancel(&self, session: &RuntimeSessionHandle) -> BoxFuture<'_, Result<()>> {
        self.cancelled
            .lock()
            .unwrap()
            .push(session.runtime_session_id.clone());
        Box::pin(async { Ok(()) })
    }

    fn close_session(&self, _session: &RuntimeSessionHandle) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn direct_login_method_id_tool_auth_and_workspace_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(".codial").join("state.sqlite3");
    let runtime = Arc::new(MockRuntime::default());
    let ws1 = WorkspaceId::new("ws-1");
    let ws2 = WorkspaceId::new("ws-2");

    let svc = AgentService::new(ws1.clone(), dir.path(), &db, false, runtime.clone()).unwrap();

    // Direct login contract uses `methodId`
    let req: DirectLoginRequest =
        serde_json::from_str(r#"{"agentId":"codex","methodId":"oauth"}"#).unwrap();
    svc.direct_login(&req).await.unwrap();
    assert_eq!(
        runtime.authed.lock().unwrap().as_slice(),
        &[("codex".to_owned(), "oauth".to_owned())]
    );

    // Save chat & binding in ws1
    let chat = ChatRecord {
        summary: ChatSummary {
            id: "chat-1".into(),
            title: "Plan".into(),
            agent_id: "codex".into(),
            agent_name: "Codex".into(),
            scope: "workspace".into(),
            profile: None,
            project_id: None,
            module_id: None,
            created_at: 1,
            updated_at: 1,
            message_count: 0,
            last_preview: String::new(),
            native_session_id: None,
            native_cwd: None,
        },
        messages: vec![],
    };
    svc.save_chat(&chat).unwrap();
    svc.save_binding(&SessionBinding {
        chat_id: "chat-1".into(),
        workspace_id: ws1.clone(),
        agent_id: "codex".into(),
        model_id: None,
        permission_mode: "default".into(),
        account_identity: Some("user-a".into()),
        updated_at: "2026-01-01T00:00:00Z".into(),
    })
    .unwrap();

    // Restoring chat with different account identity must fail
    let (tx, _rx) = mpsc::unbounded_channel();
    assert!(matches!(
        svc.run_prompt(
            PromptRequest {
                workspace_id: ws1.clone(),
                chat_id: "chat-1".into(),
                agent_id: "codex".into(),
                prompt: "hi".into(),
                allowed_tools: BTreeSet::new(),
                account_identity: Some("user-b".into()),
            },
            tx,
        )
        .await,
        Err(CodialError::Conflict(_))
    ));

    // Running with valid identity automatically denies unauthorized tool call
    let (tx2, mut rx2) = mpsc::unbounded_channel();
    let handle = svc
        .run_prompt(
            PromptRequest {
                workspace_id: ws1.clone(),
                chat_id: "chat-1".into(),
                agent_id: "codex".into(),
                prompt: "hi".into(),
                allowed_tools: BTreeSet::from(["codial_sync_state".to_owned()]),
                account_identity: Some("user-a".into()),
            },
            tx2,
        )
        .await
        .unwrap();
    let mut got_done = false;
    while let Some(ev) = rx2.recv().await {
        if matches!(ev, RuntimeEvent::Done) {
            got_done = true;
            break;
        }
    }
    assert!(got_done);
    assert_eq!(
        runtime.denied_tools.lock().unwrap().as_slice(),
        &["tc-unauthorized".to_owned()]
    );

    svc.cancel(&handle).await.unwrap();
    assert_eq!(
        runtime.cancelled.lock().unwrap().as_slice(),
        &["rt-1".to_owned()]
    );

    // Workspace 2 sees zero chats from workspace 1
    let svc2 = AgentService::new(ws2, dir.path(), &db, false, runtime).unwrap();
    assert!(svc2.list_chats().unwrap().is_empty());
}
