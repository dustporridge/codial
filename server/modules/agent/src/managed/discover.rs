use crate::managed::{
    acp_config::{presets, AcpAgentConfig, AcpRegistry},
    agent_install::{Package, PACKAGES},
};
use anyhow::{Context, Result};
use serde::Serialize;
use std::{env, path::PathBuf};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredAgent {
    pub id: &'static str,
    name: &'static str,
    description: &'static str,
    status: &'static str,
    version: &'static str,
    pub executable_path: Option<PathBuf>,
    configured: bool,
    upgrade_available: bool,
    active_version: Option<String>,
    latest_version: String,
    installed_at: Option<u64>,
    adapter: bool,
    managed: bool,
    source: &'static str,
    local_cli: bool,
    desktop_detected: bool,
    reusable_auth_detected: bool,
    auth_mode: Option<&'static str>,
    auth_warning: Option<&'static str>,
    auth_hint: &'static str,
}

fn package_description(id: &str) -> &'static str {
    match id {
        "antigravity" => "Google Antigravity 原生 ACP Agent",
        "codex" => "OpenAI Codex 官方 ACP 适配器",
        "claude-code" => "Anthropic Claude Code 官方 ACP 适配器",
        "gemini" => "Google Gemini CLI 原生 ACP Agent",
        "opencode" => "OpenCode 开源编程 Agent（原生 ACP）",
        "copilot" => "GitHub Copilot CLI（原生 ACP）",
        "qwen" => "通义千问 Qwen Code CLI（原生 ACP）",
        "codebuddy" => "腾讯 CodeBuddy Code CLI（原生 ACP）",
        "kimi" => "月之暗面 Kimi Code CLI（原生 ACP）",
        "minimax" => "MiniMax Code ACP Agent",
        "qoder" => "Qoder CLI 原生 ACP Agent",
        _ => "ACP 兼容编程 Agent",
    }
}

fn installed_timestamp(p: &Package, active_version: Option<&str>) -> Option<u64> {
    let version = active_version?;
    let dir = p.version_dir(version).ok()?;
    let marker = dir.join(".codial-install");
    let meta = std::fs::metadata(&marker)
        .or_else(|_| std::fs::metadata(&dir))
        .ok()?;
    let modified = meta.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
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
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        dirs.push(local.join("Programs/Antigravity/bin"));
        dirs.push(local.join("Programs/Antigravity CLI/bin"));
    }
    #[cfg(unix)]
    {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        dirs.extend(crate::managed::agent_install::unix_node_manager_dirs());
    }
    if let Some(active_node) = codial_shared::node_runtime::resolve_node_bin_dir() {
        dirs.push(active_node);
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

// Only migrate the historical built-in preset. Preserve custom flags and wrappers.
pub fn legacy_codex(cfg: &AcpAgentConfig) -> bool {
    cfg.id == "codex"
        && matches!(cfg.command.as_str(), "npx" | "npx.cmd" | "npx.exe")
        && matches!(cfg.args.as_slice(),[yes,pkg] if (yes=="-y"||yes=="--yes") && pkg=="@zed-industries/codex-acp")
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub source: &'static str,
    pub warning: Option<String>,
    #[serde(skip)]
    pub variable: Option<&'static str>,
}
fn parse_version(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|w| w.trim_start_matches('v'))
        .find(|w| crate::managed::agent_versions::version(w).is_some())
        .map(String::from)
}
async fn runtime_version(path: &std::path::Path) -> Option<String> {
    let mut cmd = tokio::process::Command::new(path);
    cmd.arg("--version")
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null());
    let out = tokio::time::timeout(std::time::Duration::from_secs(4), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_version(&String::from_utf8_lossy(&out.stdout))
}
pub async fn runtime(cfg: &AcpAgentConfig) -> Runtime {
    let mut rt = Runtime {
        path: None,
        version: None,
        source: "agent",
        warning: None,
        variable: None,
    };
    let pkg_id = cfg.effective_package_id();
    let Some(p) = PACKAGES.iter().find(|p| p.id == pkg_id) else {
        return rt;
    };
    let managed = p.managed_version(std::path::Path::new(&cfg.command));
    let (key, bin) = match p.id {
        "codex" => (
            "CODEX_PATH",
            if cfg!(windows) { "codex.exe" } else { "codex" },
        ),
        "claude-code" => ("CLAUDE_CODE_EXECUTABLE", "claude"),
        _ => {
            rt.path = Some(PathBuf::from(&cfg.command));
            rt.version = managed;
            return rt;
        }
    };
    let explicit = cfg
        .runtime_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| cfg.env.get(key).map(PathBuf::from))
        .or_else(|| env::var_os(key).map(PathBuf::from));
    if managed.is_none() && explicit.is_none() {
        return rt;
    }
    let path = explicit
        .clone()
        .or_else(|| find_executable_in(&extra_search_dirs(), bin));
    rt.source = "bundled";
    if let Some(path) = path {
        let v = runtime_version(&path).await;
        if explicit.is_none() && !compatible(p.id, v.as_deref()) {
            rt.warning = Some(format!(
                "未复用 {}（{}），将使用适配器自带运行时",
                path.display(),
                v.as_deref().unwrap_or("版本未知")
            ));
            return rt;
        }
        rt.source = if explicit.is_some() {
            "explicit"
        } else {
            "system"
        };
        rt.variable = Some(key);
        rt.path = Some(path);
        rt.version = v;
    }
    rt
}
fn compatible(id: &str, v: Option<&str>) -> bool {
    use crate::managed::agent_versions::version;
    let Some(number) = v.and_then(version) else {
        return false;
    };
    id != "claude-code" || number >= [2, 1, 327]
}

