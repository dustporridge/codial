use crate::acp::protocol::{JsonRpcMessage, JsonRpcRequest};
use crate::{
    AgentRuntime, AuthMethodInfo, BoxFuture, PromptRequest, RuntimeEvent, RuntimeSessionHandle,
    ToolApprovalDecision,
};
use codial_shared::{CodialError, Result};
use serde_json::json;
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, Mutex},
};

#[derive(Debug, Clone)]
pub struct AcpCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
}

struct LiveSession {
    child: Mutex<Child>,
    stdin: Mutex<ChildStdin>,
    stdout: Mutex<BufReader<ChildStdout>>,
    next_id: AtomicU64,
}

impl LiveSession {
    async fn send_rpc(&self, method: &str, params: serde_json::Value) -> Result<u64> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let req = JsonRpcRequest {
            jsonrpc: "2.0",
            id,
            method: method.to_owned(),
            params: Some(params),
        };
        let mut line = serde_json::to_string(&req)
            .map_err(|e| CodialError::internal(format!("serialize ACP rpc: {e}")))?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| CodialError::internal(format!("write ACP stdin: {e}")))?;
        stdin
            .flush()
            .await
            .map_err(|e| CodialError::internal(format!("flush ACP stdin: {e}")))?;
        Ok(id)
    }

    async fn read_message(&self, timeout: Duration) -> Result<Option<JsonRpcMessage>> {
        let mut stdout = self.stdout.lock().await;
        let mut line = String::new();
        let n = tokio::time::timeout(timeout, stdout.read_line(&mut line))
            .await
            .map_err(|_| CodialError::internal("ACP 子进程响应超时"))?
            .map_err(|e| CodialError::internal(format!("read ACP stdout: {e}")))?;
        if n == 0 {
            return Ok(None);
        }
        let msg: JsonRpcMessage = serde_json::from_str(line.trim())
            .map_err(|e| CodialError::internal(format!("invalid ACP json line: {e}")))?;
        Ok(Some(msg))
    }

    async fn kill_and_reap(&self) {
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

/// Local subprocess ACP adapter implementing `crate::AgentRuntime`.
pub struct AcpRuntime {
    commands: Mutex<HashMap<String, AcpCommandSpec>>,
    sessions: Mutex<HashMap<String, Arc<LiveSession>>>,
    session_seq: AtomicU64,
    io_timeout: Duration,
}

impl AcpRuntime {
    pub fn new(io_timeout: Duration) -> Self {
        Self {
            commands: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            session_seq: AtomicU64::new(1),
            io_timeout,
        }
    }

    pub async fn register_agent(&self, agent_id: impl Into<String>, spec: AcpCommandSpec) {
        self.commands.lock().await.insert(agent_id.into(), spec);
    }

    async fn get_session(&self, handle: &RuntimeSessionHandle) -> Result<Arc<LiveSession>> {
        self.sessions
            .lock()
            .await
            .get(&handle.runtime_session_id)
            .cloned()
            .ok_or_else(|| CodialError::not_found("ACP 运行时会话不存在或已关闭"))
    }
}

impl AgentRuntime for AcpRuntime {
    fn list_auth_methods(&self, agent_id: &str) -> BoxFuture<'_, Result<Vec<AuthMethodInfo>>> {
        let agent_id = agent_id.to_owned();
        Box::pin(async move {
            let handle = self.open_session(&agent_id, ".").await?;
            let sess = self.get_session(&handle).await?;
            let _ = sess.send_rpc("auth/methods", json!({})).await?;
            let msg = sess.read_message(self.io_timeout).await?;
            let _ = self.close_session(&handle).await;
            let Some(msg) = msg else {
                return Ok(Vec::new());
            };
            if let Some(err) = msg.error {
                return Err(CodialError::internal(format!(
                    "ACP auth/methods error: {err}"
                )));
            }
            let list = msg
                .result
                .and_then(|v| serde_json::from_value::<Vec<AuthMethodInfo>>(v).ok())
                .unwrap_or_default();
            Ok(list)
        })
    }

    fn authenticate(
        &self,
        agent_id: &str,
        method_id: &str,
        target_version: Option<&str>,
    ) -> BoxFuture<'_, Result<()>> {
        let agent_id = agent_id.to_owned();
        let method_id = method_id.to_owned();
        let target_version = target_version.map(str::to_owned);
        Box::pin(async move {
            let handle = self.open_session(&agent_id, ".").await?;
            let sess = self.get_session(&handle).await?;
            let _ = sess
                .send_rpc(
                    "authenticate",
                    json!({ "methodId": method_id, "targetVersion": target_version }),
                )
                .await?;
            let msg = sess.read_message(self.io_timeout).await?;
            let _ = self.close_session(&handle).await;
            if let Some(err) = msg.and_then(|m| m.error) {
                return Err(CodialError::internal(format!(
                    "ACP authenticate failed: {err}"
                )));
            }
            Ok(())
        })
    }

    fn open_session(
        &self,
        agent_id: &str,
        workspace_root: &str,
    ) -> BoxFuture<'_, Result<RuntimeSessionHandle>> {
        let agent_id = agent_id.to_owned();
        let workspace_root = workspace_root.to_owned();
        Box::pin(async move {
            let spec = self
                .commands
                .lock()
                .await
                .get(&agent_id)
                .cloned()
                .ok_or_else(|| CodialError::not_found(format!("未配置 ACP Agent：{agent_id}")))?;

            let program = crate::managed::agent_install::resolve_program_in_enriched_path(
                &spec.program,
            );
            let mut cmd = Command::new(&program);
            if !spec.env.contains_key("PATH") {
                if let Some(path) = crate::managed::agent_install::enriched_path_env() {
                    cmd.env("PATH", path);
                }
            }
            cmd.args(&spec.args)
                .envs(&spec.env)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            let mut child = cmd.spawn().map_err(|e| {
                CodialError::internal(format!("启动 ACP 子进程失败 ({}): {e}", spec.program))
            })?;
            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| CodialError::internal("无法获取 ACP stdin"))?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| CodialError::internal("无法获取 ACP stdout"))?;

            let sess = Arc::new(LiveSession {
                child: Mutex::new(child),
                stdin: Mutex::new(stdin),
                stdout: Mutex::new(BufReader::new(stdout)),
                next_id: AtomicU64::new(1),
            });

            // Handshake: initialize
            let _ = sess
                .send_rpc("initialize", json!({ "workspaceRoot": workspace_root }))
                .await?;
            let init_resp = sess.read_message(self.io_timeout).await?;
            match init_resp {
                Some(m) if m.error.is_none() => {}
                Some(m) => {
                    sess.kill_and_reap().await;
                    return Err(CodialError::internal(format!(
                        "ACP initialize 失败: {:?}",
                        m.error
                    )));
                }
                None => {
                    sess.kill_and_reap().await;
                    return Err(CodialError::internal("ACP 子进程在握手期间提前退出"));
                }
            }

            let id = format!("acp-{}", self.session_seq.fetch_add(1, Ordering::SeqCst));
            self.sessions.lock().await.insert(id.clone(), sess);
            Ok(RuntimeSessionHandle {
                runtime_session_id: id,
            })
        })
    }

    fn send_prompt(
        &self,
        session: &RuntimeSessionHandle,
        request: PromptRequest,
        events: mpsc::UnboundedSender<RuntimeEvent>,
    ) -> BoxFuture<'_, Result<()>> {
        let session = session.clone();
        Box::pin(async move {
            let sess = self.get_session(&session).await?;
            let req_id = sess
                .send_rpc(
                    "session/prompt",
                    json!({
                        "chatId": request.chat_id,
                        "prompt": request.prompt,
                    }),
                )
                .await?;

            loop {
                let Some(msg) = sess.read_message(self.io_timeout).await? else {
                    let _ = events.send(RuntimeEvent::Error {
                        message: "ACP 子进程意外退出".into(),
                    });
                    return Err(CodialError::internal("ACP 子进程意外退出"));
                };

                if let Some(method) = msg.method.as_deref() {
                    let params = msg.params.unwrap_or_else(|| json!({}));
                    match method {
                        "session/delta" => {
                            if let Some(text) = params["text"].as_str() {
                                let _ = events.send(RuntimeEvent::TextDelta {
                                    text: text.to_owned(),
                                });
                            }
                        }
                        "session/thought" => {
                            if let Some(text) = params["text"].as_str() {
                                let _ = events.send(RuntimeEvent::ThoughtDelta {
                                    text: text.to_owned(),
                                });
                            }
                        }
                        "session/tool_request" => {
                            let _ = events.send(RuntimeEvent::ToolCallRequest {
                                tool_call_id: params["toolCallId"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_owned(),
                                tool_name: params["toolName"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_owned(),
                                title: params["title"].as_str().unwrap_or_default().to_owned(),
                            });
                        }
                        "session/tool_result" => {
                            let _ = events.send(RuntimeEvent::ToolCallResult {
                                tool_call_id: params["toolCallId"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .to_owned(),
                                status: params["status"].as_str().unwrap_or("ok").to_owned(),
                            });
                        }
                        _ => {}
                    }
                    continue;
                }

                if msg.id == Some(req_id) {
                    if let Some(err) = msg.error {
                        let message = err["message"]
                            .as_str()
                            .unwrap_or("ACP prompt error")
                            .to_owned();
                        let _ = events.send(RuntimeEvent::Error {
                            message: message.clone(),
                        });
                        return Err(CodialError::internal(message));
                    }
                    if msg.result.as_ref().and_then(|r| r["cancelled"].as_bool()) == Some(true) {
                        let _ = events.send(RuntimeEvent::Cancelled);
                    } else {
                        let _ = events.send(RuntimeEvent::Done);
                    }
                    return Ok(());
                }
            }
        })
    }

    fn approve_tool(
        &self,
        session: &RuntimeSessionHandle,
        tool_call_id: &str,
        decision: ToolApprovalDecision,
    ) -> BoxFuture<'_, Result<()>> {
        let session = session.clone();
        let tool_call_id = tool_call_id.to_owned();
        Box::pin(async move {
            let sess = self.get_session(&session).await?;
            let _ = sess
                .send_rpc(
                    "session/tool_approval",
                    json!({ "toolCallId": tool_call_id, "decision": decision }),
                )
                .await?;
            Ok(())
        })
    }

    fn cancel(&self, session: &RuntimeSessionHandle) -> BoxFuture<'_, Result<()>> {
        let session = session.clone();
        Box::pin(async move {
            let sess = self.get_session(&session).await?;
            let _ = sess.send_rpc("session/cancel", json!({})).await?;
            Ok(())
        })
    }

    fn close_session(&self, session: &RuntimeSessionHandle) -> BoxFuture<'_, Result<()>> {
        let session = session.clone();
        Box::pin(async move {
            if let Some(sess) = self
                .sessions
                .lock()
                .await
                .remove(&session.runtime_session_id)
            {
                sess.kill_and_reap().await;
            }
            Ok(())
        })
    }
}
