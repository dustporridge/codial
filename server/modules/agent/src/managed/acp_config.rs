use crate::managed::registry;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionPolicy {
    #[default]
    AskAll,
    AskWrites,
    AutoCodial,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    Review,
    #[default]
    Auto,
    Turbo,
}

fn is_auto_mode(mode: &PermissionMode) -> bool {
    *mode == PermissionMode::Auto
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedSnapshot {
    pub verified_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_path: Option<String>,
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthScope {
    #[default]
    Shared,
    Isolated,
}

fn is_shared(scope: &AuthScope) -> bool {
    *scope == AuthScope::Shared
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_from: Vec<String>,
    #[serde(default)]
    pub permission_policy: PermissionPolicy,
    #[serde(default, skip_serializing_if = "is_shared")]
    pub auth_scope: AuthScope,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_verified: Option<VerifiedSnapshot>,
}

impl AcpAgentConfig {
    pub fn effective_package_id(&self) -> &str {
        self.package_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpRegistry {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npm_registry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "is_auto_mode")]
    pub permission_mode: PermissionMode,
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
            npm_registry: None,
            proxy_url: None,
            permission_mode: PermissionMode::Auto,
            agents: Vec::new(),
        }
    }
}

pub fn presets() -> Vec<AcpAgentConfig> {
    crate::managed::agent_install::PACKAGES
        .iter()
        .map(|p| AcpAgentConfig {
            id: p.id.into(),
            name: p.name.into(),
            command: p.bin.into(),
            args: p.args.iter().map(|s| s.to_string()).collect(),
            env: BTreeMap::new(),
            env_from: Vec::new(),
            permission_policy: PermissionPolicy::AskAll,
            auth_scope: AuthScope::Shared,
            enabled: true,
            package_id: Some(p.id.into()),
            runtime_path: None,
            last_verified: None,
        })
        .collect()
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

pub fn isolated_auth_dir(agent_id: &str) -> Result<std::path::PathBuf> {
    ensure!(
        !agent_id.is_empty()
            && agent_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
        "无效的 Agent ID"
    );
    Ok(registry::home()?.join("auth").join(agent_id))
}

pub fn clear_isolated_auth_dir(agent_id: &str) -> Result<()> {
    let dir = isolated_auth_dir(agent_id)?;
    if !dir.exists() {
        return Ok(());
    }
    let home = registry::home()?.canonicalize()?;
    let expected = home.join("auth").join(agent_id);
    ensure!(
        dir.canonicalize()? == expected,
        "无法确认隔离认证目录归属，已保留文件"
    );
    fs::remove_dir_all(&dir).context("清理独立登录目录失败")?;
    Ok(())
}

pub fn load() -> Result<AcpRegistry> {
    read_at(&config_path()?)
}

pub fn is_sensitive_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "AUTH",
        "CREDENTIAL",
        "COOKIE",
        "PRIVATE",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
}

fn validate_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn normalize_npm_registry(raw: Option<String>) -> Result<Option<String>> {
    let Some(url) = raw.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if url.eq_ignore_ascii_case("system") {
        return Ok(Some("system".to_owned()));
    }
    ensure!(
        (url.starts_with("https://") || url.starts_with("http://"))
            && !url.chars().any(|c| c.is_whitespace() || c.is_control()),
        "npm 镜像地址必须为有效的 http(s):// URL 或 system"
    );
    Ok(Some(url))
}

pub fn upsert(mut agent: AcpAgentConfig) -> Result<AcpRegistry> {
    agent.id = agent.id.trim().to_owned();
    agent.name = agent.name.trim().to_owned();
    agent.command = agent.command.trim().to_owned();
    agent.package_id = agent
        .package_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    agent.runtime_path = agent
        .runtime_path
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let mut env_from = Vec::new();
    for raw in agent.env_from {
        let name = raw.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        ensure!(
            validate_env_name(&name),
            "环境变量名「{name}」格式无效，仅允许字母、数字与下划线"
        );
        if !env_from.contains(&name) {
            env_from.push(name);
        }
    }
    agent.env_from = env_from;
    ensure!(!agent.id.is_empty(), "Agent ID 不能为空");
    ensure!(!agent.name.is_empty(), "Agent 名称不能为空");
    ensure!(!agent.command.is_empty(), "启动命令不能为空");
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    if let Some(existing) = reg.agents.iter_mut().find(|a| a.id == agent.id) {
        if agent.last_verified.is_none()
            && existing.command == agent.command
            && existing.args == agent.args
            && existing.runtime_path == agent.runtime_path
        {
            agent.last_verified = existing.last_verified.clone();
        }
        *existing = agent;
    } else {
        let id = agent.id.clone();
        let enabled = agent.enabled;
        reg.agents.push(agent);
        if reg.default_agent_id.is_none() && enabled {
            reg.default_agent_id = Some(id);
        }
    }
    save_at(&path, &reg)?;
    Ok(reg)
}

