use crate::managed::registry;
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    sync::Mutex,
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Catalog {
    pub revision: u64,
    pub servers: Vec<Server>,
    pub skills: Vec<Skill>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub name: String,
    pub enabled: bool,
    pub agents: Vec<String>,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    /// Names of variables inherited from the host, never values.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub name: String,
    pub enabled: bool,
    pub agents: Vec<String>,
    pub content: String,
}
pub fn applies(agents: &[String], id: &str) -> bool {
    agents.is_empty() || agents.iter().any(|a| a == id)
}
pub fn load() -> Result<Catalog> {
    let file = registry::home()?.join("capabilities.json");
    if !file.try_exists()? {
        return Ok(Catalog::default());
    }
    let config: Catalog = serde_json::from_slice(&fs::read(file)?)?;
    config.validate()?;
    Ok(config)
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
impl Catalog {
    fn validate(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for server in &self.servers {
            ensure!(
                valid_name(&server.name)
                    && !server.name.eq_ignore_ascii_case("codial")
                    && seen.insert(server.name.to_ascii_lowercase()),
                "MCP 名称无效、重复或已保留"
            );
            ensure!(
                !server.command.trim().is_empty() && !server.command.contains(['\n', '\r', '\0']),
                "请填写 MCP 命令或 URL"
            );
            ensure!(
                server.transport == "stdio"
                    || server.transport == "http"
                        && server.command.starts_with("http")
                        && (server.command.starts_with("https://")
                            || server.command.starts_with("http://"))
                        && !server.command.contains(['@', '#', '?']),
                "HTTP MCP 请使用不含凭据和查询字符串的 HTTP(S) 地址"
            );
            for (k, v) in &server.env {
                ensure!(valid_name(k) && valid_name(v), "环境变量请填写变量名");
            }
        }
        seen.clear();
        for skill in &self.skills {
            ensure!(
                valid_name(&skill.name) && seen.insert(skill.name.to_ascii_lowercase()),
                "技能名称应唯一，仅使用英文、数字、短横线或下划线"
            );
            ensure!(
                !skill.content.trim().is_empty() && skill.content.len() <= 131072,
                "技能说明不能为空或超过 128 KiB"
            );
        }
        Ok(())
    }
    pub fn save(mut self) -> Result<Self> {
        static WRITE: Mutex<()> = Mutex::new(());
        let _lock = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        self.validate()?;
        ensure!(
            load()?.revision == self.revision,
            "配置已被修改，请刷新后再保存"
        );
        self.revision += 1;
        let dir = registry::home()?;
        fs::create_dir_all(&dir)?;
        let file = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer_pretty(&file, &self)?;
        file.persist(dir.join("capabilities.json"))?;
        Ok(self)
    }
    pub fn resolve(mut self, id: &str) -> Self {
        self.servers.retain(|s| s.enabled && applies(&s.agents, id));
        self.skills.retain(|s| s.enabled && applies(&s.agents, id));
        self
    }
}
#[test]
fn scoped_skills_and_disabled_entries() {
    let mut c = Catalog::default();
    for (name, enabled) in [("demo", true), ("hidden", false)] {
        c.skills.push(Skill {
            name: name.into(),
            enabled,
            agents: vec!["a".into()],
            content: "guide".into(),
        });
    }
    assert!(c.validate().is_ok());
    assert_eq!(c.clone().resolve("a").skills.len(), 1);
    assert!(c.resolve("b").skills.is_empty());
}
