#[cfg(feature = "devtools")]
pub mod netlog;

#[cfg(not(feature = "devtools"))]
mod netlog {
    // Keep call sites identical without retaining request or response bodies.
    pub fn record(_: &str, _: &str, _: Option<u16>, _: bool, _: u64, _: Option<&str>, _: &str) {}
}
pub mod types;

use anyhow::{Context, Result, anyhow};
use std::{
    io::{BufRead, BufReader},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use types::{
    BatchProjectItem, DiscoveryResult, FactsSnapshot, HealthResponse, ProjectFileContent,
    ProjectFilesResponse, RelationView, UiComponentPreset, UiComponentPresetListResponse,
    UiProjectMockConfig, UiSnapshot, UiSnapshotListResponse, UnitDetail, WorkspaceInfo,
    WorkspaceRecord,
};

pub const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:3780";

fn api_error_message(path: &str, text: &str) -> Option<String> {
    let resource = path.strip_prefix("/api/")?.split(['/', '?']).next()?;
    if !matches!(
        resource,
        "workspace" | "workspaces" | "projects" | "spec" | "specs" | "ui"
    ) {
        return None;
    }
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let fallback = json["error"].as_str().unwrap_or("").trim();
    let code = json["code"].as_str();
    let args = json.get("args");
    let translated = crate::i18n::translate_server_error(code, args, fallback);
    let trimmed = translated.trim();
    (!trimmed.is_empty()).then(|| trimmed.chars().take(1024).collect())
}

#[derive(Debug, Clone)]
pub enum ServerEvent {
    WorkspaceChanged,
    Disconnected,
    Reconnected,
}

#[derive(Debug, Clone)]
pub struct CodialClient {
    base_url: String,
    agent: ureq::Agent,
}

impl CodialClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(20))
            .build();
        Self { base_url, agent }
    }

    pub fn from_env() -> Self {
        let url = std::env::var("CODIAL_SERVER_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SERVER_URL.to_string());
        Self::new(url)
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub(crate) fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let started = std::time::Instant::now();
        let resp = match self.agent.get(&url).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                netlog::record(
                    "GET",
                    path,
                    Some(code),
                    false,
                    started.elapsed().as_millis() as u64,
                    None,
                    &text,
                );
                if let Some(message) = api_error_message(path, &text) {
                    return Err(anyhow!("{message}"));
                }
                return Err(anyhow!("GET {url} failed: HTTP {code}"));
            }
            Err(e) => {
                let msg = e.to_string();
                netlog::record(
                    "GET",
                    path,
                    None,
                    false,
                    started.elapsed().as_millis() as u64,
                    None,
                    &msg,
                );
                return Err(anyhow!("GET {url} failed: {msg}"));
            }
        };
        let status = resp.status();
        // Stream large workspaces without ureq's into_string size cap.
        let decoded = serde_json::from_reader(std::io::BufReader::new(resp.into_reader()))
            .with_context(|| format!("decode JSON from {url}"));
        let preview = match &decoded {
            Ok(_) => "OK (JSON)".to_string(),
            Err(e) => e.to_string(),
        };
        netlog::record(
            "GET",
            path,
            Some(status),
            decoded.is_ok(),
            started.elapsed().as_millis() as u64,
            None,
            &preview,
        );
        decoded
    }

    pub(crate) fn post_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let body_str = body.to_string();
        let started = std::time::Instant::now();
        let generation_agent;
        let http = if path == "/api/knowledge" && body["action"] == "generate" {
            generation_agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(3))
                .timeout_read(Duration::from_secs(180))
                .build();
            &generation_agent
        } else {
            &self.agent
        };
        let resp = match http
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&body_str)
        {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                netlog::record(
                    "POST",
                    path,
                    Some(code),
                    false,
                    started.elapsed().as_millis() as u64,
                    Some(&body_str),
                    &text,
                );
                if let Some(message) = api_error_message(path, &text) {
                    return Err(anyhow!("{message}"));
                }
                return Err(anyhow!("POST {url} failed: HTTP {code}"));
            }
            Err(e) => {
                let msg = e.to_string();
                netlog::record(
                    "POST",
                    path,
                    None,
                    false,
                    started.elapsed().as_millis() as u64,
                    Some(&body_str),
                    &msg,
                );
                return Err(anyhow!("POST {url} failed: {msg}"));
            }
        };
        let status = resp.status();
        let text = resp
            .into_string()
            .with_context(|| format!("read response body from {url}"))?;
        let decoded =
            serde_json::from_str(&text).with_context(|| format!("decode JSON from {url}"));
        netlog::record(
            "POST",
            path,
            Some(status),
            decoded.is_ok(),
            started.elapsed().as_millis() as u64,
            Some(&body_str),
            &text,
        );
        decoded
    }

    pub fn health(&self) -> Result<HealthResponse> {
        self.get_json("/api/health")
    }

    pub fn sync_state(&self) -> Result<serde_json::Value> {
        self.get_json("/api/sync-state")
    }

    pub(crate) fn patch_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let body_str = body.to_string();
        let started = std::time::Instant::now();
        let resp = match self
            .agent
            .request("PATCH", &url)
            .set("Content-Type", "application/json")
            .send_string(&body_str)
        {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                netlog::record(
                    "PATCH",
                    path,
                    Some(code),
                    false,
                    started.elapsed().as_millis() as u64,
                    Some(&body_str),
                    &text,
                );
                if let Some(message) = api_error_message(path, &text) {
                    return Err(anyhow!("{message}"));
                }
                return Err(anyhow!("PATCH {url} failed: HTTP {code}"));
            }
            Err(e) => return Err(anyhow!("PATCH {url} failed: {e}")),
        };
        let status = resp.status();
        let text = resp
            .into_string()
            .with_context(|| format!("read response body from {url}"))?;
        let decoded =
            serde_json::from_str(&text).with_context(|| format!("decode JSON from {url}"));
        netlog::record(
            "PATCH",
            path,
            Some(status),
            decoded.is_ok(),
            started.elapsed().as_millis() as u64,
            Some(&body_str),
            &text,
        );
        decoded
    }

    pub(crate) fn delete_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let started = std::time::Instant::now();
        let resp = match self.agent.delete(&url).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                netlog::record(
                    "DELETE",
                    path,
                    Some(code),
                    false,
                    started.elapsed().as_millis() as u64,
                    None,
                    &text,
                );
                if let Some(message) = api_error_message(path, &text) {
                    return Err(anyhow!("{message}"));
                }
                return Err(anyhow!("DELETE {url} failed: HTTP {code}"));
            }
            Err(e) => return Err(anyhow!("DELETE {url} failed: {e}")),
        };
        let status = resp.status();
        let text = resp
            .into_string()
            .with_context(|| format!("read response body from {url}"))?;
        let decoded =
            serde_json::from_str(&text).with_context(|| format!("decode JSON from {url}"));
        netlog::record(
            "DELETE",
            path,
            Some(status),
            decoded.is_ok(),
            started.elapsed().as_millis() as u64,
            None,
            &text,
        );
        decoded
    }

    pub fn ui_designs(&self) -> Result<Vec<types::UiDesignSummary>> {
        let resp: types::UiDesignListResponse = self.get_json("/api/ui/designs")?;
        Ok(resp.designs)
    }

    pub fn ui_design_detail(&self, id: &str) -> Result<types::UiDesignDetail> {
        let path = format!("/api/ui/designs/{}", encode_path_segment(id));
        self.get_json(&path)
    }

    pub fn create_ui_design(&self, body: &serde_json::Value) -> Result<types::UiDesignDetail> {
        self.post_json("/api/ui/designs", body)
    }

    pub fn update_ui_design(
        &self,
        id: &str,
        body: &serde_json::Value,
    ) -> Result<types::UiDesignDetail> {
        let path = format!("/api/ui/designs/{}", encode_path_segment(id));
        self.patch_json(&path, body)
    }

    pub fn delete_ui_design(&self, id: &str) -> Result<serde_json::Value> {
        let path = format!("/api/ui/designs/{}", encode_path_segment(id));
        self.delete_json(&path)
    }

    pub fn add_ui_pin(
        &self,
        id: &str,
        body: &serde_json::Value,
    ) -> Result<types::UiDesignPin> {
        let path = format!("/api/ui/designs/{}/pins", encode_path_segment(id));
        self.post_json(&path, body)
    }

    pub fn update_ui_pin(
        &self,
        id: &str,
        pin_id: &str,
        body: &serde_json::Value,
    ) -> Result<types::UiDesignPin> {
        let path = format!(
            "/api/ui/designs/{}/pins/{}",
            encode_path_segment(id),
            encode_path_segment(pin_id)
        );
        self.patch_json(&path, body)
    }

    pub fn delete_ui_pin(&self, id: &str, pin_id: &str) -> Result<serde_json::Value> {
        let path = format!(
            "/api/ui/designs/{}/pins/{}",
            encode_path_segment(id),
            encode_path_segment(pin_id)
        );
        self.delete_json(&path)
    }

    pub fn ui_preview_url(&self, id: &str) -> String {
        format!("{}/api/ui/designs/{}/preview", self.base_url, encode_path_segment(id))
    }

    pub fn preview_component(
        &self,
        project_id: &str,
        file: &str,
    ) -> Result<serde_json::Value> {
        let url = format!("{}/api/ui/preview/component", self.base_url);
        let body = serde_json::json!({
            "projectId": project_id,
            "file": file,
        });
        let body_str = body.to_string();
        let preview_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(30))
            .build();
        let resp = match preview_agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&body_str)
        {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                if let Some(msg) = api_error_message("/api/ui/preview/component", &text) {
                    return Err(anyhow!("{msg}"));
                }
                return Err(anyhow!("启动组件预览失败: HTTP {code}"));
            }
            Err(e) => return Err(anyhow!("启动组件预览失败: {e}")),
        };
        let text = resp.into_string().context("read preview response")?;
        serde_json::from_str(&text).context("decode preview response")
    }

    pub fn screenshot_component(
        &self,
        project_id: &str,
        file: &str,
        width: u32,
        height: u32,
        refresh: bool,
    ) -> Result<serde_json::Value> {
        let url = format!("{}/api/ui/preview/component/screenshot", self.base_url);
        let body = serde_json::json!({
            "projectId": project_id,
            "file": file,
            "width": width,
            "height": height,
            "refresh": refresh,
        });
        let body_str = body.to_string();
        let preview_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(45))
            .build();
        let resp = match preview_agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&body_str)
        {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                if let Some(msg) = api_error_message("/api/ui/preview/component/screenshot", &text) {
                    return Err(anyhow!("{msg}"));
                }
                return Err(anyhow!("生成组件预览图失败: HTTP {code}"));
            }
            Err(e) => return Err(anyhow!("生成组件预览图失败: {e}")),
        };
        let text = resp.into_string().context("read screenshot response")?;
        serde_json::from_str(&text).context("decode screenshot response")
    }

    pub fn get_component_props(
        &self,
        project_id: &str,
        file: &str,
    ) -> Result<serde_json::Value> {
        let path = format!(
            "/api/ui/preview/component/props?projectId={}&file={}",
            encode_path_segment(project_id),
            encode_path_segment(file)
        );
        self.get_json(&path)
    }

    pub fn save_component_props(
        &self,
        project_id: &str,
        file: &str,
        props: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        self.post_json(
            "/api/ui/preview/component/props",
            &serde_json::json!({
                "projectId": project_id,
                "file": file,
                "props": props,
            }),
        )
    }

    pub fn reset_component_props(
        &self,
        project_id: &str,
        file: &str,
    ) -> Result<serde_json::Value> {
        let path = format!(
            "/api/ui/preview/component/props?projectId={}&file={}",
            encode_path_segment(project_id),
            encode_path_segment(file)
        );
        self.delete_json(&path)
    }

    pub fn get_ui_project_mock(&self, project_id: &str) -> Result<UiProjectMockConfig> {
        let path = format!(
            "/api/ui/mocks/project?projectId={}",
            encode_path_segment(project_id)
        );
        self.get_json(&path)
    }

    #[allow(dead_code)]
    pub fn save_ui_project_mock(
        &self,
        cfg: &UiProjectMockConfig,
    ) -> Result<UiProjectMockConfig> {
        let body = serde_json::json!({
            "projectId": cfg.project_id,
            "routeParams": cfg.route_params,
            "routeQuery": cfg.route_query,
            "storePatch": cfg.store_patch,
            "apiMocks": cfg.api_mocks,
        });
        let raw = serde_json::to_string(&body).context("serialize project mock")?;
        let url = format!("{}/api/ui/mocks/project", self.base_url);
        let resp = self
            .agent
            .put(&url)
            .set("Content-Type", "application/json")
            .send_string(&raw)
            .context("PUT /api/ui/mocks/project")?;
        let text = resp.into_string().context("read project mock response")?;
        serde_json::from_str(&text).context("decode project mock response")
    }

    pub fn list_ui_presets(
        &self,
        project_id: &str,
        file: &str,
    ) -> Result<Vec<UiComponentPreset>> {
        let path = format!(
            "/api/ui/presets?projectId={}&file={}",
            encode_path_segment(project_id),
            encode_path_segment(file)
        );
        let resp: UiComponentPresetListResponse = self.get_json(&path)?;
        Ok(resp.presets)
    }

    pub fn save_ui_preset(&self, body: &serde_json::Value) -> Result<UiComponentPreset> {
        self.post_json("/api/ui/presets", body)
    }

    pub fn delete_ui_preset(&self, id: &str) -> Result<()> {
        let path = format!("/api/ui/presets/{}", encode_path_segment(id));
        let _: serde_json::Value = self.delete_json(&path)?;
        Ok(())
    }

    pub fn list_ui_snapshots(
        &self,
        project_id: Option<&str>,
        file: Option<&str>,
    ) -> Result<Vec<UiSnapshot>> {
        let mut qs = Vec::new();
        if let Some(pid) = project_id {
            qs.push(format!("projectId={}", encode_path_segment(pid)));
        }
        if let Some(f) = file {
            qs.push(format!("file={}", encode_path_segment(f)));
        }
        let path = if qs.is_empty() {
            "/api/ui/snapshots".to_string()
        } else {
            format!("/api/ui/snapshots?{}", qs.join("&"))
        };
        let resp: UiSnapshotListResponse = self.get_json(&path)?;
        Ok(resp.snapshots)
    }

    pub fn save_ui_snapshot(&self, body: &serde_json::Value) -> Result<UiSnapshot> {
        self.post_json("/api/ui/snapshots", body)
    }

    #[allow(dead_code)]
    pub fn update_ui_snapshot(&self, id: &str, body: &serde_json::Value) -> Result<UiSnapshot> {
        let path = format!("/api/ui/snapshots/{}", encode_path_segment(id));
        self.patch_json(&path, body)
    }

    #[allow(dead_code)]
    pub fn delete_ui_snapshot(&self, id: &str) -> Result<()> {
        let path = format!("/api/ui/snapshots/{}", encode_path_segment(id));
        let _: serde_json::Value = self.delete_json(&path)?;
        Ok(())
    }

    pub fn workspace(&self) -> Result<WorkspaceInfo> {
        self.get_json("/api/workspace")
    }

    pub fn workspaces(&self) -> Result<Vec<WorkspaceRecord>> {
        self.get_json("/api/workspaces")
    }

    pub fn switch_workspace(&self, id: &str) -> Result<serde_json::Value> {
        self.post_json("/api/workspace", &serde_json::json!({ "id": id }))
    }

    pub fn create_workspace(&self, name: &str) -> Result<serde_json::Value> {
        self.post_json(
            "/api/workspaces/create",
            &serde_json::json!({ "name": name }),
        )
    }

    pub fn remove_workspace(&self, id: &str) -> Result<serde_json::Value> {
        self.post_json(
            "/api/workspaces/remove",
            &serde_json::json!({ "id": id }),
        )
    }

    pub fn add_project(
        &self,
        root: &str,
        path: &str,
        name: Option<&str>,
        parent_dir: Option<&str>,
        create: bool,
    ) -> Result<serde_json::Value> {
        let mut body =
            serde_json::json!({ "root": root, "path": path, "scan": !create, "create": create });
        if let Some(n) = name.filter(|s| !s.trim().is_empty()) {
            body["name"] = serde_json::json!(n.trim());
        }
        if let Some(parent) = parent_dir.filter(|s| !s.trim().is_empty()) {
            body["parentDir"] = serde_json::json!(parent.trim());
        }
        self.post_json("/api/projects", &body)
    }

    pub fn discover_projects(&self, root: &str, path: &str) -> Result<DiscoveryResult> {
        self.post_json(
            "/api/projects/discover",
            &serde_json::json!({ "root": root, "path": path }),
        )
    }

    pub fn add_projects_batch(
        &self,
        root: &str,
        projects: &[BatchProjectItem],
    ) -> Result<serde_json::Value> {
        self.post_json(
            "/api/projects/batch",
            &serde_json::json!({ "root": root, "scan": true, "projects": projects }),
        )
    }

    pub fn remove_project(&self, id: &str) -> Result<serde_json::Value> {
        self.post_json("/api/projects/remove", &serde_json::json!({ "id": id }))
    }

    pub fn project_files(&self, project_id: &str, dir: &str) -> Result<ProjectFilesResponse> {
        let mut path = format!("/api/projects/{}/files", encode_path_segment(project_id));
        if !dir.is_empty() {
            path.push_str(&format!("?dir={}", encode_path_segment(dir)));
        }
        self.get_json(&path)
    }

    pub fn project_file(&self, project_id: &str, rel_path: &str) -> Result<ProjectFileContent> {
        let path = format!(
            "/api/projects/{}/file?path={}",
            encode_path_segment(project_id),
            encode_path_segment(rel_path)
        );
        self.get_json(&path)
    }

    pub fn pick_directory(&self) -> Result<Option<String>> {
        let url = format!("{}/api/pick/directory", self.base_url);
        let picker_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(120))
            .build();
        let resp = picker_agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string("{}")
            .map_err(|e| anyhow!("POST {url} failed: {e}"))?;
        let text = resp
            .into_string()
            .with_context(|| format!("read response body from {url}"))?;
        let val: serde_json::Value =
            serde_json::from_str(&text).with_context(|| format!("decode JSON from {url}"))?;
        if let Some(error) = val["error"].as_str() {
            anyhow::bail!("{error}");
        }
        if val["cancelled"].as_bool().unwrap_or(false) {
            return Ok(None);
        }
        Ok(val["path"]
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()))
    }

    #[allow(dead_code)]
    pub fn scan(&self) -> Result<serde_json::Value> {
        self.post_json("/api/scan", &serde_json::json!({}))
    }

    pub fn facts(&self) -> Result<FactsSnapshot> {
        self.get_json("/api/facts?workbench=1")
    }

    pub fn relations(&self, center_id: &str) -> Result<RelationView> {
        let encoded = encode_path_segment(center_id);
        self.get_json(&format!("/api/relations/{encoded}"))
    }

    pub fn unit_detail(&self, unit_id: &str) -> Result<UnitDetail> {
        let encoded = encode_path_segment(unit_id);
        self.get_json(&format!("/api/units/{encoded}"))
    }

    /// Spawns a background SSE listener for `/api/events` (`workspace-changed`).
    pub fn spawn_sse_listener(&self, stop: Arc<AtomicBool>) -> mpsc::Receiver<ServerEvent> {
        let (tx, rx) = mpsc::channel();
        let url = format!("{}/api/events", self.base_url);
        std::thread::spawn(move || {
            let sse_agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(3))
                .build();
            let mut reconnect = false;
            while !stop.load(Ordering::Relaxed) {
                match sse_agent
                    .get(&url)
                    .set("Accept", "text/event-stream")
                    .call()
                {
                    Ok(resp) => {
                        if reconnect && tx.send(ServerEvent::Reconnected).is_err() {
                            return;
                        }
                        let reader = BufReader::new(resp.into_reader());
                        let mut event_name = String::new();
                        for line in reader.lines() {
                            if stop.load(Ordering::Relaxed) {
                                return;
                            }
                            match line {
                                Ok(line) => {
                                    if let Some(ev) = line.strip_prefix("event:") {
                                        event_name = ev.trim().to_string();
                                    } else if line.is_empty() {
                                        if event_name == "workspace-changed" {
                                            let _ = tx.send(ServerEvent::WorkspaceChanged);
                                        }
                                        event_name.clear();
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    }
                    Err(_) => {}
                }
                reconnect = true;
                if tx.send(ServerEvent::Disconnected).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        rx
    }
}

/// Percent-encode a single URL path segment (handles `:`, `#`, `/`, `@`, spaces, UTF-8).
pub fn encode_path_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for byte in input.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

static MANAGED_SERVER: OnceLock<Mutex<Option<Child>>> = OnceLock::new();

fn managed_server_slot() -> &'static Mutex<Option<Child>> {
    MANAGED_SERVER.get_or_init(|| Mutex::new(None))
}

fn resolve_local_server_binary() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // 1. Packaged sidecar next to the desktop executable (`bin/codial(.exe)` or sibling `codial(.exe)`).
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        #[cfg(windows)]
        {
            candidates.push(exe_dir.join("bin").join("codial.exe"));
            candidates.push(exe_dir.join("codial.exe"));
        }
        #[cfg(not(windows))]
        {
            candidates.push(exe_dir.join("bin").join("codial"));
            candidates.push(exe_dir.join("codial"));
        }
    }

    // 2. Local development builds inside the repository.
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("server/target/release/codial.exe"));
        candidates.push(cwd.join("server/target/debug/codial.exe"));
        candidates.push(cwd.join("server/target/release/codial"));
        candidates.push(cwd.join("server/target/debug/codial"));
        if let Some(parent) = cwd.parent().and_then(|p| p.parent()) {
            candidates.push(parent.join("server/target/release/codial.exe"));
            candidates.push(parent.join("server/target/debug/codial.exe"));
            candidates.push(parent.join("server/target/release/codial"));
            candidates.push(parent.join("server/target/debug/codial"));
        }
    }

    candidates
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("codial"))
}

