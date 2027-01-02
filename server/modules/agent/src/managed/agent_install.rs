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

#[cfg(windows)]
fn expand_win_env_vars(raw: &str) -> String {
    let mut out = raw.to_owned();
    for key in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
        "SystemRoot",
        "NVM_SYMLINK",
        "NVM_HOME",
    ] {
        if let Ok(val) = std::env::var(key) {
            let pattern = format!("%{key}%");
            if out.to_ascii_lowercase().contains(&pattern.to_ascii_lowercase()) {
                let lower_pat = pattern.to_ascii_lowercase();
                let mut rebuilt = String::with_capacity(out.len());
                let mut rest = out.as_str();
                while let Some(idx) = rest.to_ascii_lowercase().find(&lower_pat) {
                    rebuilt.push_str(&rest[..idx]);
                    rebuilt.push_str(&val);
                    rest = &rest[idx + lower_pat.len()..];
                }
                rebuilt.push_str(rest);
                out = rebuilt;
            }
        }
    }
    out
}

#[cfg(windows)]
fn read_win_registry_path(key: &str) -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(output) = Command::new("reg.exe")
        .args(["query", key, "/v", "Path"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let Some(val) = text.lines().find_map(|line| {
        if !line.to_ascii_lowercase().contains("path") {
            return None;
        }
        line.split("REG_EXPAND_SZ")
            .nth(1)
            .or_else(|| line.split("REG_SZ").nth(1))
            .map(str::trim)
    }) else {
        return Vec::new();
    };
    let expanded = expand_win_env_vars(val);
    std::env::split_paths(&expanded).collect()
}

#[cfg(not(windows))]
fn parse_semver_dir_name(name: &str) -> Option<(u64, u64, u64)> {
    let trimmed = name.strip_prefix('v').unwrap_or(name);
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

#[cfg(not(windows))]
fn resolve_nvm_alias(nvm_dir: &Path, alias: &str, depth: usize) -> Option<String> {
    if depth == 0 {
        return None;
    }
    let trimmed = alias.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("N/A") {
        return None;
    }
    // Check explicit alias file first (e.g. `default`, `lts/*`, `lts/lithium`).
    let alias_file = nvm_dir.join("alias").join(trimmed);
    if alias_file.is_file() {
        if let Ok(raw) = fs::read_to_string(&alias_file) {
            let next = raw.trim();
            if !next.is_empty() && next != trimmed {
                return resolve_nvm_alias(nvm_dir, next, depth - 1)
                    .or_else(|| Some(next.to_owned()));
            }
        }
    }
    Some(trimmed.to_owned())
}

#[cfg(not(windows))]
fn nvm_version_matches(version_dir_name: &str, target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() || matches!(target, "node" | "stable" | "lts/*") {
        return true;
    }
    let norm_ver = version_dir_name.strip_prefix('v').unwrap_or(version_dir_name);
    let norm_target = target.strip_prefix('v').unwrap_or(target);
    norm_ver == norm_target
        || norm_ver
            .strip_prefix(norm_target)
            .is_some_and(|rest| rest.starts_with('.'))
}

#[cfg(not(windows))]
pub(crate) fn collect_nvm_bin_dirs(nvm_dir: &Path) -> Vec<PathBuf> {
    let versions_root = nvm_dir.join("versions").join("node");
    let Ok(entries) = fs::read_dir(&versions_root) else {
        return Vec::new();
    };
    let mut versions: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let bin = entry.path().join("bin");
            bin.is_dir().then_some((name, bin))
        })
        .collect();
    versions.sort_by(|(a, _), (b, _)| {
        let sa = parse_semver_dir_name(a);
        let sb = parse_semver_dir_name(b);
        sb.cmp(&sa).then_with(|| b.cmp(a))
    });

    let mut ordered = Vec::with_capacity(versions.len());
    if let Some(default_target) = resolve_nvm_alias(nvm_dir, "default", 8) {
        if let Some(idx) = versions
            .iter()
            .position(|(name, _)| nvm_version_matches(name, &default_target))
        {
            ordered.push(versions.remove(idx).1);
        }
    }
    ordered.extend(versions.into_iter().map(|(_, bin)| bin));
    ordered
}

