use codial_shared::{CodialError, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentPreviewRequest {
    pub project_id: String,
    pub project_root: PathBuf,
    /// Relative path inside `project_root` (e.g. `src/components/OrderCard.vue`) or absolute path inside it.
    pub file: String,
    /// Optional explicit framework override (`"vue"` or `"react"`). Auto-detected when omitted.
    pub framework: Option<String>,
    /// Optional initial props JSON object.
    pub props: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentPreviewResult {
    pub ok: bool,
    pub project_id: String,
    pub file: String,
    pub framework: String,
    pub port: u16,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentScreenshotRequest {
    pub project_id: String,
    pub project_root: PathBuf,
    pub file: String,
    pub framework: Option<String>,
    pub props: Option<serde_json::Value>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentScreenshotResult {
    pub ok: bool,
    pub project_id: String,
    pub file: String,
    pub framework: String,
    pub url: String,
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxInfo {
    pub project_id: String,
    pub project_root: String,
    pub port: u16,
    pub running: bool,
}

struct SandboxInstance {
    project_root: PathBuf,
    port: u16,
    child: Child,
}

impl SandboxInstance {
    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for SandboxInstance {
    fn drop(&mut self) {
        self.kill();
    }
}

#[derive(Default, Clone)]
pub struct SandboxManager {
    instances: Arc<Mutex<HashMap<String, SandboxInstance>>>,
}

impl SandboxManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn list(&self) -> Vec<SandboxInfo> {
        let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        for (project_id, inst) in guard.iter_mut() {
            out.push(SandboxInfo {
                project_id: project_id.clone(),
                project_root: inst.project_root.display().to_string(),
                port: inst.port,
                running: inst.is_alive(),
            });
        }
        out
    }

    pub fn stop(&self, project_id: Option<&str>) -> usize {
        let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pid) = project_id {
            if let Some(mut inst) = guard.remove(pid) {
                inst.kill();
                return 1;
            }
            return 0;
        }
        let count = guard.len();
        for (_, mut inst) in guard.drain() {
            inst.kill();
        }
        count
    }

    /// Ensures a virtual Vite component sandbox is running for `req.project_root`
    /// and returns the preview URL for `req.file`.
    pub fn preview_component(&self, req: ComponentPreviewRequest) -> Result<ComponentPreviewResult> {
        if !req.project_root.is_dir() {
            return Err(CodialError::not_found(format!(
                "工程目录不存在：{}",
                req.project_root.display()
            )));
        }
        let rel_file = normalize_project_file(&req.project_root, &req.file)?;
        let framework = req
            .framework
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| detect_framework(&req.project_root, &rel_file));

        // Reuse existing live sandbox for this project if root matches.
        {
            let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(inst) = guard.get_mut(&req.project_id) {
                if inst.project_root == req.project_root && inst.is_alive() {
                    let url = build_preview_url(inst.port, &rel_file, &framework, req.props.as_ref());
                    return Ok(ComponentPreviewResult {
                        ok: true,
                        project_id: req.project_id,
                        file: rel_file,
                        framework,
                        port: inst.port,
                        url,
                    });
                }
                if let Some(mut stale) = guard.remove(&req.project_id) {
                    stale.kill();
                }
            }
        }

        // Allocate an ephemeral local port and spawn the lightweight virtual Vite runner.
        let port = pick_free_port()?;
        let runner_path = write_runner_script(&req.project_id)?;
        let child = spawn_vite_runner(&runner_path, &req.project_root, port)?;

        {
            let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(
                req.project_id.clone(),
                SandboxInstance {
                    project_root: req.project_root,
                    port,
                    child,
                },
            );
        }

        let url = build_preview_url(port, &rel_file, &framework, req.props.as_ref());
        Ok(ComponentPreviewResult {
            ok: true,
            project_id: req.project_id,
            file: rel_file,
            framework,
            port,
            url,
        })
    }

    /// Renders a component inside the virtual Vite sandbox and captures a PNG screenshot
    /// using the host's installed Edge/Chrome headless browser (cached by file mtime + viewport).
    pub fn screenshot_component(
        &self,
        req: ComponentScreenshotRequest,
    ) -> Result<ComponentScreenshotResult> {
        let width = req.width.unwrap_or(960).clamp(320, 1920);
        let height = req.height.unwrap_or(600).clamp(240, 1440);
        let preview = self.preview_component(ComponentPreviewRequest {
            project_id: req.project_id.clone(),
            project_root: req.project_root.clone(),
            file: req.file.clone(),
            framework: req.framework.clone(),
            props: req.props.clone(),
        })?;

        let abs_file = req
            .project_root
            .join(preview.file.trim_start_matches('/'));
        let mtime_secs = std::fs::metadata(&abs_file)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let props_sig = req
            .props
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok())
            .unwrap_or_default();
        let shot_path = screenshot_cache_path(
            &preview.project_id,
            &preview.file,
            width,
            height,
            mtime_secs,
            &props_sig,
        )?;

        if !req.refresh
            && shot_path.is_file()
            && std::fs::metadata(&shot_path).is_ok_and(|m| m.len() > 100)
        {
            return Ok(ComponentScreenshotResult {
                ok: true,
                project_id: preview.project_id,
                file: preview.file,
                framework: preview.framework,
                url: preview.url,
                image_path: shot_path.display().to_string(),
                width,
                height,
                cached: true,
            });
        }

        let browser = find_headless_browser().ok_or_else(|| {
            CodialError::not_found(
                "未在本机找到 Edge 或 Chrome 浏览器，无法生成内嵌预览图（仍可在浏览器打开交互预览）",
            )
        })?;

        let embed_url = format!("{}&embed=1", preview.url);
        let tmp_out = shot_path.with_extension("tmp.png");
        let _ = std::fs::remove_file(&tmp_out);

        let mut cmd = Command::new(&browser);
        cmd.args([
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-background-networking",
            &format!("--window-size={width},{height}"),
            "--virtual-time-budget=3500",
            &format!("--screenshot={}", tmp_out.display()),
            &embed_url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = cmd
            .output()
            .map_err(|e| CodialError::internal(format!("执行 Headless 截图失败: {e}")))?;

        if !tmp_out.is_file() || std::fs::metadata(&tmp_out).map_or(true, |m| m.len() <= 100) {
            let err_text = String::from_utf8_lossy(&output.stderr);
            return Err(CodialError::internal(format!(
                "组件渲染截图未生成：{}",
                err_text.trim()
            )));
        }

        let _ = std::fs::remove_file(&shot_path);
        std::fs::rename(&tmp_out, &shot_path)
            .map_err(|e| CodialError::internal(format!("保存组件预览图失败: {e}")))?;

        Ok(ComponentScreenshotResult {
            ok: true,
            project_id: preview.project_id,
            file: preview.file,
            framework: preview.framework,
            url: preview.url,
            image_path: shot_path.display().to_string(),
            width,
            height,
            cached: false,
        })
    }
}

fn screenshot_cache_path(
    project_id: &str,
    rel_file: &str,
    width: u32,
    height: u32,
    mtime_secs: u64,
    props_sig: &str,
) -> Result<PathBuf> {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    "codial-sandbox-v3".hash(&mut h);
    project_id.hash(&mut h);
    rel_file.hash(&mut h);
    width.hash(&mut h);
    height.hash(&mut h);
    mtime_secs.hash(&mut h);
    props_sig.hash(&mut h);
    let key = format!("{:016x}", h.finish());
    let dir = std::env::temp_dir().join("codial-ui-sandbox").join("shots");
    std::fs::create_dir_all(&dir)
        .map_err(|e| CodialError::internal(format!("创建截图缓存目录失败: {e}")))?;
    Ok(dir.join(format!("{key}.png")))
}

fn find_headless_browser() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for env_key in ["PROGRAMFILES(X86)", "PROGRAMFILES", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let p = PathBuf::from(base);
                candidates.push(p.join("Microsoft/Edge/Application/msedge.exe"));
                candidates.push(p.join("Google/Chrome/Application/chrome.exe"));
            }
        }
        if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
            return Some(found);
        }
        for cmd in ["msedge.exe", "chrome.exe"] {
            if Command::new("where")
                .arg(cmd)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return Some(PathBuf::from(cmd));
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let candidates = [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ];
        candidates.iter().map(PathBuf::from).find(|p| p.is_file())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        for cmd in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            if Command::new("which")
                .arg(cmd)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return Some(PathBuf::from(cmd));
            }
        }
        None
    }
}

fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| CodialError::internal(format!("无法分配本地预览端口: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| CodialError::internal(format!("读取本地预览端口失败: {e}")))?
        .port();
    Ok(port)
}

fn normalize_project_file(root: &Path, raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CodialError::invalid_input("组件文件路径不能为空"));
    }
    let candidate = Path::new(trimmed);
    let abs = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(trimmed)
    };
    if !codial_shared::fs::is_within_root(root, &abs) {
        return Err(CodialError::invalid_input("组件路径超出工程根目录范围"));
    }
    if !abs.is_file() {
        return Err(CodialError::not_found(format!(
            "组件文件不存在：{}",
            abs.display()
        )));
    }
    let rel = abs
        .strip_prefix(root)
        .unwrap_or(&abs)
        .to_string_lossy()
        .replace('\\', "/");
    let rel = rel.trim_start_matches("./").trim_start_matches('/').to_string();
    Ok(format!("/{rel}"))
}

/// Fast static inference of a Vue/React component's props from its source file.
/// Used to pre-populate the desktop Props editor without needing a running browser.
pub fn infer_component_props(project_root: &Path, file: &str) -> serde_json::Value {
    let Ok(rel) = normalize_project_file(project_root, file) else {
        return serde_json::json!({});
    };
    let abs = project_root.join(rel.trim_start_matches('/'));
    let Ok(src) = std::fs::read_to_string(&abs) else {
        return serde_json::json!({});
    };
    let mut fields: Vec<(String, String)> = Vec::new();
    if let Some(body) = extract_define_props_block(&src) {
        fields = parse_ts_fields(&body);
    } else if let Some(body) = extract_props_interface_block(&src) {
        fields = parse_ts_fields(&body);
    }
    let mut map = serde_json::Map::new();
    for (name, ty) in fields {
        if let Some(val) = default_value_for_ts_type(&name, &ty) {
            map.insert(name, val);
        }
    }
    serde_json::Value::Object(map)
}

fn extract_define_props_block(src: &str) -> Option<String> {
    let idx = src.find("defineProps")?;
    let rest = &src[idx + "defineProps".len()..];
    let lt = rest.find('<')?;
    let after_lt = rest[lt + 1..].trim_start();
    if after_lt.starts_with('{') {
        return extract_balanced_braces(after_lt);
    }
    let name: String = after_lt
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
        .collect();
    if !name.is_empty() {
        return extract_named_interface_block(src, &name);
    }
    None
}

fn extract_props_interface_block(src: &str) -> Option<String> {
    extract_named_interface_block(src, "Props")
}

fn extract_named_interface_block(src: &str, name: &str) -> Option<String> {
    for kw in [format!("interface {name}"), format!("type {name}")] {
        if let Some(idx) = src.find(&kw) {
            let rest = &src[idx + kw.len()..];
            if let Some(brace) = rest.find('{') {
                if let Some(block) = extract_balanced_braces(&rest[brace..]) {
                    return Some(block);
                }
            }
        }
    }
    None
}

fn extract_balanced_braces(s: &str) -> Option<String> {
    let mut depth = 0usize;
    let mut start = None;
    for (i, ch) in s.char_indices() {
        if ch == '{' {
            if depth == 0 {
                start = Some(i + 1);
            }
            depth += 1;
        } else if ch == '}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return start.map(|st| s[st..i].to_string());
            }
        }
    }
    None
}

