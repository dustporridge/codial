use super::{run_blocking, try_lock_mutation, ApiError, App, Response};
use crate::{
    contract::{
        AddProject, BatchAddProjects, DiscoverProjects, RemoveProject, WorkspaceProject,
    },
    projects::{self as app_projects, Change},
    query::{items, matching, Filters},
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/projects", get(projects).post(add_project))
        .route("/api/projects/discover", post(discover_projects))
        .route("/api/projects/batch", post(add_projects_batch))
        .route("/api/projects/remove", post(remove_project))
        .route("/api/projects/{id}/units", get(project_units))
        .route("/api/projects/{id}/profile", get(project_profile))
        .route("/api/projects/{id}/files", get(project_files))
        .route("/api/projects/{id}/file", get(project_file))
        .route("/api/scan", post(scan))
}

#[utoipa::path(get, path="/api/projects",responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn projects(State(app): State<App>) -> Json<Value> {
    Json(json!(app.current.read().await.0.projects))
}

#[utoipa::path(post, path="/api/projects",request_body=AddProject,responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn add_project(State(app): State<App>, Json(input): Json<AddProject>) -> Response {
    let change = if input.create {
        let parent_dir = input
            .parent_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        Change::Create {
            name: input.path,
            parent_dir,
        }
    } else {
        Change::Add(app_projects::AddProject {
            path: input.path,
            id: input.id,
            name: input.name,
            stacks: input.stacks,
        })
    };
    update(app, change, input.scan, input.root).await
}

#[utoipa::path(post, path="/api/projects/remove",request_body=RemoveProject,responses((status=200,body=[WorkspaceProject])))]
pub(crate) async fn remove_project(
    State(app): State<App>,
    Json(input): Json<RemoveProject>,
) -> Response {
    update(
        app,
        Change::Remove(app_projects::RemoveProject { id: input.id }),
        false,
        None,
    )
    .await
}

pub(crate) async fn discover_projects(
    State(app): State<App>,
    Json(input): Json<DiscoverProjects>,
) -> Response {
    run_blocking("Project discovery failed", move || {
        let (ws, _) = app.current.blocking_read().clone();
        if input
            .root
            .as_deref()
            .is_some_and(|r| r != ws.root.to_string_lossy())
        {
            return Err(super::error(StatusCode::CONFLICT, "工作区已切换，请刷新"));
        }
        let result = ws
            .discover_projects(&input.path)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        Ok(Json(json!(result)))
    })
    .await
}

pub(crate) async fn add_projects_batch(
    State(app): State<App>,
    Json(input): Json<BatchAddProjects>,
) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("Batch project import failed", move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        if input
            .root
            .as_deref()
            .is_some_and(|r| r != ws.root.to_string_lossy())
        {
            return Err(super::error(StatusCode::CONFLICT, "工作区已切换，请刷新"));
        }
        let items: Vec<app_projects::AddProject> = input
            .projects
            .into_iter()
            .map(|p| app_projects::AddProject {
                path: p.path,
                id: p.id,
                name: p.name,
                stacks: p.stacks,
            })
            .collect();
        let (next, scanned) = ws
            .import_projects(items, input.scan)
            .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
        let data = match scanned {
            Some(facts) => facts,
            None => {
                let mut data = (*facts).clone();
                next.reconcile(&mut data);
                codial_app::workflows::derive_views(&mut data, &next.config);
                data
            }
        };
        let projects = json!(next.projects);
        *app.current.blocking_write() = (Arc::new(next), Arc::new(data));
        app.changes.send_replace(());
        Ok(Json(projects))
    })
    .await
}

async fn update(app: App, change: Change, scan: bool, root: Option<String>) -> Response {
    let guard = try_lock_mutation(&app, "Workspace is busy")?;
    run_blocking("Project update failed", move || {
        let _guard = guard;
        let (ws, facts) = app.current.blocking_read().clone();
        if root
            .as_deref()
            .is_some_and(|r| r != ws.root.to_string_lossy())
        {
            return Err(super::error(StatusCode::CONFLICT, "工作区已切换，请刷新"));
        }
        let (next, data) = match change {
            Change::Add(input) if scan => ws
                .import_project(input)
                .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?,
            change => {
                let next = ws
                    .update_projects(change)
                    .map_err(|e| ApiError::from_anyhow(StatusCode::BAD_REQUEST, e))?;
                let mut data = (*facts).clone();
                next.reconcile(&mut data);
                codial_app::workflows::derive_views(&mut data, &next.config);
                (next, data)
            }
        };
        let projects = json!(next.projects);
        *app.current.blocking_write() = (Arc::new(next), Arc::new(data));
        app.changes.send_replace(());
        Ok(Json(projects))
    })
    .await
}

