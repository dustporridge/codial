use crate::registry;
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn run(cmd: &mut Command) -> Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("无法启动 {}", cmd.get_program().to_string_lossy()))?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "{} 执行失败 ({status})，请检查网络、版本和运行环境",
                cmd.get_program().to_string_lossy()
            );
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(240) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("安装超时")
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// Pinned binary metadata from https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json
fn install_agy(dir: &Path) -> Result<()> {
    let platforms: serde_json::Value = serde_json::from_str(include_str!("antigravity.json"))?;
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    };
    let spec = &platforms[format!("{}-{}", os, std::env::consts::ARCH)];
    let url = spec["archive"]
        .as_str()
        .context("当前平台没有 Antigravity 安装包")?;
    let archive = dir.join("download");
    run(
        Command::new(if cfg!(windows) { "curl.exe" } else { "curl" })
            .args(["-q", "--fail", "--max-time", "220", "--output"])
            .arg(&archive)
            .arg(url),
    )?;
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
        run(Command::new("tar")
            .current_dir(dir)
            .args(["-xzf", "download"]))?;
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
    fn executable(&self, dir: &Path) -> PathBuf {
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
    fn root(&self) -> Result<PathBuf> {
        Ok(registry::home()?.join("agents").join(self.id))
    }
    pub fn managed(&self) -> Result<PathBuf> {
        Ok(self.executable(&self.root()?.join(self.version)))
    }
    pub fn install(&self) -> Result<PathBuf> {
        let base = self.root()?;
        fs::create_dir_all(&base)?;
        let dest = base.join(self.version);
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
            run(Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
                .current_dir(stage.path())
                .args([
                    "install",
                    "--prefix",
                    ".",
                    "--no-audit",
                    "--no-fund",
                    "--no-save",
                    "--registry=https://registry.npmjs.org",
                ])
                .arg(format!("{name}@{}", self.version)))?;
        } else {
            install_agy(stage.path())?;
        }
        ensure!(
            self.executable(stage.path()).is_file(),
            "安装包缺少启动程序 {}",
            self.bin
        );
        fs::rename(stage.path(), &dest)?;
        Ok(self.executable(&dest))
    }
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
