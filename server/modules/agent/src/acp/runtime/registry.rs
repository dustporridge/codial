use super::*;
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
}
