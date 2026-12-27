use crate::managed::registry;
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub trait Monitor: Sync {
    fn report(&self, stage: &str, message: &str, bytes: u64, total: Option<u64>);
    fn report_percent(
        &self,
        stage: &str,
        message: &str,
        bytes: u64,
        total: Option<u64>,
        _percent: Option<u8>,
    ) {
        self.report(stage, message, bytes, total);
    }
    fn cancelled(&self) -> bool;
}
impl Monitor for () {
    fn report(&self, _: &str, _: &str, _: u64, _: Option<u64>) {}
    fn cancelled(&self) -> bool {
        false
    }
}
fn terminate(child: &mut std::process::Child) {
    #[cfg(windows)]
    let _ = Command::new("taskkill.exe")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .output();
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-TERM", "--", &format!("-{}", child.id())])
        .output();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(windows)]
fn find_npm(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    // Resolve before changing to the staging directory. NVM may provide only npm.exe.
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            ["npm.exe", "npm.cmd", "npm.bat"]
                .iter()
                .map(|name| dir.join(name))
                .find(|path| path.is_file())
        })
}

#[cfg(not(windows))]
fn find_npm_unix(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("npm"))
        .find(|path| {
            path.is_file()
                && path
                    .metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        })
}

pub fn npm_available() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(not(windows))]
    {
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        find_npm_unix(dirs).is_some()
    }
    #[cfg(windows)]
    {
        find_npm(std::env::split_paths(&path)).is_some()
    }
}

fn npm_command() -> Result<Command> {
    #[cfg(windows)]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let executable = find_npm(std::env::split_paths(&path))
            .context("未检测到 Node.js / npm，请先安装 Node.js（推荐 v20+）后点击刷新或重启 Codial")?;
        Ok(Command::new(executable))
    }
    #[cfg(not(windows))]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        let executable = find_npm_unix(dirs)
            .context("未检测到 Node.js / npm，请先安装 Node.js（推荐 v20+）后点击刷新或重启 Codial")?;
        Ok(Command::new(executable))
    }
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ch.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out
}

