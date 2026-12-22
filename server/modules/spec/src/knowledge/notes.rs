//! Persistent 4-tier node knowledge note store with external-edit conflict detection.
use crate::markdown::{digest, read, safe, store_checked};
use anyhow::{bail, ensure, Context, Result};
use codial_shared::{
    sqlite::{
        open_ro, open_rw,
        rusqlite::{params, Connection, OptionalExtension},
    },
    Scope, Target,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn key_slug(s: &str) -> String {
    let label: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(38)
        .collect();
    format!("{}-{}", label, &digest(s)[..16])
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
        codial_shared::sqlite::state_path(root)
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
        let tx = codial_shared::sqlite::rusqlite::Transaction::new_unchecked(
            &self.db,
            codial_shared::sqlite::rusqlite::TransactionBehavior::Immediate,
        )?;
        match action {
            "save" => {
                let content = body["content"].as_str().context("缺少正文")?;
                let expected = body["base"]
                    .as_str()
                    .or_else(|| body["revision"].as_str())
                    .unwrap_or_default();
                store_checked(&path, content, expected)?;
                tx.execute(
                    "INSERT INTO knowledge(scope,proposal,stamp,updated_at) VALUES(?,NULL,?,?)
                     ON CONFLICT(scope) DO UPDATE SET proposal=NULL,stamp=excluded.stamp,updated_at=excluded.updated_at",
                    params![key, stamp, chrono::Utc::now().to_rfc3339()],
                )?;
            }
            "propose" => {
                let content = body["content"].as_str().context("缺少提案正文")?;
                let base = read(&path)?.as_deref().map(digest).unwrap_or_default();
                let id: String =
                    tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                ensure!(
                    body.get("base").is_none_or(|v| v == &base),
                    "节点正文已变化，请刷新"
                );
                let proposal = json!({
                    "id":id,
                    "content": content,
                    "summary": body["summary"].as_str().unwrap_or_default(),
                    "base": base,
                    "factStamp": stamp,
                    "createdAt": chrono::Utc::now().to_rfc3339(),
                });
                let inserted=tx.execute(
                    "INSERT INTO knowledge(scope,proposal,stamp,updated_at) VALUES(?,?,?,?)
                     ON CONFLICT(scope) DO UPDATE SET proposal=excluded.proposal,updated_at=excluded.updated_at WHERE knowledge.proposal IS NULL",
                    params![key, proposal.to_string(), stamp, chrono::Utc::now().to_rfc3339()],
                )?;
                ensure!(inserted == 1, "已有待复核的提案，请刷新");
            }
            "adopt" | "reject" => {
                let raw: String = tx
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
                    proposal["id"].is_string() && proposal["id"] == body["proposalId"],
                    "提案已变化，请重新复核"
                );
                if action == "adopt" {
                    ensure!(
                        proposal["factStamp"].as_str() == Some(stamp.as_str()),
                        "节点事实已变化，请先重新生成提案"
                    );
                    let expected = proposal["base"].as_str().unwrap_or_default();
                    let content = proposal["content"].as_str().unwrap_or_default();
                    store_checked(&path, content, expected)?;
                    tx.execute(
                        "UPDATE knowledge SET proposal=NULL,stamp=?,updated_at=? WHERE scope=?",
                        params![stamp, chrono::Utc::now().to_rfc3339(), key],
                    )?;
                } else {
                    tx.execute(
                        "UPDATE knowledge SET proposal=NULL,updated_at=? WHERE scope=?",
                        params![chrono::Utc::now().to_rfc3339(), key],
                    )?;
                }
            }
            _ => bail!("未知知识文档操作"),
        }
        tx.commit()?;
        Self::note_state(&self.root, Some(self), target, facts)
    }
}