#[cfg(not(windows))]
pub(crate) fn unix_node_manager_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(nvm_bin) = std::env::var("NVM_BIN") {
        if !nvm_bin.trim().is_empty() {
            dirs.push(PathBuf::from(nvm_bin));
        }
    }
    if let Some(home) = std::env::home_dir() {
        let nvm_dir = std::env::var_os("NVM_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".nvm"));
        dirs.extend(collect_nvm_bin_dirs(&nvm_dir));
        #[cfg(target_os = "macos")]
        dirs.push(home.join("Library/Application Support/fnm/aliases/default/bin"));
        dirs.push(home.join(".local/share/fnm/aliases/default/bin"));
        dirs.push(home.join(".fnm/aliases/default/bin"));
        dirs.push(home.join(".volta/bin"));
        dirs.push(home.join(".local/share/mise/shims"));
        dirs.push(home.join(".asdf/shims"));
        dirs.push(home.join(".nodenv/shims"));
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".npm-global/bin"));
    }
    dirs
}

#[cfg(not(windows))]
fn extract_marked_path(stdout: &str) -> Vec<PathBuf> {
    const MARKER: &str = "__CODIAL_PATH__";
    let Some(start) = stdout.find(MARKER) else {
        return Vec::new();
    };
    let rest = &stdout[start + MARKER.len()..];
    let Some(end) = rest.find(MARKER) else {
        return Vec::new();
    };
    let raw = rest[..end].trim();
    if raw.is_empty() {
        return Vec::new();
    }
    std::env::split_paths(raw).collect()
}

#[cfg(not(windows))]
fn probe_unix_login_shell_path() -> Vec<PathBuf> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/bin/zsh".to_owned()
            } else {
                "/bin/sh".to_owned()
            }
        });
    let Ok(mut child) = Command::new(&shell)
        .args([
            "-lic",
            "printf '__CODIAL_PATH__%s__CODIAL_PATH__' \"$PATH\"",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let Ok(output) = child.wait_with_output() else {
                    return Vec::new();
                };
                return extract_marked_path(&String::from_utf8_lossy(&output.stdout));
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
}

fn npm_search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    #[cfg(windows)]
    {
        // Reload fresh user & system PATH from registry so newly installed Node.js
        // is detected immediately on Refresh without restarting Codial.
        dirs.extend(read_win_registry_path(r"HKCU\Environment"));
        dirs.extend(read_win_registry_path(
            r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ));
        if let Ok(pf) = std::env::var("ProgramFiles") {
            dirs.push(PathBuf::from(&pf).join("nodejs"));
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            dirs.push(PathBuf::from(&pf86).join("nodejs"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&local).join("Programs").join("nodejs"));
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(&appdata).join("npm"));
        }
        if let Ok(nvm) = std::env::var("NVM_SYMLINK") {
            dirs.push(PathBuf::from(nvm));
        }
        if let Ok(home) = std::env::var("USERPROFILE") {
            dirs.push(PathBuf::from(&home).join(".volta").join("bin"));
            dirs.push(PathBuf::from(&home).join("scoop").join("shims"));
        }
    }
    #[cfg(not(windows))]
    {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        dirs.extend(unix_node_manager_dirs());
    }
    dirs
}

fn find_npm_in_dir(dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        find_npm(std::iter::once(dir.to_path_buf()))
    }
    #[cfg(not(windows))]
    {
        find_npm_unix(std::iter::once(dir.to_path_buf()))
    }
}

fn find_npm_executable() -> Option<PathBuf> {
    use codial_shared::node_runtime::{get_node_mode, managed_node_bin_dir, NodeMode};
    match get_node_mode() {
        NodeMode::Managed => managed_node_bin_dir().and_then(|dir| find_npm_in_dir(&dir)),
        NodeMode::System => {
            let dirs = npm_search_dirs();
            #[cfg(windows)]
            {
                find_npm(dirs)
            }
            #[cfg(not(windows))]
            {
                find_npm_unix(dirs).or_else(|| find_npm_unix(probe_unix_login_shell_path()))
            }
        }
    }
}

