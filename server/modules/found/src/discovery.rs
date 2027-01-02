use crate::config::WorkspaceConfig;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SCAN_DEPTH: usize = 3;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".github",
    ".gitlab",
    ".vscode",
    ".idea",
    ".codial",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "bin",
    "obj",
    "vendor",
    "venv",
    ".venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".next",
    ".nuxt",
    "coverage",
    "docs",
    "doc",
    "old-docs",
    "k8s",
    "kubernetes",
    "kubernetes-manifests",
    "helm",
    "helm-chart",
    "terraform",
    "istio-manifests",
    "kustomize",
    "deployment",
    "deployments",
    "deploy",
    "scripts",
    "script",
    "hack",
    "jenkins-ci",
    "ci",
    "image",
    "images",
    "protos",
    "proto",
    "dcos",
    "openshift",
    "swarm",
    "release",
    "testdata",
    "fixtures",
    "e2e",
    "tests",
    "test",
    "examples",
    "example",
    "samples",
    "sample",
    "benchmarks",
    "load-gen",
    "loadgenerator",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredProject {
    pub path: String,
    pub relative_path: String,
    pub name: String,
    pub stacks: Vec<String>,
    pub signals: Vec<String>,
    pub kind: String,
    pub recommended: bool,
    pub already_imported: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResult {
    pub root: String,
    pub mode: String,
    pub candidates: Vec<DiscoveredProject>,
}

#[derive(Default)]
struct CandidateSeed {
    suggested_name: Option<String>,
    signals: BTreeSet<String>,
    from_compose: bool,
}

fn resolve_input_dir(raw: &str) -> Result<PathBuf> {
    let raw = raw.trim();
    ensure!(!raw.is_empty(), "工程目录路径不能为空");
    let path = if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
        std::env::home_dir()
            .context("找不到用户主目录")?
            .join(raw.get(2..).unwrap_or_default())
    } else {
        std::path::absolute(raw)?
    };
    ensure!(path.is_dir(), "工程目录不存在：{}", path.display());
    Ok(path.canonicalize()?)
}

fn is_ignored_dir(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    IGNORED_DIRS.iter().any(|&d| d == lower)
}

fn add_seed(
    seeds: &mut BTreeMap<PathBuf, CandidateSeed>,
    root: &Path,
    candidate: PathBuf,
    signal: &str,
    suggested_name: Option<String>,
    from_compose: bool,
) {
    let Ok(canon) = candidate.canonicalize() else {
        return;
    };
    if !canon.is_dir() || canon == root || !canon.starts_with(root) {
        return;
    }
    let entry = seeds.entry(canon).or_default();
    entry.signals.insert(signal.to_owned());
    if from_compose {
        entry.from_compose = true;
        if let Some(name) = suggested_name.filter(|s| !s.trim().is_empty()) {
            entry.suggested_name = Some(name);
        }
    } else if entry.suggested_name.is_none() {
        entry.suggested_name = suggested_name.filter(|s| !s.trim().is_empty());
    }
}

fn strip_yaml_quotes(s: &str) -> &str {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return &line[..i],
            _ => {}
        }
    }
    line
}

fn collect_compose_seeds(root: &Path, seeds: &mut BTreeMap<PathBuf, CandidateSeed>) {
    let candidates = [
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ];
    for file_name in candidates {
        let path = root.join(file_name);
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        parse_compose_content(root, &content, seeds);
    }
}

