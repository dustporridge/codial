use agent_client_protocol::{
    schema::ProtocolVersion,
    v1::{
        schema::{
            AuthMethod, AuthenticateRequest, CancelNotification, ContentBlock, InitializeRequest,
            McpServer, McpServerStdio, NewSessionRequest, PromptRequest, RequestPermissionOutcome,
            RequestPermissionRequest, RequestPermissionResponse, SelectedPermissionOutcome,
            SessionId, SessionNotification, SessionUpdate, TextContent,
        },
        ConnectionTo, Responder,
    },
    AcpAgent, AcpAgentConfig as SdkAgentConfig, Agent, Client,
};
use anyhow::{anyhow, Context, Result};
use codial_infra::acp_config::AcpAgentConfig;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{broadcast, mpsc, oneshot, Mutex};

static REQ_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandshakeInfo {
    pub ok: bool,
    pub auth_methods: Vec<serde_json::Value>,
    pub auth_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOptionDto {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Thought {
        text: String,
    },
    Message {
        text: String,
    },
    ToolCall {
        #[serde(rename = "toolCallId")]
        tool_call_id: String,
        title: String,
        status: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
    PermissionRequest {
        #[serde(rename = "requestId")]
        request_id: String,
        title: String,
        #[serde(rename = "toolCallId", skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        options: Vec<PermissionOptionDto>,
    },
    Done {
        #[serde(rename = "stopReason", skip_serializing_if = "Option::is_none")]
        stop_reason: Option<String>,
    },
    Error {
        message: String,
    },
}

enum SessionCommand {
    Prompt { content: String },
    Cancel,
    Close,
}

type PendingPermissions = Arc<Mutex<HashMap<String, oneshot::Sender<RequestPermissionOutcome>>>>;

pub struct AcpSession {
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub scope: super::context::AcpScope,
    pub project_id: Option<String>,
    pub module_id: Option<String>,
    pub cwd: PathBuf,
    busy: Arc<AtomicBool>,
    tx: mpsc::UnboundedSender<SessionCommand>,
    events: broadcast::Sender<StreamEvent>,
    pending_permissions: PendingPermissions,
}

impl AcpSession {
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<StreamEvent> {
        self.events.subscribe()
    }

    pub fn send_prompt(&self, content: String) -> Result<()> {
        anyhow::ensure!(!self.busy.swap(true, Ordering::AcqRel), "当前请求尚未结束");
        self.tx
            .send(SessionCommand::Prompt { content })
            .inspect_err(|_| self.busy.store(false, Ordering::Release))
            .map_err(|_| anyhow!("ACP 会话已关闭"))
    }

    pub fn cancel(&self) -> Result<()> {
        self.tx
            .send(SessionCommand::Cancel)
            .map_err(|_| anyhow!("ACP 会话已关闭"))
    }

    pub fn close(&self) {
        let _ = self.tx.send(SessionCommand::Close);
    }

    pub async fn respond_permission(
        &self,
        request_id: &str,
        option_id: Option<String>,
        cancelled: bool,
    ) -> Result<()> {
        let sender = self
            .pending_permissions
            .lock()
            .await
            .remove(request_id)
            .context("权限请求不存在或已过期")?;
        let outcome = if cancelled {
            RequestPermissionOutcome::Cancelled
        } else if let Some(id) = option_id {
            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id))
        } else {
            RequestPermissionOutcome::Cancelled
        };
        let _ = sender.send(outcome);
        Ok(())
    }
}

fn build_sdk_agent(cfg: &AcpAgentConfig) -> AcpAgent {
    let mut sdk = SdkAgentConfig::new(&cfg.command).args(cfg.args.clone());
    for (k, v) in &cfg.env {
        sdk = sdk.env(k.clone(), v.clone());
    }
    AcpAgent::new(sdk)
}

fn build_codial_mcp_server(workspace_root: &Path, read_only: bool) -> Result<McpServer> {
    let exe = std::env::current_exe().context("无法获取当前 codial 可执行文件路径")?;
    let mut args = vec![
        "--root".to_owned(),
        workspace_root.display().to_string(),
        "mcp".to_owned(),
    ];
    if read_only {
        args.push("--read-only".to_owned());
    }
    Ok(McpServer::Stdio(
        McpServerStdio::new("codial", exe).args(args),
    ))
}

fn extract_chunk_text(chunk: &agent_client_protocol::v1::schema::ContentChunk) -> Option<String> {
    match &chunk.content {
        ContentBlock::Text(t) => Some(t.text.clone()),
        _ => None,
    }
}

