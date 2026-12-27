use super::*;
impl AcpManager {
    pub async fn management(&self, root: &Path, selected: Option<&str>) -> Result<Value> {
        let mut chats = chat_sync::overview(root, selected)?;
        let registry = acp_config::load()?;
        let agents:Vec<_>=registry.agents.iter().map(|cfg| serde_json::json!({"id":cfg.id,"name":cfg.name,"enabled":cfg.enabled,"cli":cfg!(windows)&&cfg.enabled&&matches!(cfg.effective_package_id(),"gemini"|"codex"|"claude-code")})).collect();
        let sessions = self.sessions.read().await;
        for chat in &mut chats {
            let id = chat["id"].as_str().unwrap().to_owned();
            let mut children = chat["children"]
                .take()
                .as_array()
                .cloned()
                .unwrap_or_default();
            for child in &mut children {
                child["running"] = "closed".into();
            }
            for live in sessions.values().filter(|s| {
                !s.is_closed() && s.workspace_root == root && s.chat_id().as_deref() == Some(&id)
            }) {
                let index=children.iter().position(|c|c["agentId"]==live.agent_id).unwrap_or_else(||{
                    children.push(serde_json::json!({"agentId":live.agent_id,"synced":0,"revision":chat["revision"]}));children.len()-1
                });
                let c = &mut children[index];
                c["running"] = if live.is_busy() { "busy" } else { "connected" }.into();
                c["liveId"] = live.native_session_id.clone().into();
                if c["nativeId"].is_null() {
                    c["nativeId"] = live.native_session_id.clone().into();
                    c["cwd"] = live.cwd.display().to_string().into();
                }
                if c["nativeId"] != live.native_session_id
                    || !live.continuity.load(Ordering::Acquire)
                {
                    c["rebuild"] = true.into();
                }
            }
            for c in &mut children {
                let latest =
                    chat["records"].as_array().unwrap().iter().find(|v| {
                        v["agentId"] == c["agentId"] && v["revision"] == chat["revision"]
                    });
                let synced = c["synced"].as_u64().unwrap_or_default();
                let total = chat["messageCount"].as_u64().unwrap_or_default();
                c["status"] = if chat["syncing"] == c["agentId"] {
                    "syncing"
                } else if latest.is_some_and(|l| l["status"] == "failed") && synced < total {
                    "failed"
                } else if c["rebuild"] == true
                    || c["revision"] != chat["revision"]
                    || synced > total
                {
                    "rebuild"
                } else if synced == total {
                    "synced"
                } else {
                    "pending"
                }
                .into();
            }
            chat["children"] = children.into();
            if selected != Some(&id) {
                chat["records"] = Value::Null;
            }
        }
        Ok(serde_json::json!({"agents":agents,"chats":chats}))
    }
}
