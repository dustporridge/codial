use anyhow::{ensure, Context, Result};
use codial_infra::{
    acp_config::{presets, AcpAgentConfig, AcpRegistry},
    agent_install::{Package, PACKAGES},
};
use serde::Serialize;
use std::{env, path::PathBuf};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredAgent {
    id: &'static str,
    name: &'static str,
    status: &'static str,
    version: &'static str,
    executable_path: Option<PathBuf>,
    configured: bool,
    source: &'static str,
}

fn extra_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }
    if let Some(home) = env::home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".npm-global/bin"));
    }
    if let Some(appdata) = env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    dirs
}

fn find_executable_in(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let candidates: Vec<String> = if name.ends_with(".exe") || name.ends_with(".cmd") {
        vec![name.to_owned()]
    } else {
        vec![
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
            name.to_owned(),
        ]
    };
    #[cfg(not(windows))]
    let candidates: Vec<String> = vec![name.to_owned()];

    for dir in dirs {
        for cand in &candidates {
            if !dir.is_absolute() {
                continue;
            }
            let full = dir.join(cand);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if !full
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
                {
                    continue;
                }
            }
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

fn locate(p: &Package, dirs: &[PathBuf]) -> (Option<PathBuf>, &'static str) {
    if let Some(path) = find_executable_in(dirs, p.bin) {
        return (Some(path), "system");
    }
    let managed = p.managed().ok().filter(|p| p.is_file());
    (managed, if p.npm.is_some() { "npm" } else { "binary" })
}
pub fn discover_local_agents(reg: &AcpRegistry) -> Vec<DiscoveredAgent> {
    let dirs = extra_search_dirs();
    PACKAGES
        .iter()
        .map(|p| {
            let (path, source) = locate(p, &dirs);
            DiscoveredAgent {
                id: p.id,
                name: p.name,
                version: p.version,
                source,
                status: if path.is_some() { "ready" } else { "missing" },
                executable_path: path,
                configured: reg.agents.iter().any(|a| a.id == p.id),
            }
        })
        .collect()
}

pub fn prepare(id: &str, install: bool) -> Result<AcpAgentConfig> {
    let p = PACKAGES
        .iter()
        .find(|p| p.id == id)
        .context("不支持的 Agent")?;
    let mut config = presets()
        .into_iter()
        .find(|c| c.id == id)
        .context("无对应预设")?;
    let path = match locate(p, &extra_search_dirs()).0 {
        Some(path) => path,
        None => {
            ensure!(install, "未找到程序，请重新确认安装");
            p.install()?
        }
    };
    config.command = path.to_str().context("Agent 路径无法解析")?.into();
    Ok(config)
}

#[test]
fn rejects_unknown_install() {
    assert!(prepare("../other", true).is_err());
    assert!(find_executable_in(&[PathBuf::from(".")], "npm").is_none());
}
