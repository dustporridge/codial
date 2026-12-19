use crate::{query::items, Workspace};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const LIMIT: u64 = 512 * 1024;
const KINDS: [&str; 5] = ["project", "engineering", "module", "spec", "dev"];
fn digest(s: &str) -> String {
    blake3::hash(s.as_bytes()).to_hex()[..32].to_owned()
}
fn key(s: &str) -> String {
    let label: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(38)
        .collect();
    format!("{}-{}", label, &digest(s)[..16])
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn path(root: &Path, project: &str, module: &str, kind: &str) -> Result<PathBuf> {
    ensure!(!root.as_os_str().is_empty(), "请先打开工作区");
    let mut p = root.to_path_buf();
    let mut parts = vec![".codial".to_owned()];
    if kind != "project" {
        parts.extend(["projects".into(), key(project)]);
        if kind != "engineering" {
            parts.extend(["modules".into(), key(module)])
        }
    }
    ensure!(KINDS.contains(&kind), "未知文档类型");
    parts.push(format!(
        "{}.md",
        if kind == "engineering" {
            "project"
        } else {
            kind
        }
    ));
    for part in parts {
        p.push(part);
        safe(&p)?;
    }
    Ok(p)
}
fn safe(p: &Path) -> Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            ensure!(!m.is_symlink(), "文档路径不能使用链接");
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(m.file_attributes() & 0x400 == 0, "不支持重解析点");
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn read(p: &Path) -> Result<Option<String>> {
    safe(p)?;
    if !p.try_exists()? {
        return Ok(None);
    }
    ensure!(fs::metadata(p)?.len() <= LIMIT, "文档超过 512 KiB");
    Ok(Some(fs::read_to_string(p)?))
}
fn store(p: &Path, body: &str, expected: &str) -> Result<()> {
    ensure!(body.len() <= LIMIT as usize, "文档过大");
    let dir = p.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut f = NamedTempFile::new_in(dir)?;
    f.write_all(body.as_bytes())?;
    f.as_file().sync_all()?;
    let prev = read(p)?;
    ensure!(
        prev.as_deref().map(digest).unwrap_or_default() == expected,
        "文档已变化，请保留草稿并重新加载"
    );
    f.persist(p)?;
    Ok(())
}
fn template(kind: &str, name: &str) -> String {
    match kind{
 "spec"=>format!("---\nstatus: idle\nchange: \n---\n# {name}\n\n## 需求\n\n\n## 验收标准\n\n- [ ] 补充验收标准\n"),
 "dev"=>format!("---\nstatus: idle\nchange: \n---\n# {name}\n\n## 设计\n\n\n## 测试\n\n\n## Tasks\n\n- [ ] 拆分开发任务\n"),
 _=>format!("# {name}\n\n## 概要\n\n\n## 状态\n\n\n## 决策\n\n{}",if kind=="project"{"\n## 契约\n\n"}else{""})
 }
}
fn header<'a>(body: &'a str, key: &str) -> &'a str {
    let mut lines = body.lines();
    if lines.next() != Some("---") {
        return "";
    }
    lines
        .take_while(|l| *l != "---")
        .find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| *k == key)
                .map(|(_, v)| v.trim())
        })
        .unwrap_or("")
}
fn tasks(body: &str) -> Vec<Value> {
    let mut code = false;
    body.lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let l = l.trim_start();
            if l.starts_with("```") || l.starts_with("~~~") {
                code = !code;
                return None;
            }
            if code {
                return None;
            }
            let rest = l.strip_prefix("- [").or_else(|| l.strip_prefix("* ["))?;
            let (mark, title) = rest.split_once("] ")?;
            if !matches!(mark, " " | "x" | "X") {
                return None;
            }
            Some(json!({"line":i,"done":mark!=" ","title":title.trim()}))
        })
        .collect()
}
fn info(body: &str) -> Value {
    let tasks = tasks(body);
    let count = tasks.len();
    let done = tasks.iter().filter(|t| t["done"] == true).count();
    json!({"status":header(body,"status"),"change":header(body,"change"),"completedAt":header(body,"lastCompletedAt"),"tasks":tasks,"total":count,"done":done,
 "title":body.lines().find_map(|l|l.strip_prefix("# ")).unwrap_or("")})
}
fn summary(spec: &Value, dev: &Value) -> Value {
    let active = spec["status"] == "active" || dev["status"] == "active";
    let ready = dev["status"] == "active"
        && dev["total"].as_u64().unwrap_or(0) > 0
        && dev["done"] == dev["total"];
    let verified = ready
        && spec["status"] == "active"
        && spec["total"].as_u64().unwrap_or(0) > 0
        && spec["done"] == spec["total"]
        && spec["change"] == dev["change"]
        && !text(spec, "change").is_empty();
    json!({"status":if !active{"idle"}else if ready{"review"}else{"active"},"title":if spec["status"]=="active"{&spec["title"]}else{&dev["title"]},"done":dev["done"],"total":dev["total"],"verified":verified})
}
pub fn progress(ws: &Workspace, g: &mut Value) {
    for m in g["modules"].as_array_mut().into_iter().flatten() {
        let get = |k| {
            path(&ws.root, text(m, "projectId"), text(m, "id"), k)
                .and_then(|p| read(&p))
                .ok()
                .flatten()
                .map(|s| info(&s))
                .unwrap_or(Value::Null)
        };
        let result = summary(&get("spec"), &get("dev"));
        if result["status"] != "idle" {
            m["progress"] = result;
        }
    }
}
pub fn stamps(
    ws: &Workspace,
    facts: &Value,
) -> BTreeMap<PathBuf, (u64, Option<std::time::SystemTime>)> {
    let mut stamps = BTreeMap::new();
    let mut add = |pid, mid, k| {
        if let Ok(p) = path(&ws.root, pid, mid, k) {
            if let Ok(m) = fs::metadata(&p) {
                stamps.insert(p, (m.len(), m.modified().ok()));
            }
        }
    };
    add("", "", "project");
    for p in &ws.projects {
        add(&p.id.0, "", "engineering");
    }
    for m in items(&facts["domains"], "domains") {
        for k in &KINDS[2..] {
            add(text(m, "projectId"), text(m, "id"), k);
        }
    }
    stamps
}
fn decisions(body: &str) -> &str {
    body.split_once("## 决策")
        .map(|(_, s)| s.split("\n## ").next().unwrap_or("").trim())
        .unwrap_or("")
}