async fn project_profile(State(app): State<App>, Path(id): Path<String>) -> Response {
    let (ws, data) = app.current.read().await.clone();
    ws.inspect(
        "project-profile",
        &Filters::from([("projectId".into(), id)]),
        &data,
    )
    .map(Json)
    .map_err(|e| ApiError::from_anyhow(StatusCode::NOT_FOUND, e))
}

#[utoipa::path(get, path="/api/projects/{id}/units",params(("id"=String,Path)),responses((status=200,body=Object)))]
pub(crate) async fn project_units(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(mut q): Query<Filters>,
) -> Response {
    q.insert("projectId".into(), id);
    let page = q
        .get("page")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    let size = q
        .get("pageSize")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 1000);
    let data = app.current.read().await.1.clone();
    let offset = (page - 1).saturating_mul(size);
    let mut total = 0;
    let mut summary = Vec::with_capacity(size);
    for u in matching(&data, "units", &q) {
        total += 1usize;
        if total <= offset || summary.len() >= size {
            continue;
        }
        summary.push(json!({
            "id": u["id"],
            "projectId": u["projectId"],
            "stack": u["stack"],
            "fqn": u["fqn"],
            "file": u["file"],
            "kind": u["kind"],
            "category": u["role"]["category"],
            "layer": u["role"]["layer"],
            "roleSource": u["role"]["roleSource"],
            "methodCount": items(u, "methods").len(),
            "fieldCount": items(u, "fields").len()
        }));
    }
    Ok(Json(json!({ "items": summary, "total": total })))
}

#[utoipa::path(post, path="/api/scan",request_body=Object,responses((status=200,body=Object)))]
pub(crate) async fn scan(State(app): State<App>, Json(options): Json<Value>) -> Response {
    let options = serde_json::from_value(options)
        .map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, format!("{e}")))?;
    let guard = try_lock_mutation(&app, "Scan in progress")?;
    // Publish from the worker even if the HTTP caller disconnects.
    let data = run_blocking("Scan task failed", move || {
        let _guard = guard;
        let ws = app.current.blocking_read().0.clone();
        let started = std::time::Instant::now();
        let mut data = Arc::new(
            ws.scan_with(options)
                .map_err(|e| ApiError::from_anyhow(StatusCode::UNPROCESSABLE_ENTITY, e))?,
        );
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "workspace scan finished"
        );
        super::incremental::publish(
            &ws,
            &app.current.blocking_read().1,
            Arc::make_mut(&mut data),
        );
        app.current.blocking_write().1 = data.clone();
        app.changes.send_replace(());
        Ok(data)
    })
    .await?;
    Ok(Json(data.as_ref().clone()))
}

const IGNORED_TREE_ENTRIES: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".codial",
    ".idea",
    ".vscode",
    ".vs",
    ".gradle",
    ".next",
    ".nuxt",
    ".vite",
    ".turbo",
    ".cache",
    ".venv",
    "venv",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".DS_Store",
    "Thumbs.db",
];

const MAX_SOURCE_FILE_BYTES: usize = 512 * 1024;

#[derive(Debug, Default, serde::Deserialize)]
struct ProjectFilesQuery {
    #[serde(default)]
    dir: String,
}

#[derive(Debug, serde::Deserialize)]
struct ProjectFileQuery {
    path: String,
}

fn resolve_project_subpath(
    project_root: &std::path::Path,
    rel: &str,
) -> Result<(std::path::PathBuf, String), ApiError> {
    let base = std::fs::canonicalize(project_root)
        .map_err(|e| ApiError::new(StatusCode::NOT_FOUND, format!("工程目录不可访问: {e}")))?;
    let trimmed = rel
        .trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .trim_end_matches('/')
        .to_string();
    let mut joined = base.clone();
    let mut norm_parts: Vec<&str> = Vec::new();
    if !trimmed.is_empty() {
        for part in trimmed.split('/') {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." || part.contains(':') {
                return Err(ApiError::new(StatusCode::BAD_REQUEST, "非法路径"));
            }
            joined.push(part);
            norm_parts.push(part);
        }
    }
    let resolved = std::fs::canonicalize(&joined).map_err(|_| {
        ApiError::from(
            codial_shared::CodialError::not_found("路径不存在")
                .with_code("file.not_found", [("path", rel.to_string())]),
        )
    })?;
    if !resolved.starts_with(&base) {
        return Err(ApiError::from(
            codial_shared::CodialError::invalid_input("路径超出工程根目录")
                .with_code("file.path_invalid", []),
        ));
    }
    Ok((resolved, norm_parts.join("/")))
}

