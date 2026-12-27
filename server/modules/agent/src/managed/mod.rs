pub mod acp_chats;
pub mod acp_config;
pub mod agent_install;
pub mod agent_versions;
pub mod auth;
pub mod capabilities;
pub mod chat_sync;
pub mod context;
pub mod discover;
pub mod mcp_probe;

pub mod registry {
    use anyhow::{Context, Result};
    use std::path::PathBuf;

    pub fn home() -> Result<PathBuf> {
        match std::env::var_os("CODIAL_HOME").filter(|s| !s.is_empty()) {
            Some(p) => Ok(std::path::absolute(p)?),
            None => Ok(std::env::home_dir()
                .context("未找到用户主目录")?
                .join(".codial")),
        }
    }
}

pub mod turns;