pub fn handle(ws: &Workspace, facts: &Value, op: &str, a: &Value) -> Result<Value> {
    let pid = text(a, "projectId");
    let mid = text(a, "moduleId");
    let project = ws
        .projects
        .iter()
        .find(|p| p.id.0 == pid)
        .context("工程已变化")?;
    let module = items(&facts["domains"], "domains")
        .iter()
        .find(|m| m["projectId"] == pid && m["id"] == mid)
        .context("模块已变化，请刷新")?;
    let name = text(module, "name");
    let root = &ws.root;
    let file = |k: &str| path(root, pid, mid, k);
    let mut docs = json!({});
    let _lock = if matches!(op, "write" | "finish") {
        file("module")?;
        let dir = root.join(".codial");
        fs::create_dir_all(&dir)?;
        let path = dir.join(".spec.lock");
        safe(&path)?;
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        f.try_lock().context("文档正在保存")?;
        Some(f)
    } else {
        None
    };
    for k in KINDS {
        let p = file(k)?;
        let old = read(&p)?;
        let rev = old.as_deref().map(digest).unwrap_or_default();
        let title = match k {
            "project" => &ws.name,
            "engineering" => project.name.as_deref().unwrap_or(pid),
            _ => name,
        };
        let body = old.unwrap_or_else(|| template(k, title));
        docs[k] =
            json!({"revision":rev,"path":p.strip_prefix(root)?,"content":body,"info":info(&body)});
    }
    let report = summary(&docs["spec"]["info"], &docs["dev"]["info"]);
    if op == "write" {
        let k = text(a, "kind");
        let p = file(k)?;
        let body = a["content"].as_str().context("缺少正文")?;
        let rev = a["revision"].as_str().context("缺少文档版本")?;
        ensure!(
            docs[k]["revision"] == rev,
            "文档已变化，请保留草稿并重新加载"
        );
        if matches!(k, "spec" | "dev") {
            let status = header(body, "status");
            ensure!(
                matches!(status, "active" | "idle"),
                "文档头需要 status: active 或 idle"
            );
            if status == "active" {
                let change = header(body, "change");
                ensure!(!change.is_empty(), "请填写 change 需求标识");
                for other in ["spec", "dev"] {
                    let meta = &docs[other]["info"];
                    ensure!(
                        meta["status"] != "active" || meta["change"] == change,
                        "当前模块已有进行中的需求，请沿用其 change"
                    );
                }
            }
            ensure!(
                docs[k]["info"]["status"] != "active" || status == "active",
                "请通过验收归档结束需求"
            );
        } else {
            ensure!(
                ["## 概要", "## 状态", "## 决策"]
                    .iter()
                    .all(|h| body.lines().any(|l| l.trim() == *h)),
                "档案需保留概要、状态与决策区"
            );
            ensure!(
                k != "project" || body.lines().any(|l| l.trim() == "## 契约"),
                "项目档案需保留契约区"
            );
            ensure!(
                decisions(body).starts_with(decisions(text(&docs[k], "content"))),
                "既有决策只允许追加"
            );
        }
        store(&p, body, rev)?;
        docs[k] = json!({"revision":digest(body),"path":p.strip_prefix(root)?,"content":body,"info":info(body)});
    } else if op == "finish" {
        ensure!(report["verified"] == true, "请先完成任务与验收清单");
        for k in ["spec", "dev"] {
            ensure!(
                docs[k]["revision"] == a["revisions"][k],
                "文档已变化，请重新核对"
            );
        }
        let dir = file("spec")?.parent().unwrap().join("archive");
        safe(&dir)?;
        fs::create_dir_all(&dir)?;
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%fZ").to_string();
        let folder = dir.join(&stamp);
        fs::create_dir(&folder)?;
        let mut archived = json!({});
        for k in ["spec", "dev"] {
            let content = text(&docs[k], "content");
            store(&folder.join(format!("{k}.md")), content, "")?;
            archived[k] = json!(template(k, name).replacen(
                "status: idle",
                &format!("status: idle\nlastCompletedAt: {stamp}"),
                1
            ));
        }
        let replace = |k: &str| store(&file(k)?, text(&archived, k), text(&docs[k], "revision"));
        replace("spec")?;
        if let Err(err) = replace("dev") {
            store(
                &file("spec")?,
                text(&docs["spec"], "content"),
                &digest(text(&archived, "spec")),
            )?;
            return Err(err);
        }
        for k in ["spec", "dev"] {
            let body = text(&archived, k);
            docs[k]["content"] = json!(body);
            docs[k]["revision"] = json!(digest(body));
            docs[k]["info"] = info(body);
        }
    } else if !matches!(op, "read" | "check") {
        bail!("未知文档操作")
    }
    let graph = codial_application::workbench::project(facts, &ws.config);
    let edges: Vec<_> = items(&graph, "edges")
        .iter()
        .filter(|e| e["sourceModuleId"] == mid || e["targetModuleId"] == mid)
        .collect();
    let domains: Vec<_> = items(&graph, "businessDomains")
        .iter()
        .filter(|d| items(d, "members").iter().any(|m| m["moduleId"] == mid))
        .map(|d| &d["name"])
        .collect();
    let current = items(&graph, "modules").iter().find(|m| m["id"] == mid);
    let status = summary(&docs["spec"]["info"], &docs["dev"]["info"]);
    let mut result = json!({"module":current,"domains":domains,"edges":edges,"progress":status});
    if op != "check" {
        result["docs"] = docs;
    } else {
        result["acceptance"] = docs["spec"]["info"].clone();
        result["tasks"] = docs["dev"]["info"].clone();
    }
    Ok(result)
}

