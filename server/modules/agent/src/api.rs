use crate::{
    domain::{
        AuthMethodInfo, ChatRecord, ChatSummary, DirectLoginRequest, PromptRequest, RuntimeEvent,
        SessionBinding, ToolApprovalDecision,
    },
    runtime::{AgentRuntime, RuntimeSessionHandle},
    storage::{
        delete_chat_tx, init_tables, list_chats, load_binding, load_chat, save_binding_tx,
        save_chat_tx,
    },
};
use codial_foundation::{
    sqlite::{in_tx, open_ro, open_rw},
    CodialError, Result, WorkspaceId,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::mpsc;

pub struct AgentService<R: AgentRuntime> {
    workspace_id: WorkspaceId,
    workspace_root: PathBuf,
    db_path: PathBuf,
    readonly: bool,
    runtime: Arc<R>,
}

impl<R: AgentRuntime + 'static> AgentService<R> {
    pub fn new(
        workspace_id: WorkspaceId,
        workspace_root: impl AsRef<Path>,
        db_path: impl AsRef<Path>,
        readonly: bool,
        runtime: Arc<R>,
    ) -> Result<Self> {
        let db_path = db_path.as_ref().to_path_buf();
        if !readonly {
            let conn = open_rw(&db_path)?;
            init_tables(&conn)?;
        }
        Ok(Self {
            workspace_id,
            workspace_root: workspace_root.as_ref().to_path_buf(),
            db_path,
            readonly,
            runtime,
        })
    }

    fn require_writable(&self) -> Result<()> {
        if self.readonly {
            return Err(CodialError::read_only("当前工作区为只读模式"));
        }
        Ok(())
    }

    pub async fn list_auth_methods(&self, agent_id: &str) -> Result<Vec<AuthMethodInfo>> {
        self.runtime.list_auth_methods(agent_id).await
    }

    pub async fn direct_login(&self, req: &DirectLoginRequest) -> Result<()> {
        if req.method_id.trim().is_empty() {
            return Err(CodialError::invalid_input("缺少登录方式 methodId"));
        }
        self.runtime
            .authenticate(&req.agent_id, &req.method_id, req.target_version.as_deref())
            .await
    }

    pub fn list_chats(&self) -> Result<Vec<ChatSummary>> {
        let conn = open_ro(&self.db_path)?;
        list_chats(&conn, &self.workspace_id)
    }

    pub fn load_chat(&self, chat_id: &str) -> Result<ChatRecord> {
        let conn = open_ro(&self.db_path)?;
        load_chat(&conn, &self.workspace_id, chat_id)
    }

    pub fn save_chat(&self, record: &ChatRecord) -> Result<()> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| save_chat_tx(tx, &self.workspace_id, record))
    }

    pub fn delete_chat(&self, chat_id: &str) -> Result<()> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| {
            delete_chat_tx(tx, &self.workspace_id, chat_id)
        })
    }

    pub fn save_binding(&self, binding: &SessionBinding) -> Result<()> {
        self.require_writable()?;
        if binding.workspace_id != self.workspace_id {
            return Err(CodialError::conflict("会话绑定不能跨工作区写入"));
        }
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| save_binding_tx(tx, binding))
    }

    pub fn load_binding(&self, chat_id: &str) -> Result<Option<SessionBinding>> {
        let conn = open_ro(&self.db_path)?;
        load_binding(&conn, &self.workspace_id, chat_id)
    }

    /// Executes a prompt while enforcing workspace binding, account identity, and tool allowlist.
    /// Restoring an old chat NEVER bypasses authorization checks.
    pub async fn run_prompt(
        &self,
        req: PromptRequest,
        events: mpsc::UnboundedSender<RuntimeEvent>,
    ) -> Result<RuntimeSessionHandle> {
        if req.workspace_id != self.workspace_id {
            return Err(CodialError::conflict("请求的工作区与当前服务上下文不匹配"));
        }
        if let Some(binding) = self.load_binding(&req.chat_id)? {
            if binding.workspace_id != req.workspace_id {
                return Err(CodialError::conflict("历史会话绑定属于其他工作区"));
            }
            if binding.account_identity != req.account_identity {
                return Err(CodialError::conflict(
                    "当前登录账号与会话绑定不一致，请重新验证",
                ));
            }
        }
        let handle = self
            .runtime
            .open_session(&req.agent_id, &self.workspace_root.to_string_lossy())
            .await?;

        // Intercept tool calls to guarantee unauthorized tools are denied automatically.
        let allowed = req.allowed_tools.clone();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let runtime_clone = self.runtime.clone();
        let handle_clone = handle.clone();
        let forwarder = tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                if let RuntimeEvent::ToolCallRequest {
                    ref tool_call_id,
                    ref tool_name,
                    ..
                } = ev
                {
                    if !allowed.contains(tool_name) {
                        let _ = runtime_clone
                            .approve_tool(
                                &handle_clone,
                                tool_call_id,
                                ToolApprovalDecision::Deny {
                                    reason: format!("tool '{tool_name}' is not authorized"),
                                },
                            )
                            .await;
                    }
                }
                let _ = events.send(ev);
            }
        });

        let res = self.runtime.send_prompt(&handle, req, tx).await;
        let _ = forwarder.await;
        res?;
        Ok(handle)
    }

    pub async fn cancel(&self, handle: &RuntimeSessionHandle) -> Result<()> {
        self.runtime.cancel(handle).await
    }

    pub async fn close(&self, handle: &RuntimeSessionHandle) -> Result<()> {
        self.runtime.close_session(handle).await
    }
}