pub fn upgrade_codex(
    old: &AcpAgentConfig,
    monitor: &dyn crate::managed::agent_install::Monitor,
) -> Result<AcpAgentConfig> {
    anyhow::ensure!(legacy_codex(old), "仅支持升级原内置 Codex 配置");
    let package = PACKAGES
        .iter()
        .find(|p| p.id == "codex")
        .context("缺少 Codex 安装信息")?;
    let mut cfg = old.clone();
    cfg.command = package
        .install(monitor)?
        .to_str()
        .context("无效的适配器路径")?
        .to_owned();
    cfg.args.clear();
    Ok(cfg)
}

fn desktop_detected(id: &str) -> bool {
    let app = match id {
        "codex" => "Codex",
        "claude-code" => "Claude",
        "antigravity" => "Antigravity",
        _ => return false,
    };
    #[cfg(target_os = "macos")]
    if PathBuf::from("/Applications")
        .join(format!("{app}.app"))
        .is_dir()
    {
        return true;
    }
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .is_some_and(|root| {
            [root.join("Programs").join(app), root.join(app)]
                .iter()
                .any(|dir| dir.join(format!("{app}.exe")).is_file())
        })
}

fn locate(p: &Package, dirs: &[PathBuf]) -> (Option<PathBuf>, &'static str) {
    let managed = p.installed().first().and_then(|v| p.installed_path(v).ok());
    if managed.is_none() && !matches!(p.id, "codex" | "claude-code") {
        if let Some(path) = find_executable_in(dirs, p.bin) {
            return (Some(path), "system");
        }
    }
    (managed, if p.npm.is_some() { "npm" } else { "binary" })
}
pub fn discover_local_agents(reg: &AcpRegistry) -> Vec<DiscoveredAgent> {
    let dirs = extra_search_dirs();
    let catalog = crate::managed::agent_versions::cached();
    PACKAGES
        .iter()
        .map(|p| {
            let (path, source) = locate(p, &dirs);
            let saved = reg.agents.iter().find(|a| a.id == p.id);
            let adapter = matches!(p.id, "codex" | "claude-code");
            let path = saved.map(|a| PathBuf::from(&a.command)).or(path);
            let active_version = path.as_deref().and_then(|path| p.managed_version(path));
            let managed = active_version.is_some();
            let source = if managed {
                if p.npm.is_some() {
                    "npm"
                } else {
                    "binary"
                }
            } else if saved.is_some() {
                "system"
            } else {
                source
            };
            let desktop = desktop_detected(p.id);
            let local_cli = find_executable_in(
                &dirs,
                match p.id {
                    "codex" => "codex",
                    "claude-code" => "claude",
                    _ => p.bin,
                },
            )
            .is_some();
            let installed_at = installed_timestamp(p, active_version.as_deref());
            let auth = super::auth::inspect(p.id, local_cli, desktop);
            DiscoveredAgent {
                id: p.id,
                name: p.name,
                description: package_description(p.id),
                version: p.version,
                source,
                desktop_detected: desktop,
                local_cli,
                reusable_auth_detected: auth.reusable,
                auth_mode: auth.mode,
                auth_warning: if path.is_some() { auth.warning } else { None },
                auth_hint: super::auth::hint(p.id),
                status: if path.is_some() { "ready" } else { "missing" },
                executable_path: path,
                configured: saved.is_some(),
                upgrade_available: saved.is_some_and(legacy_codex)
                    || active_version.as_deref().is_some_and(|v| {
                        super::agent_versions::version(p.newest(catalog.as_ref()))
                            > super::agent_versions::version(v)
                    }),
                active_version,
                managed,
                adapter,
                installed_at,
                latest_version: p.newest(catalog.as_ref()).to_owned(),
            }
        })
        .collect()
}

pub fn prepare(id: &str, install: bool) -> Result<AcpAgentConfig> {
    prepare_with(id, install, &())
}
pub fn prepare_with(
    id: &str,
    install: bool,
    monitor: &dyn crate::managed::agent_install::Monitor,
) -> Result<AcpAgentConfig> {
    let p = PACKAGES
        .iter()
        .find(|p| p.id == id)
        .context("不支持的 Agent")?;
    let mut config = presets()
        .into_iter()
        .find(|c| c.id == id)
        .context("无对应预设")?;
    let path = if install {
        p.install(monitor)?
    } else {
        match locate(p, &extra_search_dirs()).0 {
            Some(path) => path,
            None => {
                anyhow::bail!("未找到程序，请重新确认安装");
            }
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

#[test]
fn only_upgrade_unmodified_legacy_preset() {
    let mut cfg = presets().into_iter().find(|p| p.id == "codex").unwrap();
    cfg.command = "npx".into();
    cfg.args = vec!["-y".into(), "@zed-industries/codex-acp".into()];
    assert!(legacy_codex(&cfg));
    cfg.args.push("--custom".into());
    assert!(!legacy_codex(&cfg));
    cfg.args.pop();
    cfg.command = "other".into();
    assert!(!legacy_codex(&cfg));
}
#[test]
fn check_cli_compatibility() {
    assert_eq!(
        parse_version("codex-cli 0.177.4").as_deref(),
        Some("0.177.4")
    );
    assert!(compatible("claude-code", Some("2.1.327")));
    assert!(!compatible("claude-code", Some("2.1.99")));
    assert!(!compatible("claude-code", None));
}