fn parse_compose_content(root: &Path, content: &str, seeds: &mut BTreeMap<PathBuf, CandidateSeed>) {
    let mut in_services = false;
    let mut service_indent: Option<usize> = None;
    let mut current_service: Option<String> = None;
    let mut build_indent: Option<usize> = None;
    let mut build_context: Option<String> = None;
    let mut build_dockerfile: Option<String> = None;

    let flush_build = |seeds: &mut BTreeMap<PathBuf, CandidateSeed>,
                       svc: &Option<String>,
                       ctx: &mut Option<String>,
                       df: &mut Option<String>| {
        let Some(svc_name) = svc.as_deref() else {
            *ctx = None;
            *df = None;
            return;
        };
        let target = match (ctx.take(), df.take()) {
            (Some(c), Some(d)) => {
                let ctx_path = root.join(&c);
                let ctx_is_root = ctx_path
                    .canonicalize()
                    .ok()
                    .is_some_and(|p| p == root);
                if ctx_is_root {
                    let df_path = root.join(&d);
                    df_path.parent().map(Path::to_path_buf)
                } else {
                    Some(ctx_path)
                }
            }
            (Some(c), None) => Some(root.join(c)),
            (None, Some(d)) => root.join(d).parent().map(Path::to_path_buf),
            (None, None) => None,
        };
        if let Some(dir) = target {
            add_seed(seeds, root, dir, "compose", Some(svc_name.to_owned()), true);
        }
    };

    for raw_line in content.lines() {
        let line = strip_yaml_comment(raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();

        if indent == 0 {
            flush_build(seeds, &current_service, &mut build_context, &mut build_dockerfile);
            current_service = None;
            build_indent = None;
            in_services = trimmed == "services:" || trimmed.starts_with("services:");
            service_indent = None;
            continue;
        }
        if !in_services {
            continue;
        }

        if let Some(bi) = build_indent {
            if indent <= bi {
                flush_build(seeds, &current_service, &mut build_context, &mut build_dockerfile);
                build_indent = None;
            } else {
                if let Some(rest) = trimmed.strip_prefix("context:") {
                    let val = strip_yaml_quotes(rest);
                    if !val.is_empty() && !val.contains("${") {
                        build_context = Some(val.to_owned());
                    }
                } else if let Some(rest) = trimmed.strip_prefix("dockerfile:") {
                    let val = strip_yaml_quotes(rest);
                    if !val.is_empty() && !val.contains("${") {
                        build_dockerfile = Some(val.to_owned());
                    }
                }
                continue;
            }
        }

        if service_indent.is_none() && trimmed.ends_with(':') && !trimmed.starts_with('-') {
            service_indent = Some(indent);
        }

        if Some(indent) == service_indent {
            flush_build(seeds, &current_service, &mut build_context, &mut build_dockerfile);
            build_indent = None;
            if let Some(key) = trimmed.strip_suffix(':') {
                let key = strip_yaml_quotes(key);
                if !key.is_empty() && !key.starts_with("x-") {
                    current_service = Some(key.to_owned());
                } else {
                    current_service = None;
                }
            }
            continue;
        }

        if current_service.is_some() {
            if let Some(rest) = trimmed.strip_prefix("build:") {
                let val = strip_yaml_quotes(rest);
                if val.is_empty() {
                    build_indent = Some(indent);
                } else if !val.contains("${") {
                    build_context = Some(val.to_owned());
                    flush_build(seeds, &current_service, &mut build_context, &mut build_dockerfile);
                }
            }
        }
    }
    flush_build(seeds, &current_service, &mut build_context, &mut build_dockerfile);
}

fn expand_glob_pattern(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let clean = pattern
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    if clean.is_empty() || clean.starts_with('!') {
        return vec![];
    }
    if let Some(prefix) = clean.strip_suffix("/*") {
        let base = if prefix.is_empty() {
            root.to_path_buf()
        } else {
            root.join(prefix)
        };
        let Ok(rd) = fs::read_dir(&base) else {
            return vec![];
        };
        return rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
    }
    if clean.contains('*') {
        return vec![];
    }
    let path = root.join(clean);
    if path.is_dir() {
        vec![path]
    } else {
        vec![]
    }
}

fn collect_workspace_manifest_seeds(root: &Path, seeds: &mut BTreeMap<PathBuf, CandidateSeed>) {
    // 1. Maven pom.xml <modules>
    if let Ok(pom) = fs::read_to_string(root.join("pom.xml")) {
        if let Some(start) = pom.find("<modules>") {
            if let Some(end) = pom[start..].find("</modules>") {
                let block = &pom[start..start + end];
                let mut rest = block;
                while let Some(s) = rest.find("<module>") {
                    let after = &rest[s + 8..];
                    let Some(e) = after.find("</module>") else {
                        break;
                    };
                    let module = after[..e].trim();
                    if !module.is_empty() {
                        add_seed(seeds, root, root.join(module), "maven-module", None, false);
                    }
                    rest = &after[e + 9..];
                }
            }
        }
    }

    // 2. package.json workspaces
    if let Ok(raw) = fs::read_to_string(root.join("package.json")) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            let patterns: Vec<&str> = match &val["workspaces"] {
                serde_json::Value::Array(arr) => arr.iter().filter_map(|v| v.as_str()).collect(),
                serde_json::Value::Object(obj) => obj
                    .get("packages")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
                    .unwrap_or_default(),
                _ => vec![],
            };
            for pat in patterns {
                for dir in expand_glob_pattern(root, pat) {
                    add_seed(seeds, root, dir, "npm-workspace", None, false);
                }
            }
        }
    }

    // 3. pnpm-workspace.yaml
    if let Ok(raw) = fs::read_to_string(root.join("pnpm-workspace.yaml")) {
        let mut in_packages = false;
        for line in raw.lines() {
            let t = strip_yaml_comment(line).trim();
            if t.starts_with("packages:") {
                in_packages = true;
                continue;
            }
            if in_packages {
                if let Some(item) = t.strip_prefix('-') {
                    let pat = strip_yaml_quotes(item);
                    for dir in expand_glob_pattern(root, pat) {
                        add_seed(seeds, root, dir, "pnpm-workspace", None, false);
                    }
                } else if !t.is_empty() && !line.starts_with(' ') && !line.starts_with('\t') {
                    in_packages = false;
                }
            }
        }
    }

    // 4. Cargo.toml [workspace] members
    if let Ok(raw) = fs::read_to_string(root.join("Cargo.toml")) {
        let mut in_workspace = false;
        let mut in_members = false;
        let mut buf = String::new();
        for line in raw.lines() {
            let t = line.split('#').next().unwrap_or("").trim();
            if t.starts_with('[') {
                in_workspace = t == "[workspace]";
                in_members = false;
                continue;
            }
            if !in_workspace {
                continue;
            }
            if t.starts_with("members") && t.contains('=') {
                if let Some(pos) = t.find('[') {
                    in_members = true;
                    buf.push_str(&t[pos + 1..]);
                }
            } else if in_members {
                buf.push(' ');
                buf.push_str(t);
            }
            if in_members && buf.contains(']') {
                if let Some(end) = buf.find(']') {
                    let slice = &buf[..end];
                    for part in slice.split(',') {
                        let pat = strip_yaml_quotes(part);
                        for dir in expand_glob_pattern(root, pat) {
                            add_seed(seeds, root, dir, "cargo-workspace", None, false);
                        }
                    }
                }
                in_members = false;
                buf.clear();
            }
        }
    }

    // 5. go.work
    if let Ok(raw) = fs::read_to_string(root.join("go.work")) {
        let mut in_use = false;
        for line in raw.lines() {
            let t = line.split("//").next().unwrap_or("").trim();
            if t.starts_with("use (") || t == "use(" {
                in_use = true;
                continue;
            }
            if in_use {
                if t == ")" {
                    in_use = false;
                    continue;
                }
                let pat = strip_yaml_quotes(t);
                if !pat.is_empty() {
                    add_seed(seeds, root, root.join(pat), "go-workspace", None, false);
                }
            } else if let Some(rest) = t.strip_prefix("use ") {
                let pat = strip_yaml_quotes(rest);
                if !pat.is_empty() {
                    add_seed(seeds, root, root.join(pat), "go-workspace", None, false);
                }
            }
        }
    }
}