fn parse_ts_fields(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw in body.split([';', '\n']) {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with("/*") || line.starts_with('*') {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once(':') else {
            continue;
        };
        let name = lhs.trim().trim_end_matches('?').trim();
        let ty = rhs.trim().trim_end_matches(',').trim();
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        {
            out.push((name.to_string(), ty.to_string()));
        }
    }
    out
}

fn default_value_for_ts_type(name: &str, raw_ty: &str) -> Option<serde_json::Value> {
    let clean = raw_ty
        .replace("| undefined", "")
        .replace("| null", "")
        .trim()
        .to_string();
    if clean.contains("=>") || clean.eq_ignore_ascii_case("Function") {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    if clean.ends_with("[]") || clean.starts_with("Array<") {
        return Some(serde_json::json!([
            { "id": 1, "name": "示例项 1", "status": "active", "enabled": true },
            { "id": 2, "name": "示例项 2", "status": "paused", "enabled": false }
        ]));
    }
    if clean.eq_ignore_ascii_case("boolean") {
        let on = lower == "modelvalue"
            || lower == "show"
            || lower.contains("visible")
            || lower.contains("open")
            || lower.contains("enable");
        return Some(serde_json::json!(on));
    }
    if clean.eq_ignore_ascii_case("number") {
        return Some(serde_json::json!(1));
    }
    if clean.eq_ignore_ascii_case("string") {
        let v = if lower.contains("id") {
            "1"
        } else if lower.contains("status") || lower.contains("state") {
            "active"
        } else if lower.contains("name") || lower.contains("title") {
            "示例名称"
        } else {
            "示例文本"
        };
        return Some(serde_json::json!(v));
    }
    if clean.starts_with('\'') || clean.starts_with('"') {
        let quote = clean.chars().next().unwrap();
        if let Some(end) = clean[1..].find(quote) {
            return Some(serde_json::json!(&clean[1..1 + end]));
        }
    }
    Some(serde_json::json!({ "id": 1, "name": "示例名称", "status": "active" }))
}

fn detect_framework(root: &Path, rel_file: &str) -> String {
    let lower = rel_file.to_ascii_lowercase();
    if lower.ends_with(".vue") {
        return "vue".to_string();
    }
    if lower.ends_with(".tsx") || lower.ends_with(".jsx") {
        return "react".to_string();
    }
    if let Ok(pkg) = std::fs::read_to_string(root.join("package.json")) {
        if pkg.contains("\"vue\"") {
            return "vue".to_string();
        }
        if pkg.contains("\"react\"") {
            return "react".to_string();
        }
    }
    "react".to_string()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn build_preview_url(
    port: u16,
    rel_file: &str,
    framework: &str,
    props: Option<&serde_json::Value>,
) -> String {
    let mut url = format!(
        "http://127.0.0.1:{port}/__codial_preview?file={}&framework={}",
        percent_encode(rel_file),
        percent_encode(framework)
    );
    if let Some(p) = props {
        if let Ok(raw) = serde_json::to_string(p) {
            url.push_str("&props=");
            url.push_str(&percent_encode(&raw));
        }
    }
    url
}

fn write_runner_script(project_id: &str) -> Result<PathBuf> {
    let safe_id: String = project_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let dir = std::env::temp_dir().join("codial-ui-sandbox").join(safe_id);
    std::fs::create_dir_all(&dir)
        .map_err(|e| CodialError::internal(format!("创建沙箱临时目录失败: {e}")))?;
    let path = dir.join("runner.mjs");
    codial_shared::fs::atomic_write(&path, RUNNER_MJS.as_bytes())?;
    Ok(path)
}

fn spawn_vite_runner(runner_path: &Path, project_root: &Path, port: u16) -> Result<Child> {
    let node_exe = codial_shared::node_runtime::resolve_node_executable();
    let mut cmd = Command::new(&node_exe);
    cmd.arg(runner_path)
        .arg(project_root)
        .arg(port.to_string())
        .current_dir(project_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(path_env) = codial_shared::node_runtime::enriched_path_with_dir(node_exe.parent()) {
        cmd.env("PATH", path_env);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| {
        CodialError::internal(format!(
            "启动 Node.js 失败：请前往「Agent 设置 → Node.js 运行环境」配置本机 Node.js 或切换为「Codial 自托管 Node」并下载（{e}）"
        ))
    })?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| CodialError::internal("无法读取沙箱标准输出"))?;
    let stderr = child.stderr.take();

    let (tx, rx) = std::sync::mpsc::channel::<std::result::Result<(), String>>();
    let stderr_buf = Arc::new(Mutex::new(String::new()));
    let root_label = project_root.display().to_string();
    if let Some(err_stream) = stderr {
        let buf = stderr_buf.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(err_stream);
            for line in reader.lines().map_while(std::result::Result::ok) {
                if !line.trim().is_empty() {
                    tracing::warn!(target: "codial_ui::sandbox", port, stderr = %line, "vite sandbox stderr");
                }
                if let Ok(mut b) = buf.lock() {
                    if b.len() < 4096 {
                        b.push_str(&line);
                        b.push('\n');
                    }
                }
            }
        });
    }

    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        let mut ready_sent = false;
        for line in reader.lines().map_while(std::result::Result::ok) {
            if line.starts_with("CODIAL_SANDBOX_READY") {
                tracing::info!(
                    target: "codial_ui::sandbox",
                    port,
                    project_root = %root_label,
                    "virtual vite component sandbox listening"
                );
                if !ready_sent {
                    ready_sent = true;
                    let _ = tx.send(Ok(()));
                }
                continue;
            }
            if let Some(err) = line.strip_prefix("CODIAL_SANDBOX_ERROR ") {
                tracing::error!(target: "codial_ui::sandbox", port, error = %err, "vite sandbox failed to start");
                if !ready_sent {
                    ready_sent = true;
                    let _ = tx.send(Err(err.to_string()));
                }
                continue;
            }
            if let Some(payload) = line.strip_prefix("CODIAL_SANDBOX_LOG ") {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(payload) {
                    let level = v["level"].as_str().unwrap_or("warn");
                    let kind = v["kind"].as_str().unwrap_or("runtime");
                    let file = v["file"].as_str().unwrap_or("");
                    let message = v["message"].as_str().unwrap_or("");
                    let stack = v["stack"].as_str().unwrap_or("");
                    match level {
                        "error" => tracing::error!(
                            target: "codial_ui::sandbox",
                            port,
                            kind,
                            file,
                            message,
                            stack,
                            "component preview error"
                        ),
                        "info" => tracing::info!(
                            target: "codial_ui::sandbox",
                            port,
                            kind,
                            file,
                            message,
                            "component preview info"
                        ),
                        _ => tracing::warn!(
                            target: "codial_ui::sandbox",
                            port,
                            kind,
                            file,
                            message,
                            stack,
                            "component preview warning"
                        ),
                    }
                } else {
                    tracing::warn!(target: "codial_ui::sandbox", port, raw = %payload, "component preview log");
                }
            }
        }
        if !ready_sent {
            let _ = tx.send(Err("沙箱进程提前退出".to_string()));
        }
    });

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            let err_tail = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
            return Err(CodialError::internal(format!(
                "启动单组件 Vite 沙箱超时（20s）{}",
                if err_tail.trim().is_empty() {
                    String::new()
                } else {
                    format!("：{}", err_tail.trim())
                }
            )));
        }
        match rx.recv_timeout(remain.min(Duration::from_millis(200))) {
            Ok(Ok(())) => return Ok(child),
            Ok(Err(msg)) => {
                let _ = child.kill();
                let _ = child.wait();
                let err_tail = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                let full = if err_tail.trim().is_empty() {
                    msg
                } else {
                    format!("{msg} ({})", err_tail.trim())
                };
                return Err(CodialError::invalid_input(full));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                let _ = child.wait();
                let err_tail = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
                return Err(CodialError::internal(format!(
                    "沙箱进程启动失败：{}",
                    err_tail.trim()
                )));
            }
        }
    }
}

const RUNNER_MJS: &str = r##"import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import fs from 'node:fs';
import path from 'node:path';

const projectRoot = process.argv[2];
const port = Number(process.argv[3] || '4179');

if (!projectRoot || !fs.existsSync(projectRoot)) {
  console.log('CODIAL_SANDBOX_ERROR 工程目录不存在');
  process.exit(1);
}

const pkgAnchor = path.join(projectRoot, 'package.json');
const req = createRequire(fs.existsSync(pkgAnchor) ? pkgAnchor : path.join(projectRoot, '_codial_anchor.js'));

let vitePath;
try {
  vitePath = req.resolve('vite');
} catch {
  console.log('CODIAL_SANDBOX_ERROR 该工程未检测到 Vite 依赖（仅 Vite + Vue/React 工程支持单组件实时沙箱，请先确认已执行 npm install）');
  process.exit(1);
}

const vite = await import(pathToFileURL(vitePath).href);

const globalCssCandidates = [
  'src/index.css',
  'src/style.css',
  'src/styles.css',
  'src/main.css',
  'src/App.css',
  'src/styles/index.css',
  'src/assets/main.css',
  'src/assets/index.css',
  'src/assets/style.css',
];
const detectedCss = globalCssCandidates
  .filter((rel) => fs.existsSync(path.join(projectRoot, rel)))
  .map((rel) => '/' + rel);

let projectDefaultFramework = 'react';
try {
  if (fs.existsSync(pkgAnchor)) {
    const pkgText = fs.readFileSync(pkgAnchor, 'utf8');
    if (pkgText.includes('"vue"')) projectDefaultFramework = 'vue';
    else if (pkgText.includes('"react"')) projectDefaultFramework = 'react';
  }
} catch {}

function hasPkg(name) {
  try {
    req.resolve(name);
    return true;
  } catch {
    return false;
  }
}

const HAS_PINIA = hasPkg('pinia');
const HAS_VUE_ROUTER = hasPkg('vue-router');
const HAS_ELEMENT_PLUS = hasPkg('element-plus');
const HAS_ELEMENT_PLUS_CSS = hasPkg('element-plus/dist/index.css');
const HAS_ELEMENT_PLUS_ICONS = hasPkg('@element-plus/icons-vue');
const HAS_ANTD_VUE = hasPkg('ant-design-vue');
const HAS_ANTD_VUE_RESET_CSS = hasPkg('ant-design-vue/dist/reset.css');
const HAS_NAIVE_UI = hasPkg('naive-ui');

function resolveFramework(explicit, file) {
  const e = (explicit || '').trim().toLowerCase();
  if (e === 'vue' || e === 'react') return e;
  const f = (file || '').trim().toLowerCase();
  if (f.endsWith('.vue')) return 'vue';
  if (f.endsWith('.tsx') || f.endsWith('.jsx')) return 'react';
  return projectDefaultFramework;
}

function defaultForField(name, rawType, ifaceMap, depth = 0) {
  if (depth > 2) return {};
  const t = (rawType || '').replace(/\s+/g, ' ').trim();
  const lowerName = (name || '').toLowerCase();
  const clean = t.replace(/\|\s*undefined/g, '').replace(/\|\s*null/g, '').trim();

  // Union of string literals: 'active' | 'paused'
  const litMatch = clean.match(/^['"]([^'"]+)['"]/);
  if (litMatch) return litMatch[1];

  // Array types: Foo[] or Array<Foo>
  const arrMatch = clean.match(/^Array<(.+)>$/i) || clean.match(/^(.+)\[\]$/);
  if (arrMatch) {
    const elemType = arrMatch[1].trim().replace(/^\((.+)\)$/, '$1');
    const item1 = defaultForField('item', elemType, ifaceMap, depth + 1);
    const item2 = defaultForField('item', elemType, ifaceMap, depth + 1);
    if (item1 && typeof item1 === 'object' && !Array.isArray(item1)) {
      return [
        { id: 1, name: '示例项 1', ...item1 },
        { id: 2, name: '示例项 2', ...item2 },
      ];
    }
    return [item1, item2];
  }

  if (/^boolean$/i.test(clean)) {
    return (
      lowerName === 'modelvalue' ||
      lowerName === 'show' ||
      lowerName.includes('enable') ||
      lowerName.includes('visible') ||
      lowerName.includes('open')
    );
  }
  if (/^number$/i.test(clean)) {
    if (lowerName.includes('total') || lowerName.includes('count')) return 24;
    if (lowerName.includes('page')) return 1;
    if (lowerName.includes('size') || lowerName.includes('limit')) return 10;
    return 1;
  }
  if (/^string$/i.test(clean)) {
    if (lowerName.includes('id')) return '1';
    if (lowerName.includes('time') || lowerName.includes('date') || lowerName.includes('at')) return '2026-01-01 12:00:00';
    if (lowerName.includes('status') || lowerName.includes('state')) return 'active';
    if (lowerName.includes('cron')) return '0 9 * * 1-5';
    if (lowerName.includes('title') || lowerName.includes('name')) return '示例名称';
    return '示例文本';
  }
  if (/=>|Function/i.test(clean)) return undefined;

  if (ifaceMap.has(clean)) {
    const obj = {};
    for (const [k, ft] of ifaceMap.get(clean)) {
      const v = defaultForField(k, ft, ifaceMap, depth + 1);
      if (v !== undefined) obj[k] = v;
    }
    return obj;
  }

  if (clean.startsWith('{') && clean.endsWith('}')) {
    const fields = parseObjectFields(clean.slice(1, -1));
    const obj = {};
    for (const [k, ft] of fields) {
      const v = defaultForField(k, ft, ifaceMap, depth + 1);
      if (v !== undefined) obj[k] = v;
    }
    return obj;
  }

  // Fallback safe generic row/object so table/card components don't crash on destructuring
  if (/^[A-Z]/.test(clean) || /^Record</i.test(clean) || /^object$/i.test(clean)) {
    return {
      id: 1,
      name: '示例名称',
      title: '示例标题',
      status: 'active',
      enabled: true,
      cron: '0 9 * * 1-5',
      description: '示例描述',
      updatedAt: '2026-01-01 12:00:00',
    };
  }
  return '示例';
}