fn local_server_socket_addr() -> Option<SocketAddr> {
    let url = std::env::var("CODIAL_SERVER_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SERVER_URL.to_string());
    let rest = url
        .trim()
        .strip_prefix("http://")
        .or_else(|| url.trim().strip_prefix("https://"))?;
    let host_port = rest.split('/').next()?;
    let (host, port_str) = host_port.rsplit_once(':')?;
    let port: u16 = port_str.parse().ok()?;
    match host {
        "127.0.0.1" | "localhost" => Some(SocketAddr::from(([127, 0, 0, 1], port))),
        _ => None,
    }
}

fn is_port_listening(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

/// Best-effort launcher for an existing local `codial` server binary without modifying server code.
pub fn try_launch_local_server() -> Result<String> {
    let mut guard = managed_server_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(child) = guard.as_mut() {
        if matches!(child.try_wait(), Ok(None)) {
            return Ok("codial (already running)".to_string());
        }
        *guard = None;
    }

    let bin = resolve_local_server_binary();
    let display = bin.display().to_string();
    let mut cmd = Command::new(&bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .with_context(|| format!("failed to start local codial server ({display})"))?;
    *guard = Some(child);
    Ok(display)
}

/// Ensures the local `codial` sidecar server is running on startup when targeting localhost.
pub fn ensure_local_server_running() {
    let Some(addr) = local_server_socket_addr() else {
        return;
    };
    if is_port_listening(addr) {
        return;
    }
    if try_launch_local_server().is_err() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if is_port_listening(addr) {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// Terminates the local `codial` sidecar process if it was launched by this desktop instance.
pub fn shutdown_managed_server() {
    let mut guard = managed_server_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(mut child) = guard.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
#[ignore = "requires a running Codial server with a scanned project"]
fn live_workbench() -> anyhow::Result<()> {
    let client = CodialClient::from_env();
    client.health()?;
    let ws = client.workspace()?;
    let facts = client.facts()?;
    let board = facts.workbench.as_ref().expect("missing workbench");
    assert_eq!(board.modules.len(), facts.domains.domains.len());
    let ids: std::collections::HashSet<_> = board
        .modules
        .iter()
        .flat_map(|m| m.features.iter().map(|f| &f.id))
        .collect();
    assert!(
        board
            .edges
            .iter()
            .all(|e| ids.contains(&e.from) && ids.contains(&e.to))
    );
    println!("{} workbench edges", board.edges.len());
    let projects =
        crate::domain::project_tree::build_project_tree(&ws.workspace.unwrap().projects, &facts);
    let mut total = 0;
    for m in &facts.domains.domains {
        if let Ok(view) = client.relations(&format!("module:{}", m.id)) {
            if !view.feature_focus.is_empty() {
                assert!(
                    m.chain_ids
                        .iter()
                        .any(|c| view.feature_focus.contains_key(&c.chain_id))
                );
                total += 1;
                break;
            }
        }
    }
    println!(
        "{} projects, {} units, {} chains, {} modules, {} focused module tested",
        projects.len(),
        facts.units.len(),
        facts.functional_chains.len(),
        facts.domains.domains.len(),
        total
    );
    client.unit_detail(&facts.units[0].id)?;
    client.relations(&facts.units[0].id)?;
    Ok(())
}
pub mod acp;

#[test]
fn workspace_reports_server_error_only_for_structured_responses() {
    assert_eq!(
        api_error_message("/api/workspace", r#"{"error":"工作区配置无效"}"#).as_deref(),
        Some("工作区配置无效")
    );
    assert_eq!(api_error_message("/api/workspaces", "Bad Request"), None);
}