fn sanitize_stderr_line(raw: &str) -> Option<String> {
    let cleaned = strip_ansi(raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Redact URL userinfo (authority part before first '/') / query strings and common token patterns.
    let redacted = trimmed
        .split_whitespace()
        .map(|tok| {
            if tok.starts_with("http://") || tok.starts_with("https://") {
                let no_query = tok.split('?').next().unwrap_or(tok);
                if let Some((scheme, rest)) = no_query.split_once("://") {
                    let (authority, path) = match rest.find('/') {
                        Some(idx) => (&rest[..idx], &rest[idx..]),
                        None => (rest, ""),
                    };
                    if let Some((_, host)) = authority.split_once('@') {
                        return format!("{scheme}://***@{host}{path}");
                    }
                }
                return no_query.to_owned();
            }
            if tok.starts_with("sk-")
                || tok.starts_with("ghp_")
                || tok.starts_with("AIza")
                || tok.len() > 28 && tok.contains("token=")
            {
                return "***".to_owned();
            }
            tok.to_owned()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut short: String = redacted.chars().take(180).collect();
    if redacted.chars().count() > 180 {
        short.push('…');
    }
    Some(short)
}

fn run(cmd: &mut Command, monitor: &dyn Monitor, archive: Option<&Path>) -> Result<()> {
    ensure!(!monitor.cancelled(), "已取消");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let npm = Path::new(cmd.get_program())
        .file_stem()
        .is_some_and(|s| s == "npm");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("无法启动 {}", cmd.get_program().to_string_lossy()))?;
    let stderr = child.stderr.take().unwrap();
    let lines = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = lines.clone();
    let fetch_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fetch_writer = fetch_hits.clone();
    let tarball_hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tarball_writer = tarball_hits.clone();
    let tail = std::sync::Arc::new(std::sync::Mutex::new(
        std::collections::VecDeque::<String>::with_capacity(6),
    ));
    let tail_writer = tail.clone();
    // Keep remote credentials and package-controlled terminal escapes out of the event stream,
    // while retaining a sanitized tail for failure diagnostics.
    std::thread::spawn(move || {
        use std::io::BufRead;
        let mut input = std::io::BufReader::new(stderr);
        let mut buf = Vec::new();
        while let Ok(n) = input.read_until(b'\n', &mut buf) {
            if n == 0 {
                break;
            }
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Some(line) = sanitize_stderr_line(&String::from_utf8_lossy(&buf)) {
                let lc = line.to_ascii_lowercase();
                if lc.contains(".tgz") || lc.contains("http cache") {
                    tarball_writer.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                } else if lc.contains("http fetch") {
                    fetch_writer.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                if let Ok(mut q) = tail_writer.lock() {
                    if q.len() >= 6 {
                        q.pop_front();
                    }
                    q.push_back(line);
                }
            }
            buf.clear();
        }
    });
    let start = Instant::now();
    let mut previous = 0;
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let summary = tail
                    .lock()
                    .ok()
                    .map(|q| q.iter().cloned().collect::<Vec<_>>().join(" | "))
                    .unwrap_or_default();
                if summary.is_empty() {
                    anyhow::bail!(
                        "{} 执行失败 ({status})，请检查网络、版本和运行环境",
                        cmd.get_program().to_string_lossy()
                    );
                } else {
                    anyhow::bail!(
                        "{} 执行失败 ({status})：{summary}",
                        cmd.get_program().to_string_lossy()
                    );
                }
            }
            return Ok(());
        }
        if let Some(path) = archive {
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);
            let total = fs::read_to_string(path.with_extension("headers"))
                .ok()
                .and_then(|h| {
                    h.lines().rev().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.eq_ignore_ascii_case("content-length") {
                            v.trim().parse().ok()
                        } else {
                            None
                        }
                    })
                });
            let pct = total.filter(|&t| t > 0).map(|t| {
                let ratio = (size as f64 / t as f64).clamp(0.0, 1.0);
                (5.0 + ratio * 75.0).round() as u8
            });
            monitor.report_percent("download", "下载程序", size, total, pct);
        } else if npm {
            let n = lines.load(std::sync::atomic::Ordering::Relaxed);
            if n != previous {
                previous = n;
                let fetches = fetch_hits.load(std::sync::atomic::Ordering::Relaxed);
                let tarballs = tarball_hits.load(std::sync::atomic::Ordering::Relaxed);
                let pct: u8 = if tarballs > 0 {
                    (55 + (tarballs * 4).min(30)) as u8
                } else if fetches > 0 {
                    (15 + (fetches * 2).min(38)) as u8
                } else {
                    (12 + n.min(8)) as u8
                };
                let latest = tail
                    .lock()
                    .ok()
                    .and_then(|q| q.back().cloned())
                    .unwrap_or_default();
                let msg = if latest.is_empty() {
                    format!("npm 正在处理依赖 · 已收到 {n} 条输出")
                } else {
                    format!("npm({n}): {latest}")
                };
                monitor.report_percent("install", &msg, 0, None, Some(pct));
            }
        }
        let max_elapsed = if archive.is_some() {
            Duration::from_secs(1800)
        } else {
            Duration::from_secs(300)
        };
        if monitor.cancelled() || start.elapsed() > max_elapsed {
            terminate(&mut child);
            ensure!(!monitor.cancelled(), "已取消");
            anyhow::bail!("安装超时")
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let picked = if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        let mut socks_val = None;
        for part in trimmed.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim().to_ascii_lowercase();
                let v = v.trim();
                if v.is_empty() {
                    continue;
                }
                match k.as_str() {
                    "https" => https_val = Some(v.to_owned()),
                    "http" => http_val = Some(v.to_owned()),
                    "socks" => socks_val = Some(format!("socks5://{v}")),
                    _ => {}
                }
            }
        }
        https_val.or(http_val).or(socks_val)?
    } else {
        trimmed.to_owned()
    };
    if picked.contains("://") {
        Some(picked)
    } else {
        Some(format!("http://{picked}"))
    }
}