function parseObjectFields(body) {
  const fields = [];
  const lines = body.split(/[;\n]/);
  for (const raw of lines) {
    const line = raw.replace(/\/\/.*$/, '').trim();
    if (!line || line.startsWith('/*') || line.startsWith('*')) continue;
    const m = line.match(/^([a-zA-Z_$][\w$]*)\??\s*:\s*(.+?)(?:,)?$/);
    if (m) fields.push([m[1], m[2].trim()]);
  }
  return fields;
}

function inferPropsFromFile(relFile) {
  try {
    const cleanRel = (relFile || '').replace(/^\/+/, '');
    const absPath = path.join(projectRoot, cleanRel);
    if (!fs.existsSync(absPath) || !fs.statSync(absPath).isFile()) return {};
    const src = fs.readFileSync(absPath, 'utf8');

    const ifaceMap = new Map();
    const ifaceRe = /(?:interface|type)\s+([A-Z][\w$]*)\s*(?:=\s*)?\{([^{}]*)\}/g;
    let m;
    while ((m = ifaceRe.exec(src)) !== null) {
      ifaceMap.set(m[1], parseObjectFields(m[2]));
    }

    let propFields = [];
    const inlineDefine = src.match(/defineProps\s*<\s*\{([\s\S]*?)\}\s*>/);
    if (inlineDefine) {
      propFields = parseObjectFields(inlineDefine[1]);
    } else {
      const namedDefine = src.match(/defineProps\s*<\s*([A-Z][\w$]*)\s*>/);
      if (namedDefine && ifaceMap.has(namedDefine[1])) {
        propFields = ifaceMap.get(namedDefine[1]);
      } else if (ifaceMap.has('Props')) {
        propFields = ifaceMap.get('Props');
      } else {
        for (const [k, v] of ifaceMap.entries()) {
          if (k.endsWith('Props')) {
            propFields = v;
            break;
          }
        }
      }
      if (propFields.length === 0) {
        const arrDefine = src.match(/defineProps\s*\(\s*\[([\s\S]*?)\]\s*\)/);
        if (arrDefine) {
          const names = [...arrDefine[1].matchAll(/['"]([^'"]+)['"]/g)].map((x) => x[1]);
          propFields = names.map((n) => [n, 'string']);
        }
      }
    }

    const out = {};
    for (const [k, ft] of propFields) {
      const val = defaultForField(k, ft, ifaceMap, 0);
      if (val !== undefined) out[k] = val;
    }
    return out;
  } catch {
    return {};
  }
}

const VIRTUAL_MOUNT_PREFIX = 'virtual:codial-sandbox-mount-';
const RESOLVED_MOUNT_PREFIX = '\0' + VIRTUAL_MOUNT_PREFIX;