/// Builds a fresh `PATH` value that prepends dynamically discovered Node.js / npm
/// directories (e.g. nvm, fnm, Homebrew, or fresh Windows registry PATH) so child
/// processes such as npm-installed ACP agents can resolve `node` even when Codial
/// was launched from macOS Finder (`Codial.app`) or before Node.js was installed.
pub fn enriched_path_env() -> Option<std::ffi::OsString> {
    let mut combined: Vec<PathBuf> = Vec::new();
    let mut push_unique = |dir: PathBuf| {
        if dir.is_absolute() && !combined.iter().any(|existing| existing == &dir) {
            combined.push(dir);
        }
    };
    if let Some(parent) = find_npm_executable().and_then(|p| p.parent().map(Path::to_path_buf)) {
        push_unique(parent);
    }
    if let Some(existing) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&existing) {
            push_unique(dir);
        }
    }
    #[cfg(not(windows))]
    {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(PathBuf::from)
            .chain(unix_node_manager_dirs())
        {
            if dir.is_dir() {
                push_unique(dir);
            }
        }
    }
    std::env::join_paths(combined).ok()
}

/// Resolves a bare executable name (such as `"node"` or `"npx"`) against
/// [`enriched_path_env`] so spawning works even when the current process `PATH`
/// has not loaded nvm/fnm/Homebrew (e.g. macOS `.app` or non-interactive shells).
pub fn resolve_program_in_enriched_path(program: &str) -> PathBuf {
    let raw = Path::new(program);
    if raw.components().count() > 1 || raw.is_absolute() {
        return raw.to_path_buf();
    }
    if let Some(path_env) = enriched_path_env() {
        for dir in std::env::split_paths(&path_env) {
            #[cfg(windows)]
            let candidates = [
                program.to_owned(),
                format!("{program}.exe"),
                format!("{program}.cmd"),
                format!("{program}.bat"),
            ];
            #[cfg(not(windows))]
            let candidates = [program.to_owned()];

            for cand in candidates {
                let candidate = dir.join(cand);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    raw.to_path_buf()
}

pub fn npm_available() -> bool {
    find_npm_executable().is_some()
}

fn build_npm_command(executable: PathBuf) -> Command {
    let mut cmd = Command::new(&executable);
    // Prepend npm's parent dir to child PATH so `npm.cmd` / `npm` can locate `node`
    // even when Node.js was installed after the Codial server started or is Codial-managed.
    if let Some(parent) = executable.parent() {
        let mut combined = vec![parent.to_path_buf()];
        if let Some(existing) = std::env::var_os("PATH") {
            combined.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(combined) {
            cmd.env("PATH", joined);
        }
    }
    cmd
}

fn npm_command() -> Result<Command> {
    use codial_shared::node_runtime::{get_node_mode, managed_node_version, NodeMode};
    let executable = find_npm_executable().with_context(|| match get_node_mode() {
        NodeMode::System => {
            "未检测到系统 Node.js / npm：请前往「Agent 设置 → Node.js 运行环境」切换为「Codial 自托管 Node」并下载，或自行安装本机 Node.js（推荐 v22.15+）后点刷新。".to_owned()
        }
        NodeMode::Managed => {
            format!(
                "已选择 Codial 自托管 Node.js，但尚未下载：请先在「Agent 设置 → Node.js 运行环境」中点击「下载托管 Node ({})」。",
                managed_node_version()
            )
        }
    })?;
    Ok(build_npm_command(executable))
}

/// Explicitly downloads and installs Codial-managed Node.js LTS into `<CODIAL_HOME>/runtime/node/<ver>/`.
pub fn install_managed_node(monitor: &dyn Monitor) -> Result<PathBuf> {
    if let Some(dir) = codial_shared::node_runtime::managed_node_bin_dir() {
        if let Some(npm) = find_npm_in_dir(&dir) {
            return Ok(npm);
        }
    }

    static NODE_DOWNLOAD_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> =
        std::sync::OnceLock::new();
    let _guard = NODE_DOWNLOAD_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .map_err(|_| anyhow::anyhow!("托管 Node.js 下载锁异常"))?;

    if let Some(dir) = codial_shared::node_runtime::managed_node_bin_dir() {
        if let Some(npm) = find_npm_in_dir(&dir) {
            return Ok(npm);
        }
    }

    let version = codial_shared::node_runtime::managed_node_version();
    let archive_name = codial_shared::node_runtime::platform_archive_name(&version)
        .map_err(|e| anyhow::anyhow!(e))?;
    let target_root = codial_shared::node_runtime::managed_node_root()
        .context("无法确定 Codial 托管运行时目录")?;
    let runtime_parent = target_root
        .parent()
        .context("无效的托管 Node.js 目录")?
        .to_path_buf();
    let downloads_dir = runtime_parent.join(".downloads");
    fs::create_dir_all(&downloads_dir)?;

    let mirrors = codial_shared::node_runtime::mirror_base_urls(&version);
    let mut last_err: Option<anyhow::Error> = None;

    for (idx, base_url) in mirrors.iter().enumerate() {
        ensure!(!monitor.cancelled(), "已取消");
        let source_label = if base_url.contains("npmmirror.com") {
            "npmmirror 镜像"
        } else {
            "Node.js 官方源"
        };
        monitor.report_percent(
            "download",
            &format!("未检测到本机 Node.js，正在获取托管运行环境 {version} 校验信息（{source_label}）…"),
            0,
            None,
            Some(2),
        );

        let shasums_url = format!("{base_url}/SHASUMS256.txt");
        let mut sha_cmd = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
        sha_cmd.args([
            "-q",
            "-sS",
            "--fail",
            "-L",
            "--connect-timeout",
            "15",
            "--max-time",
            "30",
            &shasums_url,
        ]);
        apply_configured_proxy(&mut sha_cmd);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            sha_cmd.creation_flags(0x0800_0000);
        }
        let sha_output = match sha_cmd.output() {
            Ok(out) if out.status.success() => out,
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                last_err = Some(anyhow::anyhow!("获取 SHASUMS256.txt 失败（{source_label}）: {err}"));
                continue;
            }
            Err(e) => {
                last_err = Some(anyhow::anyhow!("调用 curl 获取 SHASUMS256.txt 失败: {e}"));
                continue;
            }
        };
        let shasums_text = String::from_utf8_lossy(&sha_output.stdout);
        let Some(expected_sha) =
            codial_shared::node_runtime::parse_shasums256(&shasums_text, &archive_name)
        else {
            last_err = Some(anyhow::anyhow!(
                "SHASUMS256.txt 中未找到 {archive_name} 的校验值（{source_label}）"
            ));
            continue;
        };

        let part_path = downloads_dir.join(format!("{archive_name}.part"));
        let headers_path = downloads_dir.join(format!("{archive_name}.headers"));
        let existing = part_path.metadata().map(|m| m.len()).unwrap_or(0);
        let archive_url = format!("{base_url}/{archive_name}");

        let mut curl = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
        curl.args([
            "-q",
            "-sS",
            "--fail",
            "-L",
            "--connect-timeout",
            "20",
            "--retry",
            "2",
            "--retry-delay",
            "1",
        ]);
        if existing > 0 {
            curl.args(["-C", "-"]);
        }
        curl.arg("--output")
            .arg(&part_path)
            .arg("--dump-header")
            .arg(&headers_path)
            .arg(&archive_url);
        let proxy_label = apply_configured_proxy(&mut curl);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            curl.creation_flags(0x0800_0000);
        }
        monitor.report_percent(
            "download",
            &format!("正在下载托管 Node.js {version}（{source_label} · {proxy_label}）…"),
            existing,
            None,
            Some(5),
        );
        if let Err(err) = run(&mut curl, monitor, Some((&part_path, &headers_path, existing))) {
            if monitor.cancelled() {
                return Err(err);
            }
            if existing > 0 {
                let _ = fs::remove_file(&part_path);
            }
            let _ = fs::remove_file(&headers_path);
            last_err = Some(err);
            continue;
        }

        monitor.report_percent(
            "verify",
            &format!("校验托管 Node.js {version} 完整性…"),
            0,
            None,
            Some(82),
        );
        match verify_file_sha256(&part_path, &expected_sha) {
            Ok(true) => {}
            Ok(false) => {
                let _ = fs::remove_file(&part_path);
                let _ = fs::remove_file(&headers_path);
                last_err = Some(anyhow::anyhow!(
                    "托管 Node.js {version} 校验和不匹配（{source_label}）"
                ));
                continue;
            }
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        }

        monitor.report_percent(
            "extract",
            &format!("正在解压托管 Node.js {version}…"),
            0,
            None,
            Some(88),
        );
        let stage = tempfile::tempdir_in(&runtime_parent)?;
        let mut tar = Command::new(if cfg!(windows) { "tar.exe" } else { "tar" });
        if cfg!(windows) {
            tar.args(["-xf"]);
        } else {
            tar.args(["-xzf"]);
        }
        tar.arg(&part_path)
            .arg("-C")
            .arg(stage.path())
            .args(["--strip-components=1"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            tar.creation_flags(0x0800_0000);
        }
        let tar_out = tar.output().context("无法调用 tar 解压托管 Node.js")?;
        if !tar_out.status.success() {
            let err_msg = String::from_utf8_lossy(&tar_out.stderr).trim().to_owned();
            last_err = Some(anyhow::anyhow!("解压托管 Node.js 失败：{err_msg}"));
            if idx + 1 < mirrors.len() {
                continue;
            }
            break;
        }

        #[cfg(windows)]
        let staged_node = stage.path().join("node.exe");
        #[cfg(not(windows))]
        let staged_node = stage.path().join("bin").join("node");

        let mut check = Command::new(&staged_node);
        check.arg("--version");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            check.creation_flags(0x0800_0000);
        }
        let check_out = check.output().context("托管 Node.js 自检失败")?;
        ensure!(
            check_out.status.success(),
            "托管 Node.js 自检退出异常：{}",
            String::from_utf8_lossy(&check_out.stderr).trim()
        );

        if target_root.exists() {
            let _ = fs::remove_dir_all(&target_root);
        }
        let kept = stage.keep();
        fs::rename(&kept, &target_root).with_context(|| {
            format!(
                "无法将托管 Node.js 落盘到 {}",
                target_root.display()
            )
        })?;
        let _ = fs::remove_file(&part_path);
        let _ = fs::remove_file(&headers_path);

        monitor.report_percent(
            "installed",
            &format!("Codial 托管 Node.js {version} 已就绪"),
            0,
            None,
            Some(100),
        );
        let bin_dir = codial_shared::node_runtime::managed_node_bin_dir()
            .context("托管 Node.js 已解压但未找到 node 可执行文件")?;
        return find_npm_in_dir(&bin_dir)
            .context("托管 Node.js 已解压但未找到 npm 可执行文件");
    }

    Err(last_err.unwrap_or_else(|| {
        anyhow::anyhow!("下载托管 Node.js {version} 失败，请检查网络连接或代理设置")
    }))
}

/// Removes the downloaded Codial-managed Node.js directory.
pub fn uninstall_managed_node() -> Result<()> {
    let Some(target_root) = codial_shared::node_runtime::managed_node_root() else {
        return Ok(());
    };
    if target_root.exists() {
        fs::remove_dir_all(&target_root).with_context(|| {
            format!("无法删除托管 Node.js 目录：{}", target_root.display())
        })?;
    }
    Ok(())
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

fn parse_download_total(headers_path: &Path, resume_offset: u64) -> Option<u64> {
    let raw = fs::read_to_string(headers_path).ok()?;
    // Prefer Content-Range: bytes start-end/total (accurate for 206 Partial Content).
    if let Some(total) = raw.lines().rev().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.eq_ignore_ascii_case("content-range") {
            v.trim().rsplit_once('/')?.1.trim().parse::<u64>().ok()
        } else {
            None
        }
    }) {
        return Some(total);
    }
    let is_partial = raw
        .lines()
        .rev()
        .find(|l| l.starts_with("HTTP/"))
        .is_some_and(|l| l.contains(" 206"));
    let content_len = raw.lines().rev().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.eq_ignore_ascii_case("content-length") {
            v.trim().parse::<u64>().ok()
        } else {
            None
        }
    })?;
    Some(if is_partial {
        resume_offset.saturating_add(content_len)
    } else {
        content_len
    })
}

fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool> {
    #[cfg(windows)]
    let digest = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-FileHash -LiteralPath $env:CODIAL_DOWNLOAD -Algorithm SHA256).Hash",
            ])
            .env("CODIAL_DOWNLOAD", path)
            .creation_flags(CREATE_NO_WINDOW)
            .output()?
    };
    #[cfg(target_os = "macos")]
    let digest = Command::new("shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()?;
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let digest = Command::new("sha256sum").arg(path).output()?;
    let hash = String::from_utf8(digest.stdout)?;
    Ok(digest.status.success()
        && hash
            .split_whitespace()
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(expected_hex)))
}

fn run(
    cmd: &mut Command,
    monitor: &dyn Monitor,
    archive: Option<(&Path, &Path, u64)>,
) -> Result<()> {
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
        if let Some((path, headers_path, resume_offset)) = archive {
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);
            let total = parse_download_total(headers_path, resume_offset);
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

fn install_agy(
    dir: &Path,
    cache_dir: &Path,
    monitor: &dyn Monitor,
    platforms: &serde_json::Value,
) -> Result<()> {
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
    let expected_sha = spec["sha256"].as_str().unwrap_or("");
    ensure!(
        url.starts_with("https://storage.googleapis.com/antigravity-public/antigravity-cli/")
            && !url.contains("..")
            && !url.contains(['%', '?', '#', '{', '[', '\\'])
            && expected_sha.len() == 64
            && expected_sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "安装包来源或摘要不符合要求"
    );

    fs::create_dir_all(cache_dir)?;
    let verified_path = cache_dir.join("verified.pkg");
    let part_path = cache_dir.join("download.part");
    let headers_path = cache_dir.join("download.headers");

    // 1. Reuse already-verified local download cache (e.g. previous download succeeded but install failed)
    let mut cache_hit = false;
    if verified_path.is_file() {
        monitor.report_percent(
            "verify",
            "检测到本地安装包缓存，正在核验 SHA-256",
            0,
            None,
            Some(80),
        );
        if verify_file_sha256(&verified_path, expected_sha).unwrap_or(false) {
            let sz = verified_path.metadata().map(|m| m.len()).unwrap_or(0);
            monitor.report_percent(
                "verify",
                &format!(
                    "命中已校验缓存 ({:.1} MB)，跳过下载直接安装",
                    sz as f64 / (1024.0 * 1024.0)
                ),
                sz,
                Some(sz),
                Some(88),
            );
            cache_hit = true;
        } else {
            let _ = fs::remove_file(&verified_path);
        }
    }

    // 2. Download with HTTP Range resume (`curl -C -`) into persistent `download.part`
    if !cache_hit {
        let mut attempt_resume =
            part_path.is_file() && part_path.metadata().map(|m| m.len()).unwrap_or(0) > 0;
        loop {
            let _ = fs::remove_file(&headers_path);
            let existing = if attempt_resume {
                part_path.metadata().map(|m| m.len()).unwrap_or(0)
            } else {
                let _ = fs::remove_file(&part_path);
                0
            };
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
            ]);
            if existing > 0 {
                curl.args(["-C", "-"]);
            }
            curl.arg("--output")
                .arg(&part_path)
                .arg("--dump-header")
                .arg(&headers_path)
                .arg(url);
            let proxy_label = apply_configured_proxy(&mut curl);
            let start_msg = if existing > 0 {
                format!(
                    "从 {:.1} MB 处断点续传 Antigravity ({platform_key} · {proxy_label})",
                    existing as f64 / (1024.0 * 1024.0)
                )
            } else {
                format!("开始下载 Antigravity ({platform_key} · {proxy_label})")
            };
            monitor.report_percent("download", &start_msg, existing, None, Some(5));
            match run(
                &mut curl,
                monitor,
                Some((&part_path, &headers_path, existing)),
            ) {
                Ok(()) => break,
                Err(err) if attempt_resume && !monitor.cancelled() => {
                    let text = err.to_string().to_ascii_lowercase();
                    if text.contains("416")
                        || text.contains("range")
                        || text.contains("exit code: 33")
                    {
                        monitor.report_percent(
                            "download",
                            "续传偏移失效，清理分片并从头重新下载",
                            0,
                            None,
                            Some(5),
                        );
                        attempt_resume = false;
                        continue;
                    }
                    return Err(err);
                }
                Err(err) => return Err(err),
            }
        }
        let downloaded_bytes = part_path.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = fs::remove_file(&headers_path);
        monitor.report_percent(
            "verify",
            &format!("下载完成 ({downloaded_bytes} bytes)，校验 SHA-256"),
            downloaded_bytes,
            Some(downloaded_bytes),
            Some(85),
        );
        if !verify_file_sha256(&part_path, expected_sha)? {
            let _ = fs::remove_file(&part_path);
            anyhow::bail!("Antigravity 文件校验失败，已清理损坏分片，请重试下载");
        }
        // Persist verified package so any subsequent extraction/rename failure won't require re-downloading.
        if verified_path.exists() {
            let _ = fs::remove_file(&verified_path);
        }
        fs::rename(&part_path, &verified_path)?;
        monitor.report_percent(
            "verify",
            "SHA-256 校验通过，正在解压并落盘",
            downloaded_bytes,
            Some(downloaded_bytes),
            Some(92),
        );
    }

    // 3. Extract / copy from verified cache into staging dir (keep verified.pkg intact until final rename succeeds)
    if cfg!(windows) {
        fs::copy(&verified_path, dir.join("agy.exe"))?;
    } else {
        let mut tar = Command::new("tar");
        tar.current_dir(dir).arg("-xzf").arg(&verified_path);
        run(&mut tar, monitor, None)?;
        fs::rename(dir.join("antigravity"), dir.join("agy"))?;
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
        if let Some(v) = self.installed().first() {
            return self.installed_path(v);
        }
        let _ = super::agent_versions::refresh(false);
        self.install_version(
            self.newest(super::agent_versions::cached().as_ref()),
            monitor,
        )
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
                &format!(
                    "检测到已安装版本 {}@{}，直接复用 ({})",
                    self.id,
                    target,
                    exe.display()
                ),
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
            let cache_dir = registry::home()?
                .join("agents")
                .join(".cache")
                .join(self.id)
                .join(target);
            install_agy(stage.path(), &cache_dir, monitor, &data)?;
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
        if self.npm.is_none() {
            if let Ok(home) = registry::home() {
                let _ = fs::remove_dir_all(
                    home.join("agents")
                        .join(".cache")
                        .join(self.id)
                        .join(target),
                );
            }
        }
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

#[cfg(not(windows))]
#[test]
fn nvm_alias_and_version_sorting_prefers_default_then_latest() {
    let root = tempfile::tempdir().unwrap();
    let nvm = root.path();
    let v20 = nvm.join("versions/node/v20.19.0/bin");
    let v22 = nvm.join("versions/node/v22.24.0/bin");
    let v26 = nvm.join("versions/node/v26.15.1/bin");
    fs::create_dir_all(&v20).unwrap();
    fs::create_dir_all(&v22).unwrap();
    fs::create_dir_all(&v26).unwrap();

    // Without default alias, versions are ordered descending by semver.
    assert_eq!(collect_nvm_bin_dirs(nvm), vec![v26.clone(), v22.clone(), v20.clone()]);

    // With chained default alias (`default -> lts/jod -> 22`), v22 is prioritized first.
    let alias_dir = nvm.join("alias");
    fs::create_dir_all(alias_dir.join("lts")).unwrap();
    fs::write(alias_dir.join("default"), "lts/jod\n").unwrap();
    fs::write(alias_dir.join("lts/jod"), "22\n").unwrap();
    assert_eq!(collect_nvm_bin_dirs(nvm), vec![v22, v26, v20]);
}

#[cfg(not(windows))]
#[test]
fn extract_marked_path_ignores_shell_banner_noise() {
    let noisy = "Welcome to zsh!\n__CODIAL_PATH__/opt/homebrew/bin:/Users/test/.nvm/versions/node/v26.15.1/bin__CODIAL_PATH__\nbye\n";
    let dirs = extract_marked_path(noisy);
    assert_eq!(
        dirs,
        vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/Users/test/.nvm/versions/node/v26.15.1/bin"),
        ]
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