fn detect_dir_manifests(dir: &Path) -> Vec<&'static str> {
    let mut found = Vec::new();
    let checks: &[(&str, &str)] = &[
        ("pom.xml", "pom.xml"),
        ("build.gradle", "build.gradle"),
        ("build.gradle.kts", "build.gradle.kts"),
        ("package.json", "package.json"),
        ("go.mod", "go.mod"),
        ("Cargo.toml", "Cargo.toml"),
        ("pyproject.toml", "pyproject.toml"),
        ("setup.py", "setup.py"),
        ("requirements.txt", "requirements.txt"),
        ("composer.json", "composer.json"),
    ];
    for &(file, label) in checks {
        if dir.join(file).is_file() {
            found.push(label);
        }
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("csproj") {
                found.push("csproj");
                break;
            }
        }
    }
    found
}

fn is_workspace_container(dir: &Path) -> bool {
    if let Ok(pom) = fs::read_to_string(dir.join("pom.xml")) {
        if pom.contains("<modules>") {
            return true;
        }
    }
    if let Ok(cargo) = fs::read_to_string(dir.join("Cargo.toml")) {
        if cargo.contains("[workspace]") {
            return true;
        }
    }
    if let Ok(pkg) = fs::read_to_string(dir.join("package.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&pkg) {
            if v.get("workspaces").is_some() {
                return true;
            }
        }
    }
    dir.join("pnpm-workspace.yaml").is_file() || dir.join("go.work").is_file()
}