function buildShellHtml(file, framework, propsRaw, embed, inferredProps) {
  const safeFile = file.replace(/[<>&"]/g, '');
  const safeFw = framework === 'vue' ? 'vue' : 'react';
  let userProps = {};
  try {
    const parsed = propsRaw ? JSON.parse(propsRaw) : {};
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) userProps = parsed;
  } catch {}
  const mergedProps = { ...(inferredProps || {}), ...userProps };
  const prettyProps = JSON.stringify(mergedProps, null, 2).replace(/<\//g, '<\\/');
  if (embed) {
    return `<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>${safeFile}</title>
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; background: #ffffff; color: #111827; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
    #codialStage { padding: 16px; min-height: 100vh; }
    .codial-error {
      padding: 12px 14px; border-radius: 8px; background: #fef2f2; border: 1px solid #ef4444;
      color: #991b1b; font-size: 12px; white-space: pre-wrap; font-family: ui-monospace, Consolas, monospace;
    }
    .el-message, .el-notification, .ant-message, .ant-notification, .n-message-container {
      display: none !important;
    }
    .__codial-ov-box {
      position: fixed; pointer-events: none; z-index: 2147483640;
      border: 2px solid #3b82f6; background: rgba(59,130,246,0.10); border-radius: 3px;
      transition: all 0.04s linear;
    }
    .__codial-ov-tip {
      position: fixed; pointer-events: none; z-index: 2147483641;
      background: #111827; color: #f9fafb; font-size: 11px; line-height: 1.4;
      padding: 4px 8px; border-radius: 5px; box-shadow: 0 4px 12px rgba(0,0,0,0.3);
      font-family: ui-monospace, Consolas, monospace; max-width: 420px; white-space: nowrap;
    }
    .__codial-pin-dot {
      position: fixed; z-index: 2147483642; width: 22px; height: 22px;
      margin-left: -11px; margin-top: -11px; border-radius: 999px;
      background: #7c3aed; color: #fff; font-size: 11px; font-weight: 700;
      display: flex; align-items: center; justify-content: center;
      border: 2px solid #fff; box-shadow: 0 2px 8px rgba(0,0,0,0.35);
      cursor: pointer; user-select: none;
    }
    .__codial-pin-dot.edit-dot {
      background: #10b981;
    }
    .__codial-pin-pop {
      position: fixed; z-index: 2147483643; width: 260px; padding: 10px;
      background: #161b22; color: #e6edf3; border: 1px solid #30363d; border-radius: 8px;
      box-shadow: 0 10px 28px rgba(0,0,0,0.45); font-size: 12px;
    }
    .__codial-pin-pop textarea {
      width: 100%; height: 60px; background: #0d1117; color: #e6edf3;
      border: 1px solid #30363d; border-radius: 5px; padding: 6px; font-size: 12px;
      resize: none; outline: none; margin: 6px 0;
    }
    .__codial-pin-pop button {
      padding: 4px 10px; border-radius: 5px; border: 1px solid #30363d;
      background: #21262d; color: #e6edf3; font-size: 11px; cursor: pointer;
    }
    .__codial-pin-pop button.primary { background: #2563eb; border-color: #3b82f6; color: #fff; }
    .__codial-edit-pop {
      position: fixed; z-index: 2147483644; width: 300px; padding: 10px 12px;
      background: #161b22; color: #e6edf3; border: 1px solid #30363d; border-radius: 8px;
      box-shadow: 0 12px 32px rgba(0,0,0,0.52); font-size: 11.5px;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    }
    .__codial-edit-pop .ce-hdr {
      display: flex; align-items: center; justify-content: space-between;
      font-weight: 600; color: #60a5fa; margin-bottom: 8px; padding-bottom: 6px;
      border-bottom: 1px solid #262c36; cursor: grab; user-select: none;
    }
    .__codial-edit-pop .ce-hdr:active { cursor: grabbing; }
    .__codial-edit-pop .ce-sec {
      font-size: 10.5px; color: #8b949e; margin: 7px 0 4px; font-weight: 600;
    }
    .__codial-edit-pop .ce-grid {
      display: grid; grid-template-columns: 1fr 1fr; gap: 6px;
    }
    .__codial-edit-pop .ce-field {
      display: flex; flex-direction: column; gap: 3px; min-width: 0;
    }
    .__codial-edit-pop .ce-field label { font-size: 10.5px; color: #9ca3af; }
    .__codial-edit-pop input[type="text"], .__codial-edit-pop select {
      width: 100%; height: 24px; padding: 2px 6px; background: #0d1117; color: #e6edf3;
      border: 1px solid #30363d; border-radius: 4px; font-size: 11px; outline: none;
    }
    .__codial-edit-pop input[type="text"]:focus, .__codial-edit-pop select:focus {
      border-color: #3b82f6;
    }
    .__codial-edit-pop .ce-color-row { display: flex; align-items: center; gap: 4px; }
    .__codial-edit-pop input[type="color"] {
      width: 24px; height: 24px; padding: 1px; border: 1px solid #30363d;
      border-radius: 4px; background: #0d1117; cursor: pointer; flex: none;
    }
    .__codial-edit-pop .ce-muted {
      font-size: 10.5px; color: #6e7681; padding: 4px 6px; background: #0d1117;
      border: 1px dashed #30363d; border-radius: 4px;
    }
    .__codial-edit-pop .ce-foot {
      display: flex; justify-content: flex-end; gap: 6px; margin-top: 10px;
      padding-top: 8px; border-top: 1px solid #262c36;
    }
    .__codial-edit-pop button {
      padding: 4px 10px; border-radius: 5px; border: 1px solid #30363d;
      background: #21262d; color: #e6edf3; font-size: 11px; cursor: pointer;
    }
    .__codial-edit-pop button:hover { background: #30363d; }
    .__codial-edit-pop button.primary { background: #2563eb; border-color: #3b82f6; color: #fff; }
    .__codial-edit-pop button.primary:hover { background: #1d4ed8; }
    .__codial-edit-pop .ce-close {
      padding: 0 5px; border: 0; background: transparent; color: #8b949e; font-size: 14px; line-height: 1;
    }
    .__codial-edit-pop .ce-close:hover { color: #e6edf3; background: transparent; }
    .__codial-ctx-menu {
      position: fixed; z-index: 2147483645; min-width: 196px; padding: 5px;
      background: #161b22; color: #e6edf3; border: 1px solid #30363d; border-radius: 8px;
      box-shadow: 0 12px 32px rgba(0,0,0,0.48); font-size: 12px;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      user-select: none;
    }
    .__codial-ctx-hdr {
      padding: 4px 8px 6px; margin-bottom: 4px; border-bottom: 1px solid #262c36;
      font-size: 10.5px; color: #8b949e; font-family: ui-monospace, Consolas, monospace;
      white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 240px;
    }
    .__codial-ctx-item {
      display: flex; align-items: center; justify-content: space-between; gap: 10px;
      width: 100%; padding: 6px 8px; border: 0; border-radius: 5px;
      background: transparent; color: #e6edf3; font-size: 12px; text-align: left;
      cursor: pointer;
    }
    .__codial-ctx-item:hover { background: #2563eb; color: #fff; }
    .__codial-ctx-sep { height: 1px; background: #262c36; margin: 4px 2px; }
  </style>
</head>
<body>
  <div id="codialStage">
    <div id="codial-error-box" style="display:none;margin-bottom:10px;"></div>
    <div id="codial-mount"></div>
  </div>
  <textarea id="propsEditor" style="display:none;">${prettyProps}</textarea>
  <script type="module">
    window.__CODIAL_SANDBOX_TARGET__ = ${JSON.stringify({ file, framework: safeFw })};
  </script>
  <script type="module" src="/@id/__x00__${VIRTUAL_MOUNT_PREFIX}${safeFw}"></script>
</body>
</html>`;
  }
  return `<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>${safeFile} · Codial 单组件沙箱</title>
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; height: 100%; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
    body.codial-shell { display: flex; flex-direction: column; background: #0d1117; color: #e6edf3; overflow: hidden; }
    .codial-bar {
      height: 44px; padding: 0 14px; display: flex; align-items: center; gap: 10px;
      background: #161b22; border-bottom: 1px solid #30363d; flex: none; font-size: 12px;
    }
    .codial-badge { padding: 2px 8px; border-radius: 999px; background: #21262d; border: 1px solid #30363d; color: #79c0ff; font-size: 11px; }
    .codial-spacer { flex: 1; }
    .codial-btn {
      background: #21262d; color: #e6edf3; border: 1px solid #30363d; border-radius: 6px;
      padding: 4px 9px; font-size: 12px; cursor: pointer;
    }
    .codial-btn:hover { background: #30363d; }
    .codial-btn.active { background: #1f6feb; border-color: #388bfd; color: #fff; }
    .codial-main { flex: 1; display: flex; min-height: 0; }
    .codial-stage-wrap {
      flex: 1; overflow: auto; display: flex; justify-content: center; align-items: flex-start; padding: 24px;
      background: radial-gradient(circle at 1px 1px, #21262d 1px, transparent 0) 0 0 / 20px 20px;
    }
    .codial-stage {
      background: #ffffff; color: #111827; border-radius: 10px; padding: 20px;
      width: 100%; max-width: 1100px; min-height: 360px;
      box-shadow: 0 12px 36px rgba(0,0,0,0.42); border: 1px solid #30363d;
      transition: max-width 0.2s ease, background 0.2s ease;
    }
    .codial-stage.dark { background: #111827; color: #f3f4f6; }
    .codial-stage.tablet { max-width: 768px; }
    .codial-stage.mobile { max-width: 390px; }
    .codial-panel {
      width: 320px; background: #161b22; border-left: 1px solid #30363d;
      display: flex; flex-direction: column; padding: 12px; gap: 8px;
    }
    .codial-panel textarea {
      flex: 1; background: #0d1117; color: #e6edf3; border: 1px solid #30363d;
      border-radius: 6px; padding: 10px; font-family: ui-monospace, Consolas, monospace; font-size: 12px; resize: none;
    }
    .codial-error {
      padding: 12px 14px; border-radius: 8px; background: #2d1215; border: 1px solid #f85149;
      color: #ffa198; font-size: 12px; white-space: pre-wrap; font-family: ui-monospace, Consolas, monospace;
    }
  </style>
</head>
<body class="codial-shell">
  <div class="codial-bar">
    <strong>✦ Codial 单组件沙箱</strong>
    <span class="codial-badge">${safeFw.toUpperCase()}</span>
    <span class="codial-badge">${safeFile}</span>
    <div class="codial-spacer"></div>
    <button class="codial-btn active" data-vp="desktop">Desktop</button>
    <button class="codial-btn" data-vp="tablet">Tablet</button>
    <button class="codial-btn" data-vp="mobile">Mobile</button>
    <button class="codial-btn" id="themeBtn">切换底色</button>
  </div>
  <div class="codial-main">
    <div class="codial-stage-wrap">
      <div class="codial-stage" id="codialStage">
        <div id="codial-error-box" style="display:none;margin-bottom:12px;"></div>
        <div id="codial-mount"></div>
      </div>
    </div>
    <aside class="codial-panel">
      <div style="font-size:12px;font-weight:600;">Props 实时调试 (已自动识别默认值)</div>
      <div style="font-size:11px;color:#8b949e;">修改下方 JSON 并点击应用，可实时测试组件不同状态；也可在桌面端保存为该组件的默认 Mock Props。</div>
      <textarea id="propsEditor">${prettyProps}</textarea>
      <button class="codial-btn active" id="applyPropsBtn">应用 Props</button>
    </aside>
  </div>
  <script type="module">
    window.__CODIAL_SANDBOX_TARGET__ = ${JSON.stringify({ file, framework: safeFw })};
  </script>
  <script type="module" src="/@id/__x00__${VIRTUAL_MOUNT_PREFIX}${safeFw}"></script>
</body>
</html>`;
}

function buildMountModule(framework) {
  const cssImports = detectedCss.map((c) => `import ${JSON.stringify(c)};`).join('\n');
  const vuePluginImports = [];
  const vuePluginUses = [];
  if (framework === 'vue') {
    if (HAS_PINIA) {
      vuePluginImports.push(`import { createPinia } from 'pinia';`);
      vuePluginUses.push(`app.use(createPinia());`);
    }
    if (HAS_VUE_ROUTER) {
      vuePluginImports.push(`import { createRouter, createMemoryHistory } from 'vue-router';`);
      vuePluginUses.push(`const _codialRouter = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', name: 'codial-preview', component: { render: () => null } }] }); window.__CODIAL_VUE_ROUTER__ = _codialRouter; app.use(_codialRouter); await _codialRouter.push('/').catch(() => {}); await _codialRouter.isReady();`);
    }
    if (HAS_ELEMENT_PLUS) {
      vuePluginImports.push(`import ElementPlus from 'element-plus';`);
      if (HAS_ELEMENT_PLUS_CSS) vuePluginImports.push(`import 'element-plus/dist/index.css';`);
      vuePluginUses.push(`app.use(ElementPlus);`);
    }
    if (HAS_ELEMENT_PLUS_ICONS) {
      vuePluginImports.push(`import * as ElementPlusIconsVue from '@element-plus/icons-vue';`);
      vuePluginUses.push(`for (const [k, iconComp] of Object.entries(ElementPlusIconsVue)) { app.component(k, iconComp); }`);
    }
    if (HAS_ANTD_VUE) {
      vuePluginImports.push(`import Antd from 'ant-design-vue';`);
      if (HAS_ANTD_VUE_RESET_CSS) vuePluginImports.push(`import 'ant-design-vue/dist/reset.css';`);
      vuePluginUses.push(`app.use(Antd);`);
    }
    if (HAS_NAIVE_UI) {
      vuePluginImports.push(`import naive from 'naive-ui';`);
      vuePluginUses.push(`app.use(naive);`);
    }
  }

  const fwBlock = framework === 'vue'
    ? `
    const { createApp, reactive, h } = await import('vue');
    const initialProps = fillVueRuntimeDefaults(Comp, parseProps() || {});
    if (propsEditor && Object.keys(initialProps).length > 0) {
      propsEditor.value = JSON.stringify(initialProps, null, 2);
    }
    const toggleKeys = Object.keys(initialProps).filter((k) => {
      const lk = k.toLowerCase();
      return typeof initialProps[k] === 'boolean' && initialProps[k] === true &&
        (lk === 'modelvalue' || lk === 'show' || lk.includes('visible') || lk.includes('open'));
    });
    const startProps = { ...initialProps };
    for (const k of toggleKeys) startProps[k] = false;
    const state = reactive({ props: attachVueRuntimeFunctions(Comp, startProps) });
    const app = createApp({
      render() {
        return h(Comp, state.props);
      },
    });
    app.config.errorHandler = (err) => {
      if (isNetworkLikeError(err)) {
        reportLog('warn', 'api_error', err);
        return;
      }
      showError(err, 'vue_error');
    };
    ${vuePluginUses.join('\n    ')}
    app.config.globalProperties.$t = (k) => String(k ?? '');
    if (!app.config.globalProperties.$route) {
      app.config.globalProperties.$route = { path: '/', params: {}, query: {}, meta: {} };
    }
    if (!app.config.globalProperties.$router) {
      app.config.globalProperties.$router = { push: () => Promise.resolve(), replace: () => Promise.resolve(), back: () => {} };
    }
    app.mount(mountEl);
    if (toggleKeys.length > 0) {
      setTimeout(() => {
        for (const k of toggleKeys) state.props[k] = true;
      }, 30);
    }
    currentRender = (nextProps) => {
      clearError();
      state.props = attachVueRuntimeFunctions(Comp, nextProps);
    };
    `
    : `
    const React = await import('react');
    const { createRoot } = await import('react-dom/client');
    class CodialErrorBoundary extends React.Component {
      constructor(props) { super(props); this.state = { error: null }; }
      static getDerivedStateFromError(error) { return { error }; }
      componentDidCatch(error) { showError(error); }
      render() {
        if (this.state.error) return null;
        return this.props.children;
      }
    }
    const root = createRoot(mountEl);
    const renderReact = (propsObj) => {
      clearError();
      root.render(
        React.createElement(
          CodialErrorBoundary,
          { key: JSON.stringify(propsObj) },
          React.createElement(Comp, propsObj)
        )
      );
    };
    renderReact(parseProps() || {});
    currentRender = renderReact;
    `;
  return `${cssImports}
${vuePluginImports.join('\n')}

window.addEventListener('unhandledrejection', (ev) => {
  ev.preventDefault();
  reportLog('warn', 'unhandled_rejection', ev.reason);
});
window.addEventListener('error', (ev) => {
  reportLog('error', 'window_error', ev.error || ev.message);
});

const stage = document.getElementById('codialStage');
const mountEl = document.getElementById('codial-mount');
const errorBox = document.getElementById('codial-error-box');
const propsEditor = document.getElementById('propsEditor');
const applyPropsBtn = document.getElementById('applyPropsBtn');

function isNetworkLikeError(err) {
  if (!err) return false;
  if (err.isAxiosError) return true;
  const msg = String(err.message || err);
  return /Request failed with status code|Network Error|ECONNREFUSED|Failed to fetch|timeout of \\d+ms exceeded/i.test(msg);
}

function reportLog(level, kind, err) {
  try {
    const file = window.__CODIAL_SANDBOX_TARGET__?.file || '';
    const message = err?.message ? String(err.message) : String(err ?? '');
    const stack = err?.stack ? String(err.stack).split('\\n').slice(0, 6).join(' | ') : '';
    fetch('/__codial_log', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ level, kind, file, message, stack }),
    }).catch(() => {});
  } catch {}
}

document.querySelectorAll('[data-vp]').forEach((btn) => {
  btn.addEventListener('click', () => {
    document.querySelectorAll('[data-vp]').forEach((b) => b.classList.remove('active'));
    btn.classList.add('active');
    stage.classList.remove('tablet', 'mobile');
    if (btn.dataset.vp !== 'desktop') stage.classList.add(btn.dataset.vp);
  });
});
document.getElementById('themeBtn')?.addEventListener('click', () => {
  stage.classList.toggle('dark');
});

function showError(err, kind = 'render_error') {
  reportLog('error', kind, err);
  errorBox.style.display = 'block';
  errorBox.className = 'codial-error';
  errorBox.textContent = '组件渲染异常（可能是缺少必传 Props、Store 上下文或接口 Mock）：\\n' + (err?.stack || err?.message || String(err));
}
function clearError() {
  errorBox.style.display = 'none';
  errorBox.textContent = '';
}
function parseProps() {
  try {
    const raw = (propsEditor?.value || '').trim();
    return raw ? JSON.parse(raw) : {};
  } catch (e) {
    showError(new Error('Props JSON 格式错误: ' + e.message));
    return null;
  }
}

function fillVueRuntimeDefaults(Comp, existing) {
  const out = { ...existing };
  const decl = Comp?.props;
  if (!decl) return out;
  const entries = Array.isArray(decl) ? decl.map((k) => [k, null]) : Object.entries(decl);
  for (const [key, def] of entries) {
    if (out[key] !== undefined) continue;
    if (def && typeof def === 'object' && 'default' in def) continue;
    const t = def && typeof def === 'object' ? def.type : def;
    const primary = Array.isArray(t) ? t[0] : t;
    if (primary === String) out[key] = '示例文本';
    else if (primary === Number) out[key] = 1;
    else if (primary === Boolean) {
      const lk = key.toLowerCase();
      out[key] = lk === 'modelvalue' || lk === 'show' || lk.includes('visible') || lk.includes('open');
    }
    else if (primary === Array) {
      out[key] = [
        { id: 1, name: '示例项 1', title: '示例标题 1', status: 'active', enabled: true, cron: '0 9 * * 1-5', updatedAt: '2026-01-01 12:00:00' },
        { id: 2, name: '示例项 2', title: '示例标题 2', status: 'paused', enabled: false, cron: '0 18 * * 1-5', updatedAt: '2026-01-02 18:00:00' },
      ];
    } else if (primary === Object) {
      out[key] = { id: 1, name: '示例名称', status: 'active' };
    } else if (primary === Function) {
      // handled at runtime by attachVueRuntimeFunctions (not JSON-serializable)
    }
  }
  return out;
}

function attachVueRuntimeFunctions(Comp, existing) {
  const out = { ...existing };
  const decl = Comp?.props;
  if (!decl) return out;
  const entries = Array.isArray(decl) ? decl.map((k) => [k, null]) : Object.entries(decl);
  for (const [key, def] of entries) {
    if (out[key] !== undefined) continue;
    const t = def && typeof def === 'object' ? def.type : def;
    const types = Array.isArray(t) ? t : [t];
    if (types.includes(Function)) {
      out[key] = (arg) => (typeof arg === 'number' || typeof arg === 'string' ? arg : undefined);
    }
  }
  return out;
}

const target = window.__CODIAL_SANDBOX_TARGET__ || {};
let currentRender = null;

async function boot() {
  try {
    const mod = await import(/* @vite-ignore */ target.file);
    const Comp = mod.default || Object.values(mod).find((v) => typeof v === 'function' || (v && typeof v === 'object' && ('render' in v || 'setup' in v || '__vccOpts' in v)));
    if (!Comp) {
      throw new Error('未在模块中找到可渲染的默认或命名导出组件：' + target.file);
    }
    ${fwBlock}
  } catch (err) {
    showError(err);
  }
}

applyPropsBtn?.addEventListener('click', () => {
  const next = parseProps();
  if (next && currentRender) currentRender(next);
});

// ── Codial Interactive Design Bridge (Inspect / Pin / TextEdit / Mock / Undo) ──
(function initCodialDesignBridge() {
  const postToHost = (type, payload) => {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(JSON.stringify({ type, payload }));
      }
    } catch {}
  };

  let mode = 'browse'; // 'browse' | 'inspect' | 'pin' | 'edit'
  let altDown = false;
  let hoverHighlight = new URLSearchParams(window.location.search).get('hover') === '1';
  let highlightLocked = false;
  let pinSeq = 1;
  let apiMocks = [];
  const undoStack = []; // { type: 'text', el, before, after, id } | { type: 'pin', dot, id } | { type: 'component', ... }

  const isOverlayEl = (el) => {
    if (!el || !el.closest) return false;
    return !!el.closest('.__codial-ov-box, .__codial-ov-tip, .__codial-pin-dot, .__codial-pin-pop, .__codial-edit-pop, .__codial-ctx-menu, .codial-bar, .codial-panel');
  };

  const ovBox = document.createElement('div');
  ovBox.className = '__codial-ov-box';
  ovBox.style.display = 'none';
  document.body.appendChild(ovBox);

  const ovTip = document.createElement('div');
  ovTip.className = '__codial-ov-tip';
  ovTip.style.display = 'none';
  document.body.appendChild(ovTip);

  // Measure actual ratio between viewport coords (getBoundingClientRect / clientX)
  // and position:fixed CSS px under any html/body CSS zoom (e.g. html { zoom: 0.8 }).
  const ovProbe = document.createElement('div');
  ovProbe.style.cssText = 'position:fixed;left:100px;top:100px;width:0;height:0;pointer-events:none;visibility:hidden;';
  document.body.appendChild(ovProbe);
  function getOverlayScale() {
    const pr = ovProbe.getBoundingClientRect();
    const sx = pr.left > 1 ? pr.left / 100 : 1;
    const sy = pr.top > 1 ? pr.top / 100 : 1;
    return { sx, sy };
  }

  let activePop = null;
  let activePopCancel = null;
  let activePopCleanup = null;
  let activeMenu = null;
  const hideHover = () => {
    ovBox.style.display = 'none';
    ovTip.style.display = 'none';
  };
  const closeMenu = () => {
    if (activeMenu) { activeMenu.remove(); activeMenu = null; }
    if (mode === 'browse' && !altDown && !hoverHighlight && !activePop && !highlightLocked) hideHover();
  };
  const closePop = (rollback = true) => {
    if (typeof activePopCleanup === 'function') {
      try { activePopCleanup(); } catch {}
    }
    activePopCleanup = null;
    if (rollback && typeof activePopCancel === 'function') {
      try { activePopCancel(); } catch {}
    }
    activePopCancel = null;
    if (activePop) { activePop.remove(); activePop = null; }
    if (mode === 'browse' && !altDown && !hoverHighlight && !activeMenu && !highlightLocked) hideHover();
  };

  function placePopoverAvoidRect(pop, el, clickOx, clickOy, maxW, maxH) {
    const { sx, sy } = getOverlayScale();
    const r = el.getBoundingClientRect();
    const er = {
      left: r.left / sx,
      top: r.top / sy,
      right: r.right / sx,
      bottom: r.bottom / sy,
    };
    const pw = pop.offsetWidth || 300;
    const ph = pop.offsetHeight || 340;
    const gap = 10;
    const pad = 8;
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(Math.max(lo, hi), v));

    let left = null;
    let top = null;
    if (er.right + gap + pw <= maxW - pad) {
      left = er.right + gap;
      top = clamp(er.top, pad, maxH - ph - pad);
    } else if (er.left - gap - pw >= pad) {
      left = er.left - gap - pw;
      top = clamp(er.top, pad, maxH - ph - pad);
    } else if (er.bottom + gap + ph <= maxH - pad) {
      left = clamp(er.left, pad, maxW - pw - pad);
      top = er.bottom + gap;
    } else if (er.top - gap - ph >= pad) {
      left = clamp(er.left, pad, maxW - pw - pad);
      top = er.top - gap - ph;
    } else {
      // Large element occupying most of viewport: place in corner away from click point
      left = clickOx < maxW / 2 ? Math.max(pad, maxW - pw - pad) : pad;
      top = clickOy < maxH / 2 ? Math.max(pad, maxH - ph - pad) : pad;
    }
    pop.style.left = left + 'px';
    pop.style.top = top + 'px';
  }

  function makeDraggable(pop, handle) {
    if (!handle) return () => {};
    let dragging = false;
    let startX = 0;
    let startY = 0;
    let startLeft = 0;
    let startTop = 0;
    const onMove = (ev) => {
      if (!dragging) return;
      const { sx, sy } = getOverlayScale();
      const maxW = window.innerWidth / sx;
      const maxH = window.innerHeight / sy;
      const pw = pop.offsetWidth || 300;
      const ph = pop.offsetHeight || 200;
      const nx = startLeft + (ev.clientX - startX) / sx;
      const ny = startTop + (ev.clientY - startY) / sy;
      pop.style.left = Math.max(4, Math.min(Math.max(4, maxW - pw - 4), nx)) + 'px';
      pop.style.top = Math.max(4, Math.min(Math.max(4, maxH - ph - 4), ny)) + 'px';
    };
    const onUp = () => {
      dragging = false;
    };
    const onDown = (ev) => {
      if (ev.button !== 0) return;
      if (ev.target && ev.target.closest && ev.target.closest('button, input, select, textarea')) return;
      ev.preventDefault();
      dragging = true;
      startX = ev.clientX;
      startY = ev.clientY;
      startLeft = parseFloat(pop.style.left) || 0;
      startTop = parseFloat(pop.style.top) || 0;
    };
    handle.addEventListener('mousedown', onDown);
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    return () => {
      handle.removeEventListener('mousedown', onDown);
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
  }

  function buildSelector(el) {
    if (!el || el.nodeType !== 1) return '';
    if (el.id) return '#' + el.id;
    const parts = [];
    let cur = el;
    for (let depth = 0; cur && cur.nodeType === 1 && depth < 5; depth++) {
      if (cur.id === 'codial-mount' || cur === document.body) break;
      let seg = cur.tagName.toLowerCase();
      const cls = typeof cur.className === 'string'
        ? cur.className.trim().split(/\s+/).filter((c) => c && !c.startsWith('__codial')).slice(0, 2)
        : [];
      if (cls.length) seg += '.' + cls.join('.');
      if (cur.parentElement) {
        const same = Array.from(cur.parentElement.children).filter((c) => c.tagName === cur.tagName);
        if (same.length > 1) {
          seg += ':nth-of-type(' + (same.indexOf(cur) + 1) + ')';
        }
      }
      parts.unshift(seg);
      cur = cur.parentElement;
    }
    return parts.join(' > ') || el.tagName.toLowerCase();
  }

  function extractSourceHint(el) {
    let cur = el;
    for (let i = 0; cur && i < 12; i++, cur = cur.parentElement) {
      if (cur.__vueParentComponent) {
        const type = cur.__vueParentComponent.type || {};
        const f = type.__file || type.name || '';
        if (f) return String(f);
      }
      const reactKey = Object.keys(cur).find((k) => k.startsWith('__reactFiber$') || k.startsWith('__reactInternalInstance$'));
      if (reactKey) {
        let fiber = cur[reactKey];
        for (let j = 0; fiber && j < 10; j++, fiber = fiber.return) {
          const dbg = fiber._debugSource;
          if (dbg && dbg.fileName) return dbg.fileName + ':' + (dbg.lineNumber || 1);
          if (fiber.type && typeof fiber.type === 'function' && fiber.type.name) return fiber.type.name;
        }
      }
    }
    return target.file || '';
  }

  function getComputedBox(el) {
    const r = el.getBoundingClientRect();
    const cs = window.getComputedStyle(el);
    return {
      width: Math.round(r.width),
      height: Math.round(r.height),
      padding: cs.padding,
      margin: cs.margin,
      fontSize: cs.fontSize,
      color: cs.color,
      backgroundColor: cs.backgroundColor,
      display: cs.display,
      gap: cs.gap,
    };
  }

  function showHover(el) {
    if (!el || isOverlayEl(el) || el === document.body || el === document.documentElement) {
      ovBox.style.display = 'none';
      ovTip.style.display = 'none';
      return;
    }
    const r = el.getBoundingClientRect();
    const box = getComputedBox(el);
    const { sx, sy } = getOverlayScale();
    const left = r.left / sx;
    const top = r.top / sy;
    const width = r.width / sx;
    const height = r.height / sy;
    const bottom = r.bottom / sy;
    const maxW = window.innerWidth / sx;
    ovBox.style.display = 'block';
    ovBox.style.left = left + 'px';
    ovBox.style.top = top + 'px';
    ovBox.style.width = width + 'px';
    ovBox.style.height = height + 'px';
    ovBox.style.borderColor = mode === 'pin' ? '#7c3aed' : mode === 'edit' ? '#10b981' : '#3b82f6';

    const tag = el.tagName.toLowerCase();
    const cls = typeof el.className === 'string' && el.className.trim()
      ? '.' + el.className.trim().split(/\s+/).slice(0, 2).join('.')
      : '';
    ovTip.textContent = tag + cls + '  ' + box.width + '×' + box.height + '  pad:' + box.padding + '  mar:' + box.margin + '  ' + box.fontSize;
    ovTip.style.display = 'block';
    ovTip.style.left = Math.max(4, Math.min(maxW - 360, left)) + 'px';
    ovTip.style.top = Math.max(4, top > 30 ? top - 26 : bottom + 4) + 'px';
  }

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Alt') altDown = true;
    if (e.ctrlKey || e.metaKey) {
      if (e.key === '0' || e.code === 'Digit0' || e.code === 'Numpad0') {
        e.preventDefault();
        postToHost('codial:zoom', { action: 'reset' });
      } else if (e.key === '+' || e.key === '=' || e.code === 'Equal' || e.code === 'NumpadAdd') {
        e.preventDefault();
        postToHost('codial:zoom', { action: 'in' });
      } else if (e.key === '-' || e.key === '_' || e.code === 'Minus' || e.code === 'NumpadSubtract') {
        e.preventDefault();
        postToHost('codial:zoom', { action: 'out' });
      }
    }
  }, true);
  let lastZoomTs = 0;
  window.addEventListener('wheel', (e) => {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    const now = performance.now();
    if (now - lastZoomTs < 35) return;
    lastZoomTs = now;
    if (e.deltaY === 0) return;
    postToHost('codial:zoom', { action: e.deltaY < 0 ? 'in' : 'out' });
  }, { passive: false, capture: true });
  document.addEventListener('keyup', (e) => {
    if (e.key === 'Alt') {
      altDown = false;
      if (mode === 'browse' && !hoverHighlight && !activeMenu && !activePop && !highlightLocked) hideHover();
    }
    if (e.key === 'Escape') { closePop(); closeMenu(); }
  });

  document.addEventListener('mousedown', (e) => {
    if (activeMenu && !activeMenu.contains(e.target)) closeMenu();
  }, true);
  window.addEventListener('blur', () => {
    altDown = false;
    closeMenu();
    if (mode === 'browse' && !hoverHighlight && !activePop && !highlightLocked) hideHover();
  });
  window.addEventListener('scroll', () => {
    closeMenu();
    scheduleRepositionDots();
  }, true);
  window.addEventListener('resize', scheduleRepositionDots);
  document.addEventListener('mouseleave', () => {
    if (!activeMenu && !activePop && !highlightLocked) hideHover();
  });

  document.addEventListener('mousemove', (e) => {
    if (activeMenu || activePop || highlightLocked) return;
    if (mode === 'browse' && !hoverHighlight && !altDown) {
      if (ovBox.style.display !== 'none') hideHover();
      return;
    }
    const el = document.elementFromPoint(e.clientX, e.clientY);
    showHover(el);
  }, true);

  function elementMeta(el, clientX, clientY) {
    const rect = stage ? stage.getBoundingClientRect() : document.body.getBoundingClientRect();
    const xPct = Math.max(0, Math.min(100, ((clientX - rect.left) / Math.max(1, rect.width)) * 100));
    const yPct = Math.max(0, Math.min(100, ((clientY - rect.top) / Math.max(1, rect.height)) * 100));
    return {
      selector: buildSelector(el),
      sourceHint: extractSourceHint(el),
      box: getComputedBox(el),
      tag: el.tagName.toLowerCase(),
      xPct: Math.round(xPct * 10) / 10,
      yPct: Math.round(yPct * 10) / 10,
    };
  }

  function runInspect(el, clientX, clientY) {
    const m = elementMeta(el, clientX, clientY);
    postToHost('codial:inspect', {
      id: 'insp-' + Date.now(),
      kind: 'inspect',
      selector: m.selector,
      tag: m.tag,
      sourceHint: m.sourceHint,
      x: m.xPct,
      y: m.yPct,
      beforeText: (el.innerText || '').trim().slice(0, 120),
      computedBox: m.box,
    });
  }

  const __codialLang = () => {
    const q = new URLSearchParams(window.location.search).get('lang') || window.__CODIAL_LANG__ || 'zh-CN';
    return String(q).toLowerCase().startsWith('en') ? 'en' : 'zh';
  };
  const __codialStr = (k) => {
    const zh = {
      pinTitle: '📌 添加批注 · ',
      pinPlaceholder: '输入修改意见，如：按钮改为蓝色、间距加宽…',
      cancel: '取消',
      add: '添加',
      confirm: '确认修改',
      textEditPrefix: '文案修改：',
      ctxPin: '📌 在此处批注',
      ctxCompEdit: '✎ 修改组件',
      editTitle: '✎ 修改组件 · ',
      secText: '文案',
      secSize: '尺寸',
      secTypo: '排版',
      secAppearance: '外观',
      lblText: '文本内容',
      containerTextHint: '容器元素（含子标签），此处仅调整样式',
      lblWidth: '宽度',
      lblHeight: '高度',
      lblFontSize: '字号',
      lblFontWeight: '字重',
      lblColor: '文字颜色',
      lblBg: '背景色',
      lblBorderWidth: '边框宽度',
      lblBorderColor: '边框颜色',
      lblRadius: '圆角',
      weightDefault: '保持默认',
    };
    const en = {
      pinTitle: '📌 Add Annotation · ',
      pinPlaceholder: 'Describe the change, e.g. make button blue, increase spacing…',
      cancel: 'Cancel',
      add: 'Add',
      confirm: 'Apply',
      textEditPrefix: 'Text edit: ',
      ctxPin: '📌 Annotate here',
      ctxCompEdit: '✎ Edit component',
      editTitle: '✎ Edit Component · ',
      secText: 'Text',
      secSize: 'Size',
      secTypo: 'Typography',
      secAppearance: 'Appearance',
      lblText: 'Text content',
      containerTextHint: 'Container element (has children); style only',
      lblWidth: 'Width',
      lblHeight: 'Height',
      lblFontSize: 'Font size',
      lblFontWeight: 'Font weight',
      lblColor: 'Text color',
      lblBg: 'Background',
      lblBorderWidth: 'Border width',
      lblBorderColor: 'Border color',
      lblRadius: 'Border radius',
      weightDefault: 'Default',
    };
    return (__codialLang() === 'en' ? en : zh)[k] || k;
  };

  let dotRepositionRaf = 0;
  function repositionDots() {
    dotRepositionRaf = 0;
    const { sx, sy } = getOverlayScale();
    const maxW = window.innerWidth / sx;
    const maxH = window.innerHeight / sy;
    const compCountByEl = new Map();
    for (const entry of undoStack) {
      if (!entry.dot) continue;
      if (!entry.el || !document.contains(entry.el)) {
        entry.dot.style.display = 'none';
        continue;
      }
      const r = entry.el.getBoundingClientRect();
      if (r.width === 0 && r.height === 0) {
        entry.dot.style.display = 'none';
        continue;
      }
      let x = 0;
      let y = 0;
      if (entry.type === 'pin') {
        const relX = typeof entry.relX === 'number' ? entry.relX : r.width / 2;
        const relY = typeof entry.relY === 'number' ? entry.relY : r.height / 2;
        x = (r.left + relX) / sx;
        y = (r.top + relY) / sy;
      } else {
        const k = compCountByEl.get(entry.el) || 0;
        compCountByEl.set(entry.el, k + 1);
        x = r.right / sx - k * 20;
        y = r.top / sy;
      }
      if (x < -12 || x > maxW + 12 || y < -12 || y > maxH + 12) {
        entry.dot.style.display = 'none';
      } else {
        entry.dot.style.display = 'flex';
        entry.dot.style.left = Math.max(12, Math.min(maxW - 12, x)) + 'px';
        entry.dot.style.top = Math.max(12, Math.min(maxH - 12, y)) + 'px';
      }
    }
  }
  function scheduleRepositionDots() {
    if (dotRepositionRaf) return;
    dotRepositionRaf = requestAnimationFrame(repositionDots);
  }

  function renumberDots() {
    let seq = 1;
    for (const entry of undoStack) {
      if (entry.dot) {
        entry.dot.textContent = String(seq);
      }
      seq += 1;
    }
    pinSeq = seq;
    repositionDots();
  }

  function createBadgeDot(num, ox, oy, title, isEdit) {
    const dot = document.createElement('div');
    dot.className = isEdit ? '__codial-pin-dot edit-dot' : '__codial-pin-dot';
    dot.textContent = String(num);
    dot.title = title || '';
    dot.style.left = ox + 'px';
    dot.style.top = oy + 'px';
    document.body.appendChild(dot);
    return dot;
  }

  function runPin(el, clientX, clientY) {
    const m = elementMeta(el, clientX, clientY);
    const { sx, sy } = getOverlayScale();
    const ox = clientX / sx;
    const oy = clientY / sy;
    const maxW = window.innerWidth / sx;
    const maxH = window.innerHeight / sy;
    closePop();
    const pop = document.createElement('div');
    pop.className = '__codial-pin-pop';
    pop.style.left = Math.max(8, Math.min(maxW - 270, ox + 10)) + 'px';
    pop.style.top = Math.max(8, Math.min(maxH - 150, oy + 10)) + 'px';
    pop.innerHTML = '<div style="font-weight:600;color:#c4b5fd;">' + __codialStr('pinTitle') + '&lt;' + m.tag + '&gt;</div>'
      + '<textarea placeholder="' + __codialStr('pinPlaceholder') + '"></textarea>'
      + '<div style="display:flex;justify-content:flex-end;gap:6px;">'
      + '<button type="button" data-act="cancel">' + __codialStr('cancel') + '</button>'
      + '<button type="button" class="primary" data-act="ok">' + __codialStr('add') + '</button>'
      + '</div>';
    document.body.appendChild(pop);
    activePop = pop;
    const ta = pop.querySelector('textarea');
    ta.focus();
    const elRectAtClick = el.getBoundingClientRect();
    const relX = clientX - elRectAtClick.left;
    const relY = clientY - elRectAtClick.top;
    const commit = () => {
      const comment = (ta.value || '').trim();
      closePop();
      if (!comment) return;
      const num = undoStack.length + 1;
      const id = 'pin-' + Date.now() + '-' + num;
      const dot = createBadgeDot(num, ox, oy, comment, false);
      undoStack.push({ type: 'pin', dot, el, relX, relY, id });
      renumberDots();
      postToHost('codial:pin_added', {
        id,
        kind: 'pin',
        selector: m.selector,
        tag: m.tag,
        sourceHint: m.sourceHint,
        x: m.xPct,
        y: m.yPct,
        comment,
        beforeText: (el.innerText || '').trim().slice(0, 120),
        computedBox: m.box,
      });
    };
    pop.querySelector('[data-act="cancel"]').addEventListener('click', closePop);
    pop.querySelector('[data-act="ok"]').addEventListener('click', commit);
    ta.addEventListener('keydown', (ke) => {
      if (ke.key === 'Enter' && (ke.ctrlKey || ke.metaKey)) commit();
      if (ke.key === 'Escape') closePop();
    });
  }

  function cssColorToHex(str) {
    if (!str) return null;
    const s = String(str).trim();
    if (s.startsWith('#')) {
      if (s.length === 4) {
        return '#' + s[1] + s[1] + s[2] + s[2] + s[3] + s[3];
      }
      if (s.length === 7) return s.toLowerCase();
      return null;
    }
    const m = s.match(/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([\d.]+))?\s*\)$/i);
    if (!m) return null;
    if (m[4] !== undefined && parseFloat(m[4]) === 0) return 'transparent';
    const hex = (n) => Math.max(0, Math.min(255, parseInt(n, 10))).toString(16).padStart(2, '0');
    return '#' + hex(m[1]) + hex(m[2]) + hex(m[3]);
  }

  function normalizePxInput(val) {
    const v = String(val || '').trim();
    if (!v) return '';
    if (/^-?\d+(?:\.\d+)?$/.test(v)) return v + 'px';
    return v;
  }

  function runComponentEdit(el, clientX, clientY) {
    closePop(true);
    const m = elementMeta(el, clientX, clientY);
    const cs = window.getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    const tag = m.tag;
    const nonTextTags = ['img', 'svg', 'path', 'input', 'textarea', 'select', 'canvas', 'video', 'iframe', 'hr', 'br'];
    const canEditText = el.children.length === 0 && !nonTextTags.includes(tag);
    const origText = canEditText ? (el.textContent || '') : '';

    const STYLE_SPECS = [
      { key: 'width', camel: 'width', css: 'width', init: Math.round(rect.width) + 'px', px: true, labelZh: '宽', labelEn: 'W' },
      { key: 'height', camel: 'height', css: 'height', init: Math.round(rect.height) + 'px', px: true, labelZh: '高', labelEn: 'H' },
      { key: 'fontSize', camel: 'fontSize', css: 'font-size', init: cs.fontSize || '', px: true, labelZh: '字号', labelEn: 'font' },
      { key: 'fontWeight', camel: 'fontWeight', css: 'font-weight', init: String(cs.fontWeight || '400'), px: false, labelZh: '字重', labelEn: 'weight' },
      { key: 'color', camel: 'color', css: 'color', init: cssColorToHex(cs.color) || cs.color || '', px: false, color: true, labelZh: '字色', labelEn: 'color' },
      { key: 'backgroundColor', camel: 'backgroundColor', css: 'background-color', init: cssColorToHex(cs.backgroundColor) || cs.backgroundColor || '', px: false, color: true, labelZh: '背景', labelEn: 'bg' },
      { key: 'borderWidth', camel: 'borderWidth', css: 'border-width', init: cs.borderTopWidth || '0px', px: true, labelZh: '边框宽', labelEn: 'border' },
      { key: 'borderColor', camel: 'borderColor', css: 'border-color', init: cssColorToHex(cs.borderTopColor) || cs.borderTopColor || '', px: false, color: true, labelZh: '边框色', labelEn: 'borderColor' },
      { key: 'borderRadius', camel: 'borderRadius', css: 'border-radius', init: cs.borderTopLeftRadius || '0px', px: true, labelZh: '圆角', labelEn: 'radius' },
    ];

    const origInline = { borderStyle: el.style.borderStyle };
    for (const sp of STYLE_SPECS) origInline[sp.camel] = el.style[sp.camel];
    const origBorderStyleComputed = cs.borderTopStyle || cs.borderStyle || 'none';
    const touched = new Set();

    const rollback = () => {
      if (canEditText && touched.has('text')) el.textContent = origText;
      for (const [k, v] of Object.entries(origInline)) el.style[k] = v;
    };

    const { sx, sy } = getOverlayScale();
    const ox = clientX / sx;
    const oy = clientY / sy;
    const maxW = window.innerWidth / sx;
    const maxH = window.innerHeight / sy;
    const pop = document.createElement('div');
    pop.className = '__codial-edit-pop';
    const escAttr = (v) => String(v ?? '').replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');

    const initColorPicker = (hex) => (hex && /^#[0-9a-f]{6}$/i.test(hex)) ? hex : '#ffffff';
    const curWeight = ['400', '500', '600', '700', '800'].includes(String(cs.fontWeight)) ? String(cs.fontWeight) : '';

    pop.innerHTML =
      '<div class="ce-hdr">'
      + '<span>' + __codialStr('editTitle') + '&lt;' + tag + '&gt;</span>'
      + '<button type="button" class="ce-close" data-act="cancel">×</button>'
      + '</div>'
      + '<div class="ce-sec">' + __codialStr('secText') + '</div>'
      + (canEditText
        ? '<div class="ce-field"><input type="text" data-k="text" value="' + escAttr(origText.trim()) + '" /></div>'
        : '<div class="ce-muted">' + __codialStr('containerTextHint') + '</div>')
      + '<div class="ce-sec">' + __codialStr('secSize') + '</div>'
      + '<div class="ce-grid">'
      + '<div class="ce-field"><label>' + __codialStr('lblWidth') + '</label><input type="text" data-k="width" value="' + escAttr(STYLE_SPECS[0].init) + '" placeholder="120px / 100%" /></div>'
      + '<div class="ce-field"><label>' + __codialStr('lblHeight') + '</label><input type="text" data-k="height" value="' + escAttr(STYLE_SPECS[1].init) + '" placeholder="36px / auto" /></div>'
      + '</div>'
      + '<div class="ce-sec">' + __codialStr('secTypo') + '</div>'
      + '<div class="ce-grid">'
      + '<div class="ce-field"><label>' + __codialStr('lblFontSize') + '</label><input type="text" data-k="fontSize" value="' + escAttr(STYLE_SPECS[2].init) + '" placeholder="14px" /></div>'
      + '<div class="ce-field"><label>' + __codialStr('lblFontWeight') + '</label><select data-k="fontWeight">'
      + '<option value="">' + __codialStr('weightDefault') + ' (' + escAttr(String(cs.fontWeight || '400')) + ')</option>'
      + ['400', '500', '600', '700', '800'].map((w) => '<option value="' + w + '"' + (curWeight === w ? ' selected' : '') + '>' + w + '</option>').join('')
      + '</select></div>'
      + '<div class="ce-field" style="grid-column:span 2;"><label>' + __codialStr('lblColor') + '</label><div class="ce-color-row">'
      + '<input type="color" data-cp="color" value="' + initColorPicker(STYLE_SPECS[4].init) + '" />'
      + '<input type="text" data-k="color" value="' + escAttr(STYLE_SPECS[4].init) + '" placeholder="#111827" />'
      + '</div></div>'
      + '</div>'
      + '<div class="ce-sec">' + __codialStr('secAppearance') + '</div>'
      + '<div class="ce-grid">'
      + '<div class="ce-field"><label>' + __codialStr('lblBg') + '</label><div class="ce-color-row">'
      + '<input type="color" data-cp="backgroundColor" value="' + initColorPicker(STYLE_SPECS[5].init) + '" />'
      + '<input type="text" data-k="backgroundColor" value="' + escAttr(STYLE_SPECS[5].init) + '" placeholder="transparent" />'
      + '</div></div>'
      + '<div class="ce-field"><label>' + __codialStr('lblRadius') + '</label><input type="text" data-k="borderRadius" value="' + escAttr(STYLE_SPECS[8].init) + '" placeholder="6px" /></div>'
      + '<div class="ce-field"><label>' + __codialStr('lblBorderWidth') + '</label><input type="text" data-k="borderWidth" value="' + escAttr(STYLE_SPECS[6].init) + '" placeholder="1px" /></div>'
      + '<div class="ce-field"><label>' + __codialStr('lblBorderColor') + '</label><div class="ce-color-row">'
      + '<input type="color" data-cp="borderColor" value="' + initColorPicker(STYLE_SPECS[7].init) + '" />'
      + '<input type="text" data-k="borderColor" value="' + escAttr(STYLE_SPECS[7].init) + '" placeholder="#d1d5db" />'
      + '</div></div>'
      + '</div>'
      + '<div class="ce-foot">'
      + '<button type="button" data-act="cancel">' + __codialStr('cancel') + '</button>'
      + '<button type="button" class="primary" data-act="ok">' + __codialStr('confirm') + '</button>'
      + '</div>';

    document.body.appendChild(pop);
    placePopoverAvoidRect(pop, el, ox, oy, maxW, maxH);
    activePop = pop;
    activePopCancel = rollback;
    activePopCleanup = makeDraggable(pop, pop.querySelector('.ce-hdr'));
    showHover(el);

    const specByKey = Object.fromEntries(STYLE_SPECS.map((s) => [s.key, s]));
    const applyLive = (key, rawVal) => {
      touched.add(key);
      if (key === 'text') {
        if (canEditText) el.textContent = rawVal;
      } else {
        const sp = specByKey[key];
        if (!sp) return;
        const val = sp.px ? normalizePxInput(rawVal) : String(rawVal || '').trim();
        el.style[sp.camel] = val;
        if (key === 'borderWidth') {
          const num = parseFloat(val);
          if (!isNaN(num) && num > 0 && origBorderStyleComputed === 'none' && !el.style.borderStyle) {
            el.style.borderStyle = 'solid';
          }
        }
      }
      showHover(el);
      scheduleRepositionDots();
    };

    pop.querySelectorAll('[data-k]').forEach((inp) => {
      const k = inp.getAttribute('data-k');
      const evt = inp.tagName === 'SELECT' ? 'change' : 'input';
      inp.addEventListener(evt, () => {
        applyLive(k, inp.value);
        const cp = pop.querySelector('[data-cp="' + k + '"]');
        if (cp) {
          const hex = cssColorToHex(inp.value);
          if (hex && /^#[0-9a-f]{6}$/i.test(hex)) cp.value = hex;
        }
      });
    });
    pop.querySelectorAll('[data-cp]').forEach((cp) => {
      const k = cp.getAttribute('data-cp');
      cp.addEventListener('input', () => {
        const txt = pop.querySelector('[data-k="' + k + '"]');
        if (txt) txt.value = cp.value;
        applyLive(k, cp.value);
      });
    });

    const commit = () => {
      const isEn = __codialLang() === 'en';
      const textInp = pop.querySelector('[data-k="text"]');
      const afterText = canEditText && textInp ? textInp.value.trim() : '';
      const beforeTextTrim = origText.trim();
      const textChanged = canEditText && touched.has('text') && afterText !== beforeTextTrim;

      const styleBefore = {};
      const styleAfter = {};
      const inlineBefore = {};
      const summaryParts = [];

      if (textChanged) {
        summaryParts.push((isEn ? 'Text ' : '文案') + '「' + beforeTextTrim.slice(0, 16) + '」→「' + afterText.slice(0, 16) + '」');
      }

      for (const sp of STYLE_SPECS) {
        if (!touched.has(sp.key)) continue;
        const inp = pop.querySelector('[data-k="' + sp.key + '"]');
        if (!inp) continue;
        const nextVal = sp.px ? normalizePxInput(inp.value) : String(inp.value || '').trim();
        if (!nextVal || nextVal.toLowerCase() === String(sp.init || '').toLowerCase()) {
          el.style[sp.camel] = origInline[sp.camel];
          continue;
        }
        styleBefore[sp.css] = sp.init;
        styleAfter[sp.css] = nextVal;
        inlineBefore[sp.camel] = origInline[sp.camel];
        summaryParts.push((isEn ? sp.labelEn : sp.labelZh) + ' ' + nextVal);
      }
      if (styleAfter['border-width'] && origBorderStyleComputed === 'none' && el.style.borderStyle === 'solid') {
        inlineBefore.borderStyle = origInline.borderStyle;
      }

      const hasStyleChange = Object.keys(styleAfter).length > 0;
      if (!textChanged && !hasStyleChange) {
        closePop(true);
        return;
      }

      closePop(false);
      const num = undoStack.length + 1;
      const id = 'cmp-' + Date.now() + '-' + num;
      const comment = summaryParts.join('，');
      const curRect = el.getBoundingClientRect();
      const sameElCount = undoStack.filter((u) => u.type === 'component' && u.el === el).length;
      const dotX = Math.max(12, Math.min(maxW - 12, curRect.right / sx - sameElCount * 20));
      const dotY = Math.max(12, Math.min(maxH - 12, curRect.top / sy));
      const dot = createBadgeDot(num, dotX, dotY, comment, true);
      undoStack.push({
        type: 'component',
        el,
        dot,
        id,
        textChanged,
        beforeText: origText,
        afterText,
        inlineBefore,
      });
      renumberDots();
      postToHost('codial:component_edit', {
        id,
        kind: hasStyleChange ? 'component_edit' : 'text_edit',
        selector: m.selector,
        tag: m.tag,
        sourceHint: m.sourceHint,
        x: m.xPct,
        y: m.yPct,
        comment,
        beforeText: textChanged ? beforeTextTrim : null,
        afterText: textChanged ? afterText : null,
        styleBefore: hasStyleChange ? styleBefore : null,
        styleAfter: hasStyleChange ? styleAfter : null,
        computedBox: getComputedBox(el),
      });
    };

    pop.querySelectorAll('[data-act="cancel"]').forEach((b) => b.addEventListener('click', () => closePop(true)));
    pop.querySelector('[data-act="ok"]').addEventListener('click', commit);
    pop.addEventListener('keydown', (ke) => {
      if (ke.key === 'Escape') { ke.stopPropagation(); closePop(true); }
      if (ke.key === 'Enter' && (ke.ctrlKey || ke.metaKey)) { ke.preventDefault(); commit(); }
    });
    const firstInp = pop.querySelector('input[type="text"]');
    if (firstInp) firstInp.focus();
  }

  // Right-click context menu on any preview element (Shift+RightClick keeps native menu)
  document.addEventListener('contextmenu', (e) => {
    if (e.shiftKey || isOverlayEl(e.target)) return;
    const el = e.target;
    if (!el || el === document.documentElement) return;
    e.preventDefault();
    e.stopPropagation();
    closePop();
    closeMenu();
    showHover(el);

    const cx = e.clientX;
    const cy = e.clientY;
    const box = getComputedBox(el);
    const tag = el.tagName.toLowerCase();
    const menu = document.createElement('div');
    menu.className = '__codial-ctx-menu';

    const hdr = document.createElement('div');
    hdr.className = '__codial-ctx-hdr';
    hdr.textContent = '<' + tag + '>  ' + box.width + '×' + box.height;
    menu.appendChild(hdr);

    const addItem = (label, onClick) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = '__codial-ctx-item';
      btn.textContent = label;
      btn.addEventListener('click', (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        closeMenu();
        onClick();
      });
      menu.appendChild(btn);
    };
    const addSep = () => {
      const sep = document.createElement('div');
      sep.className = '__codial-ctx-sep';
      menu.appendChild(sep);
    };

    addItem(__codialStr('ctxPin'), () => runPin(el, cx, cy));
    addItem(__codialStr('ctxCompEdit'), () => runComponentEdit(el, cx, cy));

    document.body.appendChild(menu);
    const { sx, sy } = getOverlayScale();
    const ox = cx / sx;
    const oy = cy / sy;
    const mw = menu.offsetWidth || 200;
    const mh = menu.offsetHeight || 210;
    const maxW = window.innerWidth / sx;
    const maxH = window.innerHeight / sy;
    menu.style.left = Math.max(6, Math.min(maxW - mw - 6, ox)) + 'px';
    menu.style.top = Math.max(6, Math.min(maxH - mh - 6, oy)) + 'px';
    activeMenu = menu;
  }, true);

  document.addEventListener('click', (e) => {
    if (mode === 'browse' || isOverlayEl(e.target)) return;
    e.preventDefault();
    e.stopPropagation();
    const el = e.target;
    if (mode === 'inspect') { runInspect(el, e.clientX, e.clientY); return; }
    if (mode === 'pin') { runPin(el, e.clientX, e.clientY); return; }
    if (mode === 'edit') { runComponentEdit(el, e.clientX, e.clientY); }
  }, true);

  // ── API Mock & Request Logger (fetch + XHR) ──
  function matchMock(method, urlStr) {
    const m = (method || 'GET').toUpperCase();
    for (const rule of apiMocks) {
      const rm = (rule.method || 'ALL').toUpperCase();
      if (rm !== 'ALL' && rm !== '*' && rm !== m) continue;
      if (rule.urlPattern && String(urlStr).includes(rule.urlPattern)) return rule;
    }
    return null;
  }

  const origFetch = window.fetch.bind(window);
  window.fetch = async (input, init) => {
    const urlStr = typeof input === 'string' ? input : (input && input.url) || '';
    const method = (init && init.method) || (typeof input !== 'string' && input && input.method) || 'GET';
    if (String(urlStr).startsWith('/__codial_')) return origFetch(input, init);
    const t0 = performance.now();
    const mock = matchMock(method, urlStr);
    if (mock) {
      if (mock.delayMs > 0) await new Promise((r) => setTimeout(r, mock.delayMs));
      const status = mock.status || 200;
      const text = typeof mock.body === 'string' ? mock.body : JSON.stringify(mock.body ?? {});
      postToHost('codial:api_call', { method: method.toUpperCase(), url: urlStr, status, mocked: true, ms: Math.round(performance.now() - t0) });
      return new Response(text, { status, headers: { 'Content-Type': 'application/json' } });
    }
    try {
      const resp = await origFetch(input, init);
      postToHost('codial:api_call', { method: method.toUpperCase(), url: urlStr, status: resp.status, mocked: false, ms: Math.round(performance.now() - t0) });
      return resp;
    } catch (err) {
      postToHost('codial:api_call', { method: method.toUpperCase(), url: urlStr, status: 0, mocked: false, ms: Math.round(performance.now() - t0) });
      throw err;
    }
  };

  const origOpen = XMLHttpRequest.prototype.open;
  const origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (method, url, ...rest) {
    this.__codialMethod = (method || 'GET').toUpperCase();
    this.__codialUrl = String(url || '');
    return origOpen.call(this, method, url, ...rest);
  };
  XMLHttpRequest.prototype.send = function (body) {
    const urlStr = this.__codialUrl || '';
    const method = this.__codialMethod || 'GET';
    if (urlStr.startsWith('/__codial_')) return origSend.call(this, body);
    const t0 = performance.now();
    const mock = matchMock(method, urlStr);
    if (mock) {
      const status = mock.status || 200;
      const text = typeof mock.body === 'string' ? mock.body : JSON.stringify(mock.body ?? {});
      setTimeout(() => {
        Object.defineProperty(this, 'readyState', { value: 4, configurable: true });
        Object.defineProperty(this, 'status', { value: status, configurable: true });
        Object.defineProperty(this, 'responseText', { value: text, configurable: true });
        Object.defineProperty(this, 'response', { value: this.responseType === 'json' ? (mock.body ?? {}) : text, configurable: true });
        postToHost('codial:api_call', { method, url: urlStr, status, mocked: true, ms: Math.round(performance.now() - t0) });
        if (typeof this.onreadystatechange === 'function') this.onreadystatechange();
        if (typeof this.onload === 'function') this.onload();
      }, mock.delayMs || 10);
      return;
    }
    this.addEventListener('loadend', () => {
      postToHost('codial:api_call', { method, url: urlStr, status: this.status || 0, mocked: false, ms: Math.round(performance.now() - t0) });
    });
    return origSend.call(this, body);
  };

  window.__CODIAL_DESIGN__ = {
    setMode(next) {
      mode = next || 'browse';
      closePop();
      if (mode === 'browse' && !hoverHighlight) {
        ovBox.style.display = 'none';
        ovTip.style.display = 'none';
      }
      document.body.style.cursor = mode === 'browse' ? '' : mode === 'pin' ? 'crosshair' : mode === 'edit' ? 'text' : 'pointer';
    },
    setHoverHighlight(enabled) {
      hoverHighlight = !!enabled;
      if (!hoverHighlight && mode === 'browse' && !altDown && !activeMenu && !activePop && !highlightLocked) {
        hideHover();
      }
    },
    undo() {
      const last = undoStack.pop();
      if (!last) return false;
      if (last.type === 'text' && last.el) {
        last.el.innerText = last.before;
      } else if (last.type === 'component' && last.el) {
        if (last.textChanged) last.el.textContent = last.beforeText;
        if (last.inlineBefore) {
          for (const [k, v] of Object.entries(last.inlineBefore)) last.el.style[k] = v;
        }
        if (last.dot) last.dot.remove();
      } else if (last.type === 'pin' && last.dot) {
        last.dot.remove();
      }
      renumberDots();
      postToHost('codial:undone', { id: last.id });
      return true;
    },
    removeItem(id) {
      const idx = undoStack.findIndex((entry) => entry.id === id);
      if (idx === -1) return false;
      const [entry] = undoStack.splice(idx, 1);
      if (entry.type === 'text' && entry.el) {
        entry.el.innerText = entry.before;
      } else if (entry.type === 'component' && entry.el) {
        if (entry.textChanged) entry.el.textContent = entry.beforeText;
        if (entry.inlineBefore) {
          for (const [k, v] of Object.entries(entry.inlineBefore)) entry.el.style[k] = v;
        }
        if (entry.dot) entry.dot.remove();
      } else if (entry.type === 'pin' && entry.dot) {
        entry.dot.remove();
      }
      renumberDots();
      if (ovBox) ovBox.style.display = 'none';
      if (ovTip) ovTip.style.display = 'none';
      return true;
    },
    mergeItems(groups) {
      if (!Array.isArray(groups)) return false;
      for (const g of groups) {
        if (!g || !g.keepId || !Array.isArray(g.dropIds) || g.dropIds.length === 0) continue;
        const keepEntry = undoStack.find((e) => e.id === g.keepId);
        const dropSet = new Set(g.dropIds);
        const dropEntries = undoStack.filter((e) => dropSet.has(e.id));
        if (keepEntry) {
          if (keepEntry.type === 'component') {
            keepEntry.inlineBefore = keepEntry.inlineBefore || {};
            for (const de of dropEntries) {
              if (de.type !== 'component') continue;
              if (de.textChanged) {
                if (!keepEntry.textChanged) {
                  keepEntry.textChanged = true;
                  keepEntry.beforeText = de.beforeText;
                }
                keepEntry.afterText = de.afterText;
              }
              if (de.inlineBefore) {
                for (const [k, v] of Object.entries(de.inlineBefore)) {
                  if (!(k in keepEntry.inlineBefore)) {
                    keepEntry.inlineBefore[k] = v;
                  }
                }
              }
            }
          }
          if (keepEntry.dot && g.comment) {
            keepEntry.dot.title = g.comment;
          }
        }
        for (const de of dropEntries) {
          if (de.dot) de.dot.remove();
        }
        for (let i = undoStack.length - 1; i >= 0; i--) {
          if (dropSet.has(undoStack[i].id)) undoStack.splice(i, 1);
        }
      }
      renumberDots();
      return true;
    },
    highlightItem(id, selector) {
      closePop();
      closeMenu();
      const entry = undoStack.find((e) => e.id === id);
      let target = (entry && entry.el && document.contains(entry.el))
        ? entry.el
        : (entry && entry.dot && document.contains(entry.dot))
          ? entry.dot
          : null;
      if (!target && selector) {
        try { target = document.querySelector(selector); } catch {}
      }
      if (!target) return false;
      try {
        target.scrollIntoView({ behavior: 'smooth', block: 'center', inline: 'center' });
      } catch {}
      const applyBox = () => {
        highlightLocked = true;
        showHover(target);
        ovBox.style.borderColor = '#3b82f6';
        ovBox.style.background = 'rgba(59, 130, 246, 0.14)';
        ovBox.style.boxShadow = '0 0 0 3px rgba(59, 130, 246, 0.45)';
      };
      applyBox();
      setTimeout(applyBox, 180);
      clearTimeout(window.__codialHighlightTimer);
      window.__codialHighlightTimer = setTimeout(() => {
        highlightLocked = false;
        ovBox.style.boxShadow = '';
        ovBox.style.display = 'none';
        ovTip.style.display = 'none';
      }, 2600);
      return true;
    },
    resetAll() {
      closePop(true);
      while (undoStack.length) {
        const last = undoStack.pop();
        if (last.type === 'text' && last.el) last.el.innerText = last.before;
        else if (last.type === 'component' && last.el) {
          if (last.textChanged) last.el.textContent = last.beforeText;
          if (last.inlineBefore) {
            for (const [k, v] of Object.entries(last.inlineBefore)) last.el.style[k] = v;
          }
          if (last.dot) last.dot.remove();
        } else if (last.type === 'pin' && last.dot) last.dot.remove();
      }
      pinSeq = 1;
      postToHost('codial:reset', {});
    },
    async applyScenario(scenario) {
      if (!scenario || typeof scenario !== 'object') return;
      if (Array.isArray(scenario.apiMocks)) apiMocks = scenario.apiMocks;
      if (window.__CODIAL_VUE_ROUTER__ && (scenario.routeParams || scenario.routeQuery)) {
        try {
          await window.__CODIAL_VUE_ROUTER__.replace({
            path: '/',
            query: scenario.routeQuery || {},
          });
          if (scenario.routeParams && typeof scenario.routeParams === 'object') {
            Object.assign(window.__CODIAL_VUE_ROUTER__.currentRoute.value.params, scenario.routeParams);
          }
        } catch {}
      }
      if (scenario.props && typeof scenario.props === 'object' && currentRender) {
        if (propsEditor) propsEditor.value = JSON.stringify(scenario.props, null, 2);
        currentRender(scenario.props);
      }
    },
  };
})();

boot();
`;
}

function codialSandboxPlugin() {
  return {
    name: 'codial-virtual-component-sandbox',
    enforce: 'pre',
    resolveId(id) {
      if (id.startsWith(VIRTUAL_MOUNT_PREFIX)) return '\0' + id;
      return null;
    },
    load(id) {
      if (id.startsWith(RESOLVED_MOUNT_PREFIX)) {
        const fw = id.slice(RESOLVED_MOUNT_PREFIX.length);
        return buildMountModule(fw);
      }
      return null;
    },
    configureServer(server) {
      server.middlewares.use(async (req, res, next) => {
        if (req.url === '/__codial_log' && req.method === 'POST') {
          let body = '';
          req.on('data', (chunk) => {
            if (body.length < 16384) body += chunk;
          });
          req.on('end', () => {
            try {
              const parsed = JSON.parse(body || '{}');
              console.log('CODIAL_SANDBOX_LOG ' + JSON.stringify(parsed));
            } catch {}
            res.statusCode = 204;
            res.end();
          });
          return;
        }
        if (!req.url || !req.url.startsWith('/__codial_preview')) {
          return next();
        }
        try {
          const url = new URL(req.url, 'http://127.0.0.1');
          const file = url.searchParams.get('file') || '';
          const framework = resolveFramework(url.searchParams.get('framework'), file);
          const propsRaw = url.searchParams.get('props') || '{}';
          const embed = url.searchParams.get('embed') === '1';
          const inferred = inferPropsFromFile(file);
          const rawHtml = buildShellHtml(file, framework, propsRaw, embed, inferred);
          const transformed = await server.transformIndexHtml(req.url, rawHtml);
          res.statusCode = 200;
          res.setHeader('Content-Type', 'text/html; charset=utf-8');
          res.end(transformed);
        } catch (err) {
          res.statusCode = 500;
          res.setHeader('Content-Type', 'text/plain; charset=utf-8');
          res.end(String(err?.stack || err));
        }
      });
    },
  };
}

try {
  const server = await vite.createServer({
    root: projectRoot,
    server: {
      host: '127.0.0.1',
      port,
      strictPort: true,
      open: false,
    },
    plugins: [codialSandboxPlugin()],
    logLevel: 'silent',
  });
  await server.listen();
  console.log(`CODIAL_SANDBOX_READY ${port}`);
} catch (err) {
  console.log('CODIAL_SANDBOX_ERROR ' + (err?.message || String(err)));
  process.exit(1);
}
"##;
