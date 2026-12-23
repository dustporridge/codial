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

fn npm_command() -> Result<Command> {
    #[cfg(windows)]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let executable = find_npm(std::env::split_paths(&path))
            .context("Codial 服务端 PATH 中未找到 npm.exe、npm.cmd 或 npm.bat，请检查 Node.js 环境后重启服务端")?;
        Ok(Command::new(executable))
    }
    #[cfg(not(windows))]
    Ok(Command::new("npm"))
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
    // Redact URL userinfo / query strings and common token patterns.
    let redacted = trimmed
        .split_whitespace()
        .map(|tok| {
            if tok.starts_with("http://") || tok.starts_with("https://") {
                let no_query = tok.split('?').next().unwrap_or(tok);
                if let Some((scheme, rest)) = no_query.split_once("://") {
                    if let Some((_, host)) = rest.split_once('@') {
                        return format!("{scheme}://***@{host}");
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
            monitor.report("download", "下载程序", size, total);
        } else if npm {
            let n = lines.load(std::sync::atomic::Ordering::Relaxed);
            if n != previous {
                previous = n;
                monitor.report(
                    "install",
                    &format!("npm 正在处理依赖 · 已收到 {n} 条输出"),
                    0,
                    None,
                );
            }
        }
        if monitor.cancelled() || start.elapsed() > Duration::from_secs(240) {
            terminate(&mut child);
            ensure!(!monitor.cancelled(), "已取消");
            anyhow::bail!("安装超时")
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// Pinned binary metadata from https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json
fn apply_configured_proxy(cmd: &mut Command) {
    if let Ok(reg) = crate::managed::acp_config::load() {
        if let Some(proxy) = reg.proxy_url.as_deref().filter(|s| !s.is_empty()) {
            cmd.env("HTTP_PROXY", proxy)
                .env("HTTPS_PROXY", proxy)
                .env("http_proxy", proxy)
                .env("https_proxy", proxy);
        }
    }
}

fn install_agy(dir: &Path, monitor: &dyn Monitor, platforms: &serde_json::Value) -> Result<()> {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    };
    let spec = &platforms[format!("{}-{}", os, std::env::consts::ARCH)];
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
    monitor.report("download", "下载程序", 0, None);
    let mut curl = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    curl.args(["-q", "--fail", "--max-time", "220", "--output"])
        .arg(&archive)
        .arg("--dump-header")
        .arg(archive.with_extension("headers"))
        .arg(url);
    apply_configured_proxy(&mut curl);
    run(&mut curl, monitor, Some(&archive))?;
    monitor.report("verify", "校验 SHA-256", 0, None);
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
            return Ok(self.executable(&dest));
        }
        ensure!(
            !dest.exists(),
            "已安装目录不完整，请检查 {}",
            dest.display()
        );
        let stage = tempfile::tempdir_in(&base)?;
        if let Some(name) = self.npm {
            fs::write(stage.path().join("package.json"), r#"{"private":true}"#)?;
            monitor.report("install", &format!("npm 安装 {name}@{target}"), 0, None);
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
            let configured_registry = crate::managed::acp_config::load()
                .ok()
                .and_then(|r| r.npm_registry);
            match configured_registry.as_deref() {
                Some("system") => {}
                Some(url) => {
                    cmd.arg(format!("--registry={url}"));
                }
                None => {
                    cmd.arg("--registry=https://registry.npmjs.org");
                }
            }
            cmd.arg(format!("{name}@{target}"));
            apply_configured_proxy(&mut cmd);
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
        monitor.report("verify", "检查启动程序", 0, None);
        fs::write(
            stage.path().join(".codial-install"),
            format!("{}@{target}", self.id),
        )?;
        fs::rename(stage.path(), &dest)?;
        Ok(self.executable(&dest))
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