fn normalize_proxy_url(raw: Option<String>) -> Result<Option<String>> {
    let Some(url) = raw.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    ensure!(
        (url.starts_with("http://")
            || url.starts_with("https://")
            || url.starts_with("socks5://")
            || url.starts_with("socks5h://"))
            && !url.chars().any(|c| c.is_whitespace() || c.is_control()),
        "代理地址必须为有效的 http(s):// 或 socks5:// URL"
    );
    Ok(Some(url))
}

pub fn save_settings(
    npm_registry: Option<String>,
    proxy_url: Option<String>,
) -> Result<AcpRegistry> {
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    reg.npm_registry = normalize_npm_registry(npm_registry)?;
    reg.proxy_url = normalize_proxy_url(proxy_url)?;
    save_at(&path, &reg)?;
    Ok(reg)
}

pub fn save_permission_mode(mode: PermissionMode) -> Result<AcpRegistry> {
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    reg.permission_mode = mode;
    save_at(&path, &reg)?;
    Ok(reg)
}

pub fn record_verification(id: &str, snapshot: VerifiedSnapshot) -> Result<()> {
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    if let Some(agent) = reg.agents.iter_mut().find(|a| a.id == id) {
        agent.last_verified = Some(snapshot);
        save_at(&path, &reg)?;
    }
    Ok(())
}

fn retained_path(id: &str) -> Result<std::path::PathBuf> {
    isolated_auth_dir(id)?;
    Ok(registry::home()?
        .join("retained")
        .join(format!("{id}.json")))
}

pub fn retain_settings(cfg: &AcpAgentConfig) -> Result<()> {
    save_at(
        &retained_path(&cfg.id)?,
        &AcpRegistry {
            agents: vec![cfg.clone()],
            ..Default::default()
        },
    )
}