#[test]
fn lifecycle() {
    let tmp = tempfile::tempdir().unwrap();
    let spring =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../application/tests/spring");
    codial_application::workspace::init(&crate::LocalStore, tmp.path(), &[spring]).unwrap();
    let ws = Workspace::open(
        tmp.path().to_owned(),
        std::sync::Arc::new(crate::LocalStore),
    )
    .unwrap();
    let facts = ws.scan().unwrap();
    let m = &facts["domains"]["domains"][0];
    let request = |op: &str, mut arg: Value| {
        arg["projectId"] = m["projectId"].clone();
        arg["moduleId"] = m["id"].clone();
        handle(&ws, &facts, op, &arg)
    };
    let first = request("read", json!({})).unwrap();
    assert_eq!(first["progress"]["status"], "idle");
    let doc =
        json!({"kind":"module","revision":"","content":"## 概要\n## 状态\n## 决策\n保留接口"});
    let saved = request("write", doc.clone()).unwrap();
    assert!(request("write", doc).is_err());
    assert!(request("write",json!({"kind":"module","revision":saved["docs"]["module"]["revision"],"content":"## 概要\n## 状态\n## 决策"})).is_err());
    let active = "---\nstatus: active\nchange: login\n---\n# Login\n- [x] verified";
    request(
        "write",
        json!({"kind":"spec","revision":"","content":active}),
    )
    .unwrap();
    assert!(request("finish", json!({})).is_err());
    let ready = request(
        "write",
        json!({"kind":"dev","revision":"","content":active}),
    )
    .unwrap();
    assert_eq!(ready["progress"]["verified"], true);
    let ended=request("finish",json!({"revisions":{"dev":ready["docs"]["dev"]["revision"],"spec":ready["docs"]["spec"]["revision"]}})).unwrap();
    assert_eq!(ended["progress"]["status"], "idle");
    assert!(!text(&ended["docs"]["dev"]["info"], "completedAt").is_empty());
    assert_eq!(
        request("check", json!({})).unwrap()["progress"]["verified"],
        false
    );
    assert!(request(
        "write",
        json!({"kind":"../../outside","content":"x","revision":""})
    )
    .is_err());
}