#[cfg(windows)]
fn detect_windows_system_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let enable_out = Command::new("reg.exe")
        .args(["query", key, "/v", "ProxyEnable"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !enable_out.status.success() {
        return None;
    }
    let enable_str = String::from_utf8_lossy(&enable_out.stdout);
    let enabled = enable_str.lines().any(|line| {
        line.contains("ProxyEnable") && (line.contains("0x1") || line.trim().ends_with(" 1"))
    });
    if !enabled {
        return None;
    }
    let server_out = Command::new("reg.exe")
        .args(["query", key, "/v", "ProxyServer"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !server_out.status.success() {
        return None;
    }
    let server_str = String::from_utf8_lossy(&server_out.stdout);
    let raw = server_str.lines().find_map(|line| {
        if !line.contains("ProxyServer") {
            return None;
        }
        line.split("REG_SZ").nth(1).map(str::trim)
    })?;
    parse_windows_proxy_server(raw)
}

fn has_env_proxy() -> bool {
    ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"]
        .iter()
        .any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
}

fn resolve_effective_proxy() -> (Option<String>, &'static str) {
    if let Ok(reg) = crate::managed::acp_config::load() {
        if let Some(proxy) = reg.proxy_url.filter(|s| !s.is_empty()) {
            return (Some(proxy), "已启用配置代理");
        }
    }
    if has_env_proxy() {
        return (None, "已继承环境代理");
    }
    #[cfg(windows)]
    if let Some(proxy) = detect_windows_system_proxy() {
        return (Some(proxy), "已继承系统代理");
    }
    (None, "跟随系统网络")
}

// Pinned binary metadata from https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json
fn apply_configured_proxy(cmd: &mut Command) -> &'static str {
    let (proxy, label) = resolve_effective_proxy();
    if let Some(proxy) = proxy {
        cmd.env("HTTP_PROXY", &proxy)
            .env("HTTPS_PROXY", &proxy)
            .env("http_proxy", &proxy)
            .env("https_proxy", &proxy);
    }
    label
}

fn install_agy(dir: &Path, monitor: &dyn Monitor, platforms: &serde_json::Value) -> Result<()> {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    };
    let platform_key = format!("{}-{}", os, std::env::consts::ARCH);
    let spec = &platforms[&platform_key];
    let url = spec["archive"]
        .as_str()
        .context("当前平台没有 Antigravity 安装包")?;
    ensure!(
        url.starts_with("https://storage.googleapis.com/antigravity-public/antigravity-cli/")
            && !url.contains("..")
            && !url.contains(['%', '?', '#', '{', '[', '\\'])
            && spec["sha256"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        "安装包来源或摘要不符合要求"
    );
    let archive = dir.join("download");
    let mut curl = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    curl.args([
        "-q",
        "-sS",
        "--fail",
        "--connect-timeout",
        "30",
        "--speed-limit",
        "1024",
        "--speed-time",
        "60",
        "--output",
    ])
    .arg(&archive)
    .arg("--dump-header")
    .arg(archive.with_extension("headers"))
    .arg(url);
    let proxy_label = apply_configured_proxy(&mut curl);
    monitor.report_percent(
        "download",
        &format!("开始下载 Antigravity ({platform_key} · {proxy_label})"),
        0,
        None,
        Some(5),
    );
    run(&mut curl, monitor, Some(&archive))?;
    let downloaded_bytes = archive.metadata().map(|m| m.len()).unwrap_or(0);
    monitor.report_percent(
        "verify",
        &format!("下载完成 ({downloaded_bytes} bytes)，校验 SHA-256"),
        downloaded_bytes,
        Some(downloaded_bytes),
        Some(85),
    );
    fs::remove_file(archive.with_extension("headers"))?;
    let digest = if cfg!(windows) {
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-FileHash -LiteralPath $env:CODIAL_DOWNLOAD -Algorithm SHA256).Hash",
            ])
            .env("CODIAL_DOWNLOAD", &archive)
            .output()?
    } else if cfg!(target_os = "macos") {
        Command::new("shasum")
            .args(["-a", "256"])
            .arg(&archive)
            .output()?
    } else {
        Command::new("sha256sum").arg(&archive).output()?
    };
    let hash = String::from_utf8(digest.stdout)?;
    ensure!(
        digest.status.success()
            && hash
                .split_whitespace()
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case(spec["sha256"].as_str().unwrap_or(""))),
        "Antigravity 文件校验失败"
    );
    monitor.report_percent(
        "verify",
        "SHA-256 校验通过，正在解压并落盘",
        downloaded_bytes,
        Some(downloaded_bytes),
        Some(92),
    );
    if cfg!(windows) {
        fs::rename(archive, dir.join("agy.exe"))?;
    } else {
        run(
            Command::new("tar")
                .current_dir(dir)
                .args(["-xzf", "download"]),
            monitor,
            None,
        )?;
        fs::rename(dir.join("antigravity"), dir.join("agy"))?;
        fs::remove_file(archive)?;
    }
    Ok(())
}

pub struct Package {
    pub id: &'static str,
    pub name: &'static str,
    pub bin: &'static str,
    pub npm: Option<&'static str>,
    pub version: &'static str,
    pub args: &'static [&'static str],
}

macro_rules! package {
    ($id:literal,$name:literal,$bin:literal,$npm:expr,$version:literal,$($arg:literal),*) => {
        Package{id:$id,name:$name,bin:$bin,npm:$npm,version:$version,args:&[$($arg),*]}
    }
}