fn forward_notification(tx: &broadcast::Sender<StreamEvent>, notif: SessionNotification) {
    match notif.update {
        SessionUpdate::AgentMessageChunk(chunk) => {
            if let Some(text) = extract_chunk_text(&chunk) {
                let _ = tx.send(StreamEvent::Message { text });
            }
        }
        SessionUpdate::AgentThoughtChunk(chunk) => {
            if let Some(text) = extract_chunk_text(&chunk) {
                let _ = tx.send(StreamEvent::Thought { text });
            }
        }
        SessionUpdate::ToolCall(tc) => {
            let _ = tx.send(StreamEvent::ToolCall {
                tool_call_id: tc.tool_call_id.to_string(),
                title: tc.title,
                status: format!("{:?}", tc.status),
                kind: Some(format!("{:?}", tc.kind)),
            });
        }
        SessionUpdate::ToolCallUpdate(upd) => {
            let title = upd
                .fields
                .title
                .unwrap_or_else(|| upd.tool_call_id.to_string());
            let status = upd
                .fields
                .status
                .map(|s| format!("{s:?}"))
                .unwrap_or_else(|| "Updated".into());
            let _ = tx.send(StreamEvent::ToolCall {
                tool_call_id: upd.tool_call_id.to_string(),
                title,
                status,
                kind: upd.fields.kind.map(|k| format!("{k:?}")),
            });
        }
        _ => {}
    }
}

/// Probe a disposable session without sending project files, tools or prompts.
async fn check_session(
    cx: ConnectionTo<Agent>,
    method: Option<String>,
) -> Result<HandshakeInfo, agent_client_protocol::Error> {
    let resp = cx
        .send_request(InitializeRequest::new(ProtocolVersion::V1))
        .block_task()
        .await?;
    let auth_methods = resp
        .auth_methods
        .iter()
        .map(|a| {
            serde_json::json!({
                "id":a.id().to_string(),
                "name":a.name(),
                "terminal":matches!(a,AuthMethod::Terminal(_))
            })
        })
        .collect();
    let mut info = HandshakeInfo {
        ok: false,
        auth_methods,
        auth_required: false,
        protocol_version: Some(format!("{:?}", resp.protocol_version)),
        agent_name: resp.agent_info.as_ref().map(|i| i.name.clone()),
        agent_version: resp.agent_info.as_ref().map(|i| i.version.clone()),
        error: None,
    };
    if let Some(id) = method {
        let Some(auth) = resp
            .auth_methods
            .iter()
            .find(|a| a.id().to_string() == id && matches!(a, AuthMethod::Agent(_)))
        else {
            info.error = Some("当前 Agent 未提供该登录方式".into());
            return Ok(info);
        };
        if let Err(e) = cx
            .send_request(AuthenticateRequest::new(auth.id().clone()))
            .block_task()
            .await
        {
            info.error = Some(e.to_string());
            info.auth_required = true;
            return Ok(info);
        }
    }
    let Ok(dir) = tempfile::tempdir() else {
        info.error = Some("临时目录不可用".into());
        return Ok(info);
    };
    match cx
        .send_request(NewSessionRequest::new(dir.path().to_owned()))
        .block_task()
        .await
    {
        Ok(_) => info.ok = true,
        Err(e) => {
            info.auth_required = e.code == agent_client_protocol::Error::auth_required().code;
            info.error = Some(e.to_string())
        }
    }
    Ok(info)
}

pub async fn probe(cfg: &AcpAgentConfig, method: Option<String>) -> HandshakeInfo {
    let timeout = if method.is_some() { 180 } else { 35 };
    let fut = Client
        .v1()
        .name("codial-test")
        .connect_with(build_sdk_agent(cfg), move |cx| check_session(cx, method));
    let error = match tokio::time::timeout(Duration::from_secs(timeout), fut).await {
        Ok(Ok(info)) => return info,
        Ok(Err(e)) => e.to_string(),
        Err(_) => format!("ACP 连接或授权超时（{timeout}s）"),
    };
    HandshakeInfo {
        ok: false,
        auth_methods: vec![],
        auth_required: false,
        protocol_version: None,
        agent_name: None,
        agent_version: None,
        error: Some(error),
    }
}

