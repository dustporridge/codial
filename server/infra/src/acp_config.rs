use crate::registry;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionPolicy {
    #[default]
    AskWrites,
    AutoCodial,
    AskAll,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgentConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub permission_policy: PermissionPolicy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpRegistry {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_id: Option<String>,
    #[serde(default)]
    pub agents: Vec<AcpAgentConfig>,
}

fn default_version() -> u32 {
    1
}

impl Default for AcpRegistry {
    fn default() -> Self {
        Self {
            version: 1,
            default_agent_id: None,
            agents: Vec::new(),
        }
    }
}

pub fn presets() -> Vec<AcpAgentConfig> {
    vec![
        AcpAgentConfig {
            id: "codex".into(),
            name: "Codex".into(),
            command: "codex-acp".into(),
            args: vec![],
            env: BTreeMap::new(),
            permission_policy: PermissionPolicy::AskWrites,
        },
        AcpAgentConfig {
            id: "claude-code".into(),
            name: "Claude Code".into(),
            command: "claude-code-acp".into(),
            args: vec![],
            env: BTreeMap::new(),
            permission_policy: PermissionPolicy::AskWrites,
        },
        AcpAgentConfig {
            id: "gemini".into(),
            name: "Gemini CLI".into(),
            command: "gemini".into(),
            args: vec!["--experimental-acp".into()],
            env: BTreeMap::new(),
            permission_policy: PermissionPolicy::AskWrites,
        },
        AcpAgentConfig {
            id: "opencode".into(),
            name: "OpenCode".into(),
            command: "opencode".into(),
            args: vec!["acp".into()],
            env: BTreeMap::new(),
            permission_policy: PermissionPolicy::AskWrites,
        },
    ]
}

fn read_at(path: &Path) -> Result<AcpRegistry> {
    if !path.try_exists()? {
        return Ok(AcpRegistry::default());
    }
    let reg: AcpRegistry = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(reg.version == 1, "ACP Agent 配置版本不兼容");
    Ok(reg)
}

fn save_at(path: &Path, reg: &AcpRegistry) -> Result<()> {
    let folder = path.parent().context("无效的 ACP 配置文件路径")?;
    fs::create_dir_all(folder)?;
    let mut tmp = NamedTempFile::new_in(folder)?;
    serde_json::to_writer_pretty(&mut tmp, reg)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

fn config_path() -> Result<std::path::PathBuf> {
    Ok(registry::home()?.join("acp-agents.json"))
}

pub fn load() -> Result<AcpRegistry> {
    read_at(&config_path()?)
}

pub fn upsert(mut agent: AcpAgentConfig) -> Result<AcpRegistry> {
    agent.id = agent.id.trim().to_owned();
    agent.name = agent.name.trim().to_owned();
    agent.command = agent.command.trim().to_owned();
    ensure!(!agent.id.is_empty(), "Agent ID 不能为空");
    ensure!(!agent.name.is_empty(), "Agent 名称不能为空");
    ensure!(!agent.command.is_empty(), "启动命令不能为空");
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    if let Some(existing) = reg.agents.iter_mut().find(|a| a.id == agent.id) {
        *existing = agent;
    } else {
        let id = agent.id.clone();
        reg.agents.push(agent);
        if reg.default_agent_id.is_none() {
            reg.default_agent_id = Some(id);
        }
    }
    save_at(&path, &reg)?;
    Ok(reg)
}

pub fn remove(id: &str) -> Result<AcpRegistry> {
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    let before = reg.agents.len();
    reg.agents.retain(|a| a.id != id);
    ensure!(reg.agents.len() != before, "未找到指定 ACP Agent");
    if reg.default_agent_id.as_deref() == Some(id) {
        reg.default_agent_id = reg.agents.first().map(|a| a.id.clone());
    }
    save_at(&path, &reg)?;
    Ok(reg)
}

pub fn set_default(id: &str) -> Result<AcpRegistry> {
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    ensure!(
        reg.agents.iter().any(|a| a.id == id),
        "未找到指定 ACP Agent"
    );
    reg.default_agent_id = Some(id.to_owned());
    save_at(&path, &reg)?;
    Ok(reg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_default_fallback_work() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("acp-agents.json");
        assert!(read_at(&path)?.agents.is_empty());

        let mut reg = AcpRegistry::default();
        let a = AcpAgentConfig {
            id: "codex".into(),
            name: "Codex".into(),
            command: "codex-acp".into(),
            args: vec!["--stdio".into()],
            env: BTreeMap::from([("FOO".into(), "bar".into())]),
            permission_policy: PermissionPolicy::AutoCodial,
        };
        reg.agents.push(a.clone());
        reg.default_agent_id = Some("codex".into());
        save_at(&path, &reg)?;

        let loaded = read_at(&path)?;
        assert_eq!(loaded, reg);
        assert!(presets().iter().any(|p| p.id == "codex"));
        Ok(())
    }
}