pub static PACKAGES: &[Package] = &[
    package!(
        "antigravity",
        "Antigravity",
        "agy",
        None,
        "1.5.29",
        "acp",
        "--process-per-session"
    ),
    package!(
        "codex",
        "Codex",
        "codex-acp",
        Some("@agentclientprotocol/codex-acp"),
        "2.16.0",
    ),
    package!(
        "claude-code",
        "Claude Code",
        "claude-agent-acp",
        Some("@agentclientprotocol/claude-agent-acp"),
        "0.118.0",
    ),
    package!(
        "gemini",
        "Gemini CLI",
        "gemini",
        Some("@google/gemini-cli"),
        "0.74.0",
        "--acp"
    ),
    package!(
        "opencode",
        "OpenCode",
        "opencode",
        Some("@opencode/cli"),
        "2.5.1",
        "acp"
    ),
    package!(
        "copilot",
        "GitHub Copilot",
        "copilot",
        Some("@github/copilot"),
        "1.0.128",
        "--acp"
    ),
    package!(
        "qwen",
        "Qwen Code",
        "qwen",
        Some("@qwen-code/qwen-code"),
        "0.30.3",
        "--acp",
        "--experimental-skills"
    ),
    package!(
        "codebuddy",
        "CodeBuddy Code",
        "codebuddy",
        Some("@tencent-ai/codebuddy-code"),
        "2.191.3",
        "--acp"
    ),
    package!(
        "kimi",
        "Kimi Code",
        "kimi",
        Some("@moonshot-ai/kimi-code"),
        "2.10.1",
        "acp"
    ),
    package!(
        "minimax",
        "MiniMax Code",
        "code-acp",
        Some("@minimax-ai/code-acp"),
        "0.8.8",
        "acp"
    ),
    package!(
        "qoder",
        "Qoder",
        "qodercli",
        Some("@qoder-ai/qodercli"),
        "1.1.114",
        "--acp"
    ),
];

impl Package {
    pub(crate) fn executable(&self, dir: &Path) -> PathBuf {
        if self.npm.is_some() {
            dir.join("node_modules/.bin").join(format!(
                "{}{}",
                self.bin,
                if cfg!(windows) { ".cmd" } else { "" }
            ))
        } else {
            dir.join(format!("{}{}", self.bin, std::env::consts::EXE_SUFFIX))
        }
    }
    pub(crate) fn root(&self) -> Result<PathBuf> {
        Ok(registry::home()?.join("agents").join(self.id))
    }
    pub fn version_dir(&self, v: &str) -> Result<PathBuf> {
        ensure!(
            crate::managed::agent_versions::version(v).is_some(),
            "版本无效"
        );
        Ok(self.root()?.join(v))
    }
    pub fn installed_path(&self, v: &str) -> Result<PathBuf> {
        Ok(self.executable(&self.version_dir(v)?))
    }

