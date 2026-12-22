//! Cache public registry metadata only. Commands and package names come from our allowlist.
use crate::managed::{
    agent_install::{Package, PACKAGES},
    registry,
};
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for part in &mut v {
        let raw = parts.next()?;
        *part = raw.parse().ok()?;
        if part.to_string() != raw {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
}

fn cache_path() -> Result<PathBuf> {
    Ok(registry::home()?.join("acp-registry-v1.json"))
}

pub fn cached() -> Option<Value> {
    let path = cache_path().ok()?;
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub fn refresh(force: bool) -> Result<()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_path()?;
    if !force
        && path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(86400))
        && cached().is_some_and(|v| v["agents"].is_array())
    {
        return Ok(());
    }
    let out = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" })
        .args([
            "-q",
            "--fail",
            "--silent",
            "--max-time",
            "15",
            "--max-filesize",
            "4194304",
            URL,
        ])
        .output()?;
    ensure!(
        out.status.success(),
        "无法访问 ACP 官方注册表，保留原有版本和缓存"
    );
    let data: Value = serde_json::from_slice(&out.stdout)?;
    ensure!(
        data["agents"].is_array() && PACKAGES.iter().any(|p| p.release(&data).is_some()),
        "注册表缺少兼容的发行信息"
    );
    let parent = path.parent().context("注册表路径无效")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut tmp, &out.stdout)?;
    tmp.persist(path)?;
    Ok(())
}

impl Package {
    pub fn release<'a>(&self, registry: &'a Value) -> Option<&'a Value> {
        registry["agents"].as_array()?.iter().find(|a| {
            let Some(v) = a["version"].as_str().filter(|s| version(s).is_some()) else {
                return false;
            };
            match self.id {
                "antigravity" => a["id"] == "antigravity-acp",
                "opencode" => a["id"] == "opencode-v2",
                _ => self
                    .npm
                    .is_some_and(|pkg| a["distribution"]["npx"]["package"] == format!("{pkg}@{v}")),
            }
        })
    }
    pub fn installed(&self) -> Vec<String> {
        let Ok(root) = self.root() else { return vec![] };
        let Ok(dirs) = fs::read_dir(root) else {
            return vec![];
        };
        let mut versions: Vec<_> = dirs
            .flatten()
            .filter(|d| d.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|d| {
                let s = d.file_name().into_string().ok()?;
                version(&s)?;
                self.executable(&d.path()).is_file().then_some(s)
            })
            .collect();
        versions.sort_by_key(|s| std::cmp::Reverse(version(s)));
        versions
    }
    pub fn managed_version(&self, path: &Path) -> Option<String> {
        let root = self.root().ok()?;
        let s = path.strip_prefix(&root).ok()?.iter().next()?.to_str()?;
        version(s)?;
        (path == self.executable(&root.join(s))).then(|| s.to_owned())
    }
    pub fn newest<'a>(&'a self, catalog: Option<&'a Value>) -> &'a str {
        catalog
            .and_then(|c| self.release(c))
            .and_then(|a| a["version"].as_str())
            .filter(|v| version(v) > version(self.version))
            .unwrap_or(self.version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_order_and_pinned_package_identity() {
        assert!(version("1.12.0") > version("1.9.0"));
        for bad in ["../bin", "1.2.3-beta", "1.01.4", "1.2.3.4", "+1.2.3"] {
            assert!(version(bad).is_none())
        }
        let p = PACKAGES.iter().find(|p| p.id == "codex").unwrap();
        let mut data = serde_json::json!({"agents":[{"version":"99.0.0","distribution":{"npx":{"package":"other@99.0.0"}}}]});
        assert_eq!(p.newest(Some(&data)), p.version);
        data["agents"][0]["distribution"]["npx"]["package"] =
            serde_json::json!("@agentclientprotocol/codex-acp@99.0.0");
        assert_eq!(p.newest(Some(&data)), "99.0.0");
    }
}