/// Spawn a live ACP agent session with `codial mcp` automatically injected.
#[allow(clippy::too_many_arguments)]
pub async fn spawn_session(
    session_id: String,
    cfg: AcpAgentConfig,
    workspace_root: PathBuf,
    read_only: bool,
    target: super::context::ScopeTarget,
    cwd: PathBuf,
    context_prefix: String,
) -> Result<Arc<AcpSession>> {
    let mcp_server = build_codial_mcp_server(&workspace_root, read_only)?;
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<SessionCommand>();
    let (event_tx, _) = broadcast::channel::<StreamEvent>(256);
    let pending_permissions: PendingPermissions = Arc::new(Mutex::new(HashMap::new()));
    let busy = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = oneshot::channel::<Result<()>>();

    let notif_tx = event_tx.clone();
    let perm_tx = event_tx.clone();
    let task_event_tx = event_tx.clone();
    let inner_event_tx = event_tx.clone();
    let perm_map_for_cancel = pending_permissions.clone();
    let perm_map = pending_permissions.clone();

    let task_busy = busy.clone();
    let inner_busy = busy.clone();
    let ready_slot = Arc::new(Mutex::new(Some(ready_tx)));
    let inner_ready = ready_slot.clone();
    let agent = build_sdk_agent(&cfg);
    let cwd_for_task = cwd.clone();

    let worker = tokio::spawn(async move {
        let run_result = Client
            .v1()
            .name("codial")
            .on_receive_notification(
                move |notif: SessionNotification, _cx| {
                    let tx = notif_tx.clone();
                    async move {
                        forward_notification(&tx, notif);
                        Ok(())
                    }
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                move |req: RequestPermissionRequest,
                      responder: Responder<RequestPermissionResponse>,
                      _cx| {
                    let tx = perm_tx.clone();
                    let perms = perm_map.clone();
                    async move {
                        let title = req
                            .tool_call
                            .fields
                            .title
                            .clone()
                            .unwrap_or_else(|| req.tool_call.tool_call_id.to_string());
                        // ACP titles are untrusted display text, never an authorization identity.
                        let request_id =
                            format!("perm-{}", REQ_SEQ.fetch_add(1, Ordering::Relaxed));
                        let (answer_tx, answer_rx) = oneshot::channel();
                        perms.lock().await.insert(request_id.clone(), answer_tx);
                        let options = req
                            .options
                            .iter()
                            .map(|o| PermissionOptionDto {
                                option_id: o.option_id.to_string(),
                                name: o.name.clone(),
                                kind: format!("{:?}", o.kind),
                            })
                            .collect();
                        let _ = tx.send(StreamEvent::PermissionRequest {
                            request_id: request_id.clone(),
                            title,
                            tool_call_id: Some(req.tool_call.tool_call_id.to_string()),
                            options,
                        });
                        let outcome = match tokio::time::timeout(Duration::from_secs(180),answer_rx).await {
                            Ok(Ok(o)) => o,
                            _ => {perms.lock().await.remove(&request_id);RequestPermissionOutcome::Cancelled}
                        };
                        responder.respond(RequestPermissionResponse::new(outcome))
                    }
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(agent, |cx: ConnectionTo<Agent>| async move {
                cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
                    .block_task()
                    .await?;

                let new_req = NewSessionRequest::new(cwd_for_task).mcp_servers(vec![mcp_server]);
                let new_resp = cx.send_request(new_req).block_task().await?;
                let acp_session_id: SessionId = new_resp.session_id;

                if let Some(tx) = inner_ready.lock().await.take() {
                    let _ = tx.send(Ok(()));
                }

                let mut first_turn = true;
                while let Some(cmd) = cmd_rx.recv().await {
                    match cmd {
                        SessionCommand::Close => break,
                        SessionCommand::Cancel => {
                            let _ = cx
                                .send_notification(CancelNotification::new(acp_session_id.clone()));
                        }
                        SessionCommand::Prompt { content } => {
                            inner_busy.store(true, Ordering::Relaxed);
                            let full_prompt = if first_turn {
                                first_turn = false;
                                format!("{context_prefix}\n\n[User Request]\n{content}")
                            } else {
                                content
                            };
                            let prompt_req = PromptRequest::new(
                                acp_session_id.clone(),
                                vec![ContentBlock::Text(TextContent::new(full_prompt))],
                            );
                            let pending = cx.send_request(prompt_req).block_task();
                            tokio::pin!(pending);
                            let result = loop {
                                tokio::select!{
                                    result=&mut pending=>break result,
                                    cmd=cmd_rx.recv()=>match cmd{
                                        Some(SessionCommand::Cancel)=>{
                                            perm_map_for_cancel.lock().await.clear();
                                            let _=cx.send_notification(CancelNotification::new(acp_session_id.clone()));
                                        }
                                        Some(SessionCommand::Prompt{..})=>continue,
                                        _=>return Ok(()),
                                    }
                                }
                            };
                            inner_busy.store(false, Ordering::Relaxed);
                            match result {
                                Ok(resp) => {
                                    let _ = inner_event_tx.send(StreamEvent::Done {
                                        stop_reason: Some(format!("{:?}", resp.stop_reason)),
                                    });
                                }
                                Err(err) => {
                                    let _ = inner_event_tx.send(StreamEvent::Error {
                                        message: err.to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
                Ok(())
            })
            .await;

        if let Err(err) = run_result {
            if let Some(tx) = ready_slot.lock().await.take() {
                let _ = tx.send(Err(anyhow!("{err}")));
            } else {
                let _ = task_event_tx.send(StreamEvent::Error {
                    message: err.to_string(),
                });
            }
        }
        task_busy.store(false, Ordering::Relaxed);
    });

    match tokio::time::timeout(Duration::from_secs(15), ready_rx).await {
        Ok(Ok(Ok(()))) => Ok(Arc::new(AcpSession {
            session_id,
            agent_id: cfg.id,
            agent_name: cfg.name,
            scope: target.scope,
            project_id: target.project_id,
            module_id: target.module_id,
            cwd,
            busy,
            tx: cmd_tx,
            events: event_tx,
            pending_permissions,
        })),
        Ok(Ok(Err(e))) => Err(e),
        Ok(Err(_)) => Err(anyhow!("ACP 会话初始化意外中断")),
        Err(_) => {
            worker.abort();
            Err(anyhow!("ACP 会话启动超时（15s）"))
        }
    }
}