fn scan_manifest_dirs(
    root: &Path,
    dir: &Path,
    depth: usize,
    seeds: &mut BTreeMap<PathBuf, CandidateSeed>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut subdirs: Vec<PathBuf> = rd
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if is_ignored_dir(&name) {
                return None;
            }
            Some(e.path())
        })
        .collect();
    subdirs.sort();

    for sub in subdirs {
        let manifests = detect_dir_manifests(&sub);
        if !manifests.is_empty() {
            if is_workspace_container(&sub) {
                // Descend into nested workspace containers instead of stopping at wrapper.
                scan_manifest_dirs(root, &sub, depth + 1, seeds);
            } else {
                for m in manifests {
                    add_seed(seeds, root, sub.clone(), m, None, false);
                }
            }
        } else {
            scan_manifest_dirs(root, &sub, depth + 1, seeds);
        }
    }
}

fn derive_display_name(rel: &str, dir: &Path) -> String {
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    let generic = ["src", "html", "app", "public", "webroot", "source"];
    if let Some(&last) = parts.last() {
        if generic.contains(&last.to_ascii_lowercase().as_str()) && parts.len() >= 2 {
            let parent = parts[parts.len() - 2];
            if !generic.contains(&parent.to_ascii_lowercase().as_str()) {
                return parent.to_owned();
            }
        }
        return last.to_owned();
    }
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel.to_owned())
}

fn is_library_name(rel_path: &str, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let exact = [
        "common",
        "shared",
        "lib",
        "libs",
        "types",
        "sdk",
        "proto",
        "protos",
        "utils",
        "util",
        "model",
        "models",
        "core",
    ];
    if exact.iter().any(|&k| lower == k) {
        return true;
    }
    let suffixes = [
        "-common",
        "_common",
        "-shared",
        "_shared",
        "-lib",
        "_lib",
        "-libs",
        "-types",
        "-sdk",
        "-proto",
        "-protos",
        "-model",
        "-models",
    ];
    if suffixes.iter().any(|s| lower.ends_with(s)) {
        return true;
    }
    rel_path
        .split('/')
        .any(|seg| matches!(seg.to_ascii_lowercase().as_str(), "libs" | "shared" | "common"))
}

