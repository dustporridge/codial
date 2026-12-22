//! Persistent 4-tier node knowledge note store with external-edit conflict detection.
use anyhow::{bail, ensure, Context, Result};
use codial_foundation::{
    sqlite::{
        open_ro, open_rw,
        rusqlite::{params, Connection, OptionalExtension},
    },
    Scope, Target,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const LIMIT: u64 = 512 * 1024;

fn digest(s: &str) -> String {
    blake3::hash(s.as_bytes()).to_hex()[..32].to_owned()
}

fn key_slug(s: &str) -> String {
    let label: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(38)
        .collect();
    format!("{}-{}", label, &digest(s)[..16])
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

fn store_checked(p: &Path, body: &str, expected: &str) -> Result<()> {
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

pub fn note_file(root: &Path, scope: &Scope) -> Result<PathBuf> {
    ensure!(!root.as_os_str().is_empty(), "请先打开工作区");
    let mut p = root.to_path_buf();
    let parts: Vec<String> = match scope {
        Scope::Workspace => vec![".codial".into(), "project.md".into()],
        Scope::Project { project_id } => vec![
            ".codial".into(),
            "projects".into(),
            key_slug(project_id),
            "project.md".into(),
        ],
        Scope::Domain { domain_id } => vec![
            ".codial".into(),
            "domains".into(),
            key_slug(domain_id),
            "domain.md".into(),
        ],
        Scope::Module {
            project_id,
            module_id,
        } => vec![
            ".codial".into(),
            "projects".into(),
            key_slug(project_id),
            "modules".into(),
            key_slug(module_id),
            "module.md".into(),
        ],
    };
    for part in parts {
        p.push(part);
        safe(&p)?;
    }
    Ok(p)
}

pub struct LocalKnowledge {
    root: PathBuf,
    db: Connection,
}

impl LocalKnowledge {
    fn db_path(root: &Path) -> PathBuf {
        root.join(".codial").join("state.sqlite3")
    }

    pub fn open(root: &Path) -> Result<Self> {
        let db = open_rw(&Self::db_path(root)).map_err(|e| anyhow::anyhow!("{e}"))?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS knowledge (
                scope TEXT PRIMARY KEY,
                proposal TEXT,
                stamp TEXT,
                updated_at TEXT
            );",
        )?;
        Ok(Self {
            root: root.to_path_buf(),
            db,
        })
    }

    pub fn read_only(root: &Path) -> Result<Option<Self>> {
        let path = Self::db_path(root);
        if !path.is_file() {
            return Ok(None);
        }
        let db = open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Some(Self {
            root: root.to_path_buf(),
            db,
        }))
    }

    pub fn note_state(
        root: &Path,
        store: Option<&Self>,
        target: &Target,
        facts: Value,
    ) -> Result<Value> {
        let scope = &target.scope;
        let path = note_file(root, scope)?;
        let current = read(&path)?;
        let base = current.as_deref().map(digest).unwrap_or_default();
        let stamp = digest(&facts.to_string());
        let mut proposal = Value::Null;
        let mut changed = false;
        if let Some(s) = store {
            let exists: bool = s.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='knowledge')",
                [],
                |r| r.get(0),
            )?;
            if exists {
                let row =
                    s.db.query_row(
                        "SELECT proposal,stamp FROM knowledge WHERE scope=?",
                        [json!(scope).to_string()],
                        |r| {
                            Ok((
                                r.get::<_, Option<String>>(0)?,
                                r.get::<_, Option<String>>(1)?,
                            ))
                        },
                    )
                    .optional()?;
                if let Some((raw, previous)) = row {
                    changed = previous.as_deref().is_some_and(|p| p != stamp);
                    if let Some(raw) = raw {
                        let mut p: Value = serde_json::from_str(&raw)?;
                        p["stale"] = json!(p["base"] != base || p["factStamp"] != stamp);
                        proposal = p;
                    }
                }
            }
        }
        Ok(json!({
            "target": target,
            "path": path.strip_prefix(root).unwrap_or(&path),
            "content": current.unwrap_or_default(),
            "base": base,
            "stamp": stamp,
            "revision": base,
            "factStamp": stamp,
            "factsChanged": changed,
            "facts": facts,
            "proposal": proposal,
        }))
    }

    pub fn note_write(&self, target: &Target, facts: Value, body: &Value) -> Result<Value> {
        let scope = &target.scope;
        let key = json!(scope).to_string();
        let path = note_file(&self.root, scope)?;
        let stamp = digest(&facts.to_string());
        let action = body["action"].as_str().unwrap_or("save");
        match action {
            "save" => {
                let content = body["content"].as_str().context("缺少正文")?;
                let expected = body["base"]
                    .as_str()
                    .or_else(|| body["revision"].as_str())
                    .unwrap_or_default();
                store_checked(&path, content, expected)?;
                self.db.execute(
                    "INSERT INTO knowledge(scope,proposal,stamp,updated_at) VALUES(?,NULL,?,?)
                     ON CONFLICT(scope) DO UPDATE SET proposal=NULL,stamp=excluded.stamp,updated_at=excluded.updated_at",
                    params![key, stamp, chrono::Utc::now().to_rfc3339()],
                )?;
            }
            "propose" => {
                let content = body["content"].as_str().context("缺少提案正文")?;
                let base = read(&path)?.as_deref().map(digest).unwrap_or_default();
                let proposal = json!({
                    "content": content,
                    "summary": body["summary"].as_str().unwrap_or_default(),
                    "base": base,
                    "factStamp": stamp,
                    "createdAt": chrono::Utc::now().to_rfc3339(),
                });
                self.db.execute(
                    "INSERT INTO knowledge(scope,proposal,stamp,updated_at) VALUES(?,?,?,?)
                     ON CONFLICT(scope) DO UPDATE SET proposal=excluded.proposal,updated_at=excluded.updated_at",
                    params![key, proposal.to_string(), stamp, chrono::Utc::now().to_rfc3339()],
                )?;
            }
            "adopt" => {
                let raw: String = self
                    .db
                    .query_row(
                        "SELECT proposal FROM knowledge WHERE scope=?",
                        [&key],
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten()
                    .context("没有待采纳的提案")?;
                let proposal: Value = serde_json::from_str(&raw)?;
                ensure!(
                    proposal["factStamp"].as_str() == Some(stamp.as_str()),
                    "节点事实已变化，请先重新生成提案"
                );
                let expected = proposal["base"].as_str().unwrap_or_default();
                let content = proposal["content"].as_str().unwrap_or_default();
                store_checked(&path, content, expected)?;
                self.db.execute(
                    "UPDATE knowledge SET proposal=NULL,stamp=?,updated_at=? WHERE scope=?",
                    params![stamp, chrono::Utc::now().to_rfc3339(), key],
                )?;
            }
            "reject" => {
                self.db.execute(
                    "UPDATE knowledge SET proposal=NULL,updated_at=? WHERE scope=?",
                    params![chrono::Utc::now().to_rfc3339(), key],
                )?;
            }
            _ => bail!("未知知识文档操作"),
        }
        Self::note_state(&self.root, Some(self), target, facts)
    }
}