fn detect_language(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "vue" => "vue",
        "py" | "pyi" => "python",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" => "cpp",
        "cs" => "csharp",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "xml" | "svg" => "xml",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" | "sass" | "less" => "scss",
        "sql" => "sql",
        "md" | "markdown" => "markdown",
        "sh" | "bash" | "zsh" => "shell",
        "ps1" => "powershell",
        _ => "text",
    }
}

async fn project_files(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<ProjectFilesQuery>,
) -> Response {
    let ws = app.current.read().await.0.clone();
    let project_root = ws
        .projects
        .iter()
        .find(|p| p.id.as_str() == id.as_str())
        .map(|p| p.absolute_path.clone())
        .ok_or_else(|| {
            ApiError::from(
                codial_shared::CodialError::not_found(format!("未找到工程 {id}"))
                    .with_code("project.not_found", [("id", id.clone())]),
            )
        })?;
    let dir = q.dir;
    let project_id = id.clone();
    let payload = run_blocking("list project files failed", move || {
        let (target, norm_dir) = resolve_project_subpath(&project_root, &dir)?;
        if !target.is_dir() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "目标不是目录"));
        }
        let read_dir = std::fs::read_dir(&target)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("读取目录失败: {e}")))?;
        let mut entries = Vec::new();
        for item in read_dir.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if IGNORED_TREE_ENTRIES.contains(&name.as_str()) {
                continue;
            }
            let Ok(ft) = item.file_type() else {
                continue;
            };
            let is_dir = ft.is_dir();
            if !is_dir && !ft.is_file() {
                continue;
            }
            let size = if is_dir {
                0
            } else {
                item.metadata().map(|m| m.len()).unwrap_or(0)
            };
            let rel_path = if norm_dir.is_empty() {
                name.clone()
            } else {
                format!("{norm_dir}/{name}")
            };
            entries.push((is_dir, name.to_ascii_lowercase(), name, rel_path, size));
        }
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let list: Vec<Value> = entries
            .into_iter()
            .map(|(is_dir, _, name, path, size)| {
                json!({
                    "name": name,
                    "path": path,
                    "isDir": is_dir,
                    "size": size,
                })
            })
            .collect();
        Ok(json!({
            "projectId": project_id,
            "dir": norm_dir,
            "entries": list,
        }))
    })
    .await?;
    Ok(Json(payload))
}

async fn project_file(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<ProjectFileQuery>,
) -> Response {
    let ws = app.current.read().await.0.clone();
    let project_root = ws
        .projects
        .iter()
        .find(|p| p.id.as_str() == id.as_str())
        .map(|p| p.absolute_path.clone())
        .ok_or_else(|| {
            ApiError::from(
                codial_shared::CodialError::not_found(format!("未找到工程 {id}"))
                    .with_code("project.not_found", [("id", id.clone())]),
            )
        })?;
    let rel = q.path;
    let project_id = id.clone();
    let payload = run_blocking("read project file failed", move || {
        let (target, norm_path) = resolve_project_subpath(&project_root, &rel)?;
        if !target.is_file() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "目标不是文件"));
        }
        let meta = std::fs::metadata(&target)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("读取文件信息失败: {e}")))?;
        let size = meta.len();
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| norm_path.clone());
        let language = detect_language(&name);

        let mut file = std::fs::File::open(&target)
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("打开文件失败: {e}")))?;
        let to_read = (size as usize).min(MAX_SOURCE_FILE_BYTES + 1);
        let mut buf = vec![0u8; to_read];
        let mut read_total = 0;
        while read_total < to_read {
            let n = std::io::Read::read(&mut file, &mut buf[read_total..]).map_err(|e| {
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("读取文件失败: {e}"))
            })?;
            if n == 0 {
                break;
            }
            read_total += n;
        }
        buf.truncate(read_total);
        let truncated = buf.len() > MAX_SOURCE_FILE_BYTES;
        if truncated {
            buf.truncate(MAX_SOURCE_FILE_BYTES);
        }
        let probe_len = buf.len().min(8192);
        let binary = buf[..probe_len].contains(&0);
        let (content, lines) = if binary {
            (String::new(), 0usize)
        } else {
            let text = String::from_utf8_lossy(&buf).into_owned();
            let line_count = if text.is_empty() {
                0
            } else {
                text.lines().count()
            };
            (text, line_count)
        };
        Ok(json!({
            "projectId": project_id,
            "path": norm_path,
            "name": name,
            "language": language,
            "size": size,
            "lines": lines,
            "truncated": truncated,
            "binary": binary,
            "content": content,
        }))
    })
    .await?;
    Ok(Json(payload))
}