pub fn restore_settings(id: &str, command: &str) -> Result<()> {
    let path = retained_path(id)?;
    if let Some(mut cfg) = read_at(&path)?.agents.into_iter().find(|a| a.id == id) {
        cfg.command = command.into();
        cfg.last_verified = None;
        upsert(cfg)?;
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn clear_retained(id: &str) -> Result<()> {
    let path = retained_path(id)?;
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    clear_isolated_auth_dir(id)
}

pub fn remove(id: &str) -> Result<AcpRegistry> {
    let path = config_path()?;
    let mut reg = read_at(&path)?;
    let before = reg.agents.len();
    reg.agents.retain(|a| a.id != id);
    ensure!(reg.agents.len() != before, "未找到指定 ACP Agent");
    if reg.default_agent_id.as_deref() == Some(id) {
        reg.default_agent_id = reg
            .agents
            .iter()
            .find(|a| a.enabled)
            .or_else(|| reg.agents.first())
            .map(|a| a.id.clone());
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedAgentCapabilities {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_options: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_commands: Option<serde_json::Value>,
    #[serde(default)]
    pub updated_at: u64,
}

fn capabilities_cache_path() -> Result<std::path::PathBuf> {
    Ok(registry::home()?.join("acp-capabilities.json"))
}

pub fn load_capabilities_cache() -> BTreeMap<String, CachedAgentCapabilities> {
    let Ok(path) = capabilities_cache_path() else {
        return BTreeMap::new();
    };
    let Ok(bytes) = fs::read(&path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_agent_capabilities(
    agent_id: &str,
    config_options: Option<serde_json::Value>,
    modes: Option<serde_json::Value>,
) -> Result<()> {
    save_agent_capabilities_full(agent_id, config_options, modes, None)
}

pub fn save_agent_commands(agent_id: &str, available_commands: serde_json::Value) -> Result<()> {
    save_agent_capabilities_full(agent_id, None, None, Some(available_commands))
}

fn save_agent_capabilities_full(
    agent_id: &str,
    config_options: Option<serde_json::Value>,
    modes: Option<serde_json::Value>,
    available_commands: Option<serde_json::Value>,
) -> Result<()> {
    if config_options.is_none() && modes.is_none() && available_commands.is_none() {
        return Ok(());
    }
    let path = capabilities_cache_path()?;
    let mut map = load_capabilities_cache();
    let entry = map.entry(agent_id.to_owned()).or_default();
    if let Some(opts) = config_options {
        entry.config_options = Some(opts);
    }
    if let Some(m) = modes {
        entry.modes = Some(m);
    }
    if let Some(cmds) = available_commands {
        entry.available_commands = Some(cmds);
    }
    entry.updated_at = crate::managed::acp_chats::now_millis();
    write_cache(&path, &map)
}

pub fn clear_cached_agent(id: &str) -> Result<()> {
    let mut map = load_capabilities_cache();
    if map.remove(id).is_some() {
        write_cache(&capabilities_cache_path()?, &map)?;
    }
    Ok(())
}

fn write_cache(path: &Path, map: &BTreeMap<String, CachedAgentCapabilities>) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = NamedTempFile::new_in(path.parent().context("无效的缓存路径")?)?;
    serde_json::to_writer_pretty(&mut tmp, &map)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&path).map_err(|e| e.error)?;
    Ok(())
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
            env_from: vec!["OPENAI_API_KEY".into()],
            permission_policy: PermissionPolicy::AutoCodial,
            auth_scope: AuthScope::Isolated,
            enabled: true,
            package_id: Some("codex".into()),
            runtime_path: Some("/usr/local/bin/codex".into()),
            last_verified: Some(VerifiedSnapshot {
                verified_at: 1700000000000,
                agent_version: Some("2.16.0".into()),
                runtime_source: Some("explicit".into()),
                runtime_version: Some("0.177.4".into()),
                runtime_path: Some("/usr/local/bin/codex".into()),
            }),
        };
        reg.agents.push(a.clone());
        reg.default_agent_id = Some("codex".into());
        reg.npm_registry = Some("https://registry.npmmirror.com".into());
        reg.proxy_url = Some("http://127.0.0.1:7890".into());
        save_at(&path, &reg)?;

        let loaded = read_at(&path)?;
        assert_eq!(loaded, reg);
        assert!(presets().iter().any(|p| p.id == "codex"));
        assert!(is_sensitive_env_key("OPENAI_API_KEY"));
        assert!(is_sensitive_env_key("github_token"));
        assert!(!is_sensitive_env_key("HTTP_PROXY"));
        assert!(!is_sensitive_env_key("RUST_LOG"));
        assert_eq!(
            normalize_npm_registry(Some("system".into()))?,
            Some("system".into())
        );
        assert!(normalize_npm_registry(Some("ftp://bad".into())).is_err());
        assert_eq!(
            normalize_proxy_url(Some("http://127.0.0.1:7890".into()))?,
            Some("http://127.0.0.1:7890".into())
        );
        assert!(normalize_proxy_url(Some("invalid://proxy".into())).is_err());
        Ok(())
    }

    #[test]
    fn deserializes_legacy_v1_config_without_new_fields() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("acp-agents.json");
        fs::write(
            &path,
            r#"{
              "version": 1,
              "defaultAgentId": "gemini",
              "agents": [{
                "id": "gemini",
                "name": "Gemini CLI",
                "command": "gemini",
                "args": ["--acp"],
                "env": {},
                "permissionPolicy": "ask-all"
              }]
            }"#,
        )?;
        let loaded = read_at(&path)?;
        assert_eq!(loaded.agents.len(), 1);
        assert!(loaded.agents[0].enabled);
        assert_eq!(loaded.agents[0].effective_package_id(), "gemini");
        assert!(loaded.agents[0].env_from.is_empty());
        assert!(loaded.npm_registry.is_none());
        Ok(())
    }
}