pub fn discover_projects(
    workspace_root: &Path,
    existing: &WorkspaceConfig,
    raw_dir: &str,
    detect_stacks: impl Fn(&Path) -> Result<Vec<String>>,
) -> Result<DiscoveryResult> {
    let root = resolve_input_dir(raw_dir)?;

    let existing_paths: HashSet<PathBuf> = existing
        .projects
        .iter()
        .filter_map(|p| workspace_root.join(&p.path).canonicalize().ok())
        .collect();

    let mut seeds = BTreeMap::<PathBuf, CandidateSeed>::new();
    collect_compose_seeds(&root, &mut seeds);
    collect_workspace_manifest_seeds(&root, &mut seeds);
    scan_manifest_dirs(&root, &root, 1, &mut seeds);

    // Drop any parent seed that strictly encloses another seed (keeps leaf services).
    let all_paths: Vec<PathBuf> = seeds.keys().cloned().collect();
    seeds.retain(|p, _| !all_paths.iter().any(|other| other != p && other.starts_with(p)));

    let mut candidates = Vec::new();
    for (dir, seed) in seeds {
        let Ok(stacks) = detect_stacks(&dir) else {
            continue;
        };
        if stacks.is_empty() {
            continue;
        }
        let rel = dir
            .strip_prefix(&root)
            .unwrap_or(&dir)
            .to_string_lossy()
            .replace('\\', "/");
        let name = seed
            .suggested_name
            .unwrap_or_else(|| derive_display_name(&rel, &dir));
        let library = !seed.from_compose && is_library_name(&rel, &name);
        let already_imported = existing_paths.contains(&dir);
        candidates.push(DiscoveredProject {
            path: dir.to_string_lossy().into_owned(),
            relative_path: rel,
            name,
            stacks,
            signals: seed.signals.into_iter().collect(),
            kind: if library {
                "library".to_owned()
            } else {
                "service".to_owned()
            },
            recommended: !library && !already_imported,
            already_imported,
        });
    }

    candidates.sort_by(|a, b| {
        a.already_imported
            .cmp(&b.already_imported)
            .then_with(|| b.recommended.cmp(&a.recommended))
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });

    let mode = if candidates.len() >= 2 {
        "multi".to_owned()
    } else {
        "single".to_owned()
    };

    Ok(DiscoveryResult {
        root: root.to_string_lossy().into_owned(),
        mode,
        candidates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ProjectConfig, ProjectId};
    use tempfile::TempDir;

    fn empty_ws() -> WorkspaceConfig {
        WorkspaceConfig {
            name: "demo".into(),
            projects: vec![],
            extra: Default::default(),
        }
    }

    fn write(path: PathBuf, body: &str) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, body).unwrap();
    }

    fn fake_detect(dir: &Path) -> Result<Vec<String>> {
        let mut out = Vec::new();
        if dir.join("package.json").is_file() {
            out.push("javascript".into());
        }
        if dir.join("pom.xml").is_file() {
            out.push("java".into());
        }
        if dir.join("go.mod").is_file() {
            out.push("go".into());
        }
        if dir.join("requirements.txt").is_file() {
            out.push("python".into());
        }
        Ok(out)
    }

    #[test]
    fn discovers_compose_and_filters_infra_without_code() {
        let tmp = TempDir::new().unwrap();
        write(
            tmp.path().join("docker-compose.yaml"),
            r#"
services:
  web:
    build: ./web
  cart:
    build:
      context: ./cart
  mongo:
    build: ./mongo
"#,
        );
        write(tmp.path().join("web/package.json"), "{}");
        write(tmp.path().join("cart/package.json"), "{}");
        write(tmp.path().join("mongo/Dockerfile"), "FROM mongo:7");

        let ws = empty_ws();
        let res = discover_projects(tmp.path(), &ws, tmp.path().to_str().unwrap(), fake_detect)
            .unwrap();
        assert_eq!(res.mode, "multi");
        let names: Vec<_> = res.candidates.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["cart", "web"]);
        assert!(res.candidates.iter().all(|c| c.recommended));
    }

    #[test]
    fn discovers_nested_src_services_and_marks_libraries() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path().join("package.json"), r#"{"name":"root-tools"}"#);
        write(tmp.path().join("src/frontend/package.json"), "{}");
        write(tmp.path().join("src/checkout/go.mod"), "module checkout");
        write(tmp.path().join("src/ts-common/pom.xml"), "<project/>");

        let ws = empty_ws();
        let res = discover_projects(tmp.path(), &ws, tmp.path().to_str().unwrap(), fake_detect)
            .unwrap();
        assert_eq!(res.mode, "multi");
        assert_eq!(res.candidates.len(), 3);
        let common = res
            .candidates
            .iter()
            .find(|c| c.name == "ts-common")
            .unwrap();
        assert_eq!(common.kind, "library");
        assert!(!common.recommended);
    }

    #[test]
    fn marks_already_imported_projects() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path().join("frontend/package.json"), "{}");
        write(tmp.path().join("backend/pom.xml"), "<project/>");

        let mut ws = empty_ws();
        ws.projects.push(ProjectConfig {
            id: ProjectId("frontend".into()),
            name: Some("frontend".into()),
            path: tmp.path().join("frontend"),
            scan: None,
            extra: Default::default(),
        });

        let res = discover_projects(tmp.path(), &ws, tmp.path().to_str().unwrap(), fake_detect)
            .unwrap();
        assert_eq!(res.mode, "multi");
        let fe = res.candidates.iter().find(|c| c.name == "frontend").unwrap();
        let be = res.candidates.iter().find(|c| c.name == "backend").unwrap();
        assert!(fe.already_imported);
        assert!(!fe.recommended);
        assert!(!be.already_imported);
        assert!(be.recommended);
    }

    #[test]
    fn single_project_returns_single_mode() {
        let tmp = TempDir::new().unwrap();
        write(tmp.path().join("package.json"), "{}");
        write(tmp.path().join("src/index.js"), "console.log(1)");

        let ws = empty_ws();
        let res = discover_projects(tmp.path(), &ws, tmp.path().to_str().unwrap(), fake_detect)
            .unwrap();
        assert_eq!(res.mode, "single");
    }

    #[test]
    fn generic_leaf_dir_uses_parent_display_name() {
        assert_eq!(
            derive_display_name("src/cartservice/src", Path::new("src/cartservice/src")),
            "cartservice"
        );
        assert_eq!(
            derive_display_name("ratings/html", Path::new("ratings/html")),
            "ratings"
        );
        assert_eq!(
            derive_display_name("src/frontend", Path::new("src/frontend")),
            "frontend"
        );
    }
}