    pub fn uninstall_version(&self, v: &str) -> Result<()> {
        let exe = self.installed_path(v)?;
        let root = self.root()?;
        let dir = root.join(v);
        let home = registry::home()?.canonicalize()?;
        let expected = home.join("agents").join(self.id).join(v);
        ensure!(
            dir.canonicalize()? == expected
                && exe.is_file()
                && exe.canonicalize()?.starts_with(&expected),
            "无法确认托管程序路径"
        );
        for path in [
            dir.as_path(),
            root.as_path(),
            root.parent().context("目录无效")?,
        ] {
            ensure!(!path.symlink_metadata()?.is_symlink(), "不支持卸载链接目录");
        }
        ensure!(
            fs::read_to_string(dir.join(".codial-install"))
                .is_ok_and(|s| s == format!("{}@{v}", self.id))
                || (self.npm.is_some()
                    && fs::read_to_string(dir.join("package.json"))
                        .is_ok_and(|s| s == r#"{"private":true}"#))
                || (self.npm.is_none() && fs::read_dir(&dir)?.count() == 1),
            "无法确认目录归属，已保留文件"
        );
        fs::remove_dir_all(&dir).context("卸载失败，请先关闭正在使用该版本的程序")?;
        Ok(())
    }

    pub fn managed(&self) -> Result<PathBuf> {
        Ok(self.executable(&self.root()?.join(self.version)))
    }
    pub fn install(&self, monitor: &dyn Monitor) -> Result<PathBuf> {
        self.install_version(self.version, monitor)
    }
    pub fn install_version(&self, target: &str, monitor: &dyn Monitor) -> Result<PathBuf> {
        use crate::managed::agent_versions::{cached, version};
        ensure!(version(target).is_some(), "版本无效");
        let base = self.root()?;
        fs::create_dir_all(&base)?;
        let dest = base.join(target);
        let registry = cached();
        ensure!(
            target == self.version
                || self.installed().iter().any(|v| v == target)
                || target == self.newest(registry.as_ref()),
            "请重新检查可用版本"
        );
        if self.executable(&dest).is_file() {
            let exe = self.executable(&dest);
            monitor.report(
                "install",
                &format!("检测到已安装版本 {}@{}，直接复用 ({})", self.id, target, exe.display()),
                0,
                None,
            );
            return Ok(exe);
        }
        ensure!(
            !dest.exists(),
            "已安装目录不完整，请检查 {}",
            dest.display()
        );
        monitor.report_percent(
            "install",
            &format!("准备安装 {}@{} → {}", self.id, target, dest.display()),
            0,
            None,
            Some(10),
        );
        let stage = tempfile::tempdir_in(&base)?;
        if let Some(name) = self.npm {
            fs::write(stage.path().join("package.json"), r#"{"private":true}"#)?;
            let mut cmd = npm_command()?;
            cmd.current_dir(stage.path()).args([
                "install",
                "--global=false",
                "--prefix",
                ".",
                "--no-audit",
                "--no-fund",
                "--loglevel=http",
                "--no-save",
            ]);
            let cfg = crate::managed::acp_config::load().ok();
            let configured_registry = cfg.as_ref().and_then(|r| r.npm_registry.as_deref());
            let registry_label = match configured_registry {
                Some("system") | None => "跟随本机 npm 配置".to_string(),
                Some(url) => {
                    cmd.arg(format!("--registry={url}"));
                    url.to_string()
                }
            };
            cmd.arg(format!("{name}@{target}"));
            let proxy_label = apply_configured_proxy(&mut cmd);
            monitor.report_percent(
                "install",
                &format!("npm 安装 {name}@{target}（{registry_label} · {proxy_label}）"),
                0,
                None,
                Some(12),
            );
            run(&mut cmd, monitor, None)?;
        } else {
            let data = if target == self.version {
                serde_json::from_str(include_str!("antigravity.json"))?
            } else {
                registry
                    .as_ref()
                    .and_then(|r| self.release(r))
                    .context("无有效的版本信息")?["distribution"]["binary"]
                    .clone()
            };
            install_agy(stage.path(), monitor, &data)?;
        }
        ensure!(
            self.executable(stage.path()).is_file(),
            "安装包缺少启动程序 {}",
            self.bin
        );
        ensure!(!monitor.cancelled(), "已取消");
        monitor.report_percent(
            "verify",
            &format!("校验启动程序 {} 并写入安装标记", self.bin),
            0,
            None,
            Some(92),
        );
        fs::write(
            stage.path().join(".codial-install"),
            format!("{}@{target}", self.id),
        )?;
        fs::rename(stage.path(), &dest)?;
        let exe = self.executable(&dest);
        monitor.report_percent(
            "verify",
            &format!("安装落盘完成：{}", exe.display()),
            0,
            None,
            Some(98),
        );
        Ok(exe)
    }
}

#[cfg(windows)]
#[test]
fn npm_resolution_respects_path_order_and_windows_shims() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("node with spaces");
    fs::create_dir(&first).unwrap();
    let dirs = [first.clone(), root.path().to_owned()];
    assert!(find_npm(dirs.clone()).is_none());
    fs::write(root.path().join("npm.exe"), []).unwrap();
    assert_eq!(find_npm(dirs.clone()), Some(root.path().join("npm.exe")));
    fs::write(first.join("npm.cmd"), []).unwrap();
    assert_eq!(find_npm(dirs.clone()), Some(first.join("npm.cmd")));
    fs::write(first.join("npm.exe"), []).unwrap();
    assert_eq!(find_npm(dirs), Some(first.join("npm.exe")));
}

#[cfg(windows)]
#[test]
#[ignore = "requires npm on the host"]
fn host_npm_runs_in_staging_directory() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = npm_command().unwrap();
    let output = cmd
        .current_dir(dir.path())
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    println!(
        "{:?} {}",
        cmd.get_program(),
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn catalog_is_unique_and_pinned() {
    let mut ids = std::collections::HashSet::new();
    for p in PACKAGES {
        assert!(ids.insert(p.id));
        assert!(p.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        assert_eq!(
            p.version
                .split('.')
                .filter(|x| x.parse::<u32>().is_ok())
                .count(),
            3
        );
    }
    let platforms: serde_json::Value =
        serde_json::from_str(include_str!("antigravity.json")).unwrap();
    for spec in platforms.as_object().unwrap().values() {
        assert!(spec["archive"]
            .as_str()
            .unwrap()
            .starts_with("https://storage.googleapis.com/antigravity-public/"));
        assert_eq!(spec["sha256"].as_str().unwrap().len(), 64);
    }
}
