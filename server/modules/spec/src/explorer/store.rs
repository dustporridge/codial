use super::commands::SpecStore;
use super::model::*;
use crate::markdown::{digest, read, safe, store_checked as store};
use anyhow::{ensure, Context, Result};
use codial_shared::sqlite::rusqlite::{self, params, Connection};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub struct LocalSpecs {
    root: PathBuf,
    db: Connection,
    _lock: Option<fs::File>,
}

impl LocalSpecs {
    pub(super) fn db_conn(&self) -> &Connection {
        &self.db
    }
}
use std::collections::{BTreeMap, BTreeSet};
fn docs(r: &Record) -> Result<BTreeMap<&'static str, String>> {
    let d = &r.definition;
    let schema = if d.format_version == 4 {
        4
    } else {
        match d.nodes {
            Nodes::Legacy { .. } => 2,
            Nodes::Current { .. } => 3,
        }
    };
    let mut meta = json!({"schemaVersion":schema,"specId":r.id,"title":d.title});
    if let (Value::Object(dst), Value::Object(src)) = (&mut meta, json!(d.nodes)) {
        dst.extend(src)
    }
    if schema == 4 {
        meta["nodeKeys"] = json!(d.node_keys);
    }
    let mut out = BTreeMap::new();
    for kind in document::TYPES {
        if let Some(body) = d.body(kind.key) {
            let file = match (schema, kind.key) {
                (2 | 3, "spec") => "spec.md",
                (2 | 3, "execution") => "execution.md",
                _ => kind.file,
            };
            let header = if kind.key == "spec" {
                meta.clone()
            } else {
                json!({"schemaVersion":schema,"specId":r.id})
            };
            let text = format!("---\n{header}\n---\n{body}");
            ensure!(text.len() <= 512 * 1024, "文档超过 512 KiB");
            out.insert(file, text);
        }
    }
    Ok(out)
}
impl LocalSpecs {
    /// A read-only workspace must never create files or replay interrupted writes.
    pub fn read_only(root: &Path) -> Result<Option<Self>> {
        ensure!(!root.as_os_str().is_empty(), "请先打开工作区");
        let file = codial_shared::sqlite::state_path(root);
        if !file.try_exists()? {
            return Ok(None);
        }
        let db = codial_shared::sqlite::open_ro(&file)?;
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='spec_revisions')", [], |row| row.get::<_,bool>(0))? {return Ok(None)}
        Ok(Some(Self {
            root: root.into(),
            db,
            _lock: None,
        }))
    }
    pub fn open(root: &Path) -> Result<Self> {
        ensure!(!root.as_os_str().is_empty(), "请先打开工作区");
        let dir = root.join(".codial");
        safe(&dir)?;
        fs::create_dir_all(&dir)?;
        let lock = dir.join(".spec.lock");
        safe(&lock)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(lock)?;
        lock.try_lock().context("文档正在保存，请重试")?;
        let db = codial_shared::sqlite::open_rw(&codial_shared::sqlite::state_path(root))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS spec_revisions(id TEXT, rev INTEGER, body TEXT NOT NULL,summary TEXT NOT NULL, updated INTEGER,source TEXT, PRIMARY KEY(id,rev));
 CREATE UNIQUE INDEX IF NOT EXISTS spec_imported ON spec_revisions(source) WHERE rev=1;
 CREATE TABLE IF NOT EXISTS spec_links(chat TEXT PRIMARY KEY, spec TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 0);
 CREATE UNIQUE INDEX IF NOT EXISTS spec_active_chat ON spec_links(spec) WHERE active=1;
 CREATE TABLE IF NOT EXISTS spec_proposals(id TEXT PRIMARY KEY, spec TEXT NOT NULL, rev INTEGER NOT NULL, chat TEXT NOT NULL, payload TEXT NOT NULL);
 CREATE INDEX IF NOT EXISTS proposal_spec ON spec_proposals(spec,rev);

 CREATE TABLE IF NOT EXISTS spec_pending(id TEXT PRIMARY KEY,body TEXT NOT NULL);")?;
        Ok(Self {
            root: root.into(),
            db,
            _lock: Some(lock),
        })
    }
    pub fn version(&self, id: &str, rev: u64) -> Result<Record> {
        let raw: String = self.db.query_row(
            "SELECT body FROM spec_revisions WHERE id=? AND rev=?",
            params![id, rev],
            |r| r.get(0),
        )?;
        Ok(serde_json::from_str(&raw)?)
    }
    pub fn new_id(&self) -> Result<String> {
        Ok(self
            .db
            .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?)
    }
    fn directory(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效 ID"
        );
        let base = self.root.join(".codial/specs");
        safe(&base)?;
        let dir = base.join(id);
        safe(&dir)?;
        Ok(dir)
    }
    fn latest(&self, id: &str) -> Result<Record> {
        let raw: String = self
            .db
            .query_row(
                "SELECT body FROM spec_revisions WHERE id=? ORDER BY rev DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .context("Spec 不存在")?;
        Ok(serde_json::from_str(&raw)?)
    }
    fn apply(&self, next: &Record, old: Option<&Record>) -> Result<()> {
        let dir = self.directory(&next.id)?;
        let after = docs(next)?;
        let before = old.map(docs).transpose()?.unwrap_or_default();
        for file in before
            .keys()
            .chain(after.keys())
            .copied()
            .collect::<BTreeSet<_>>()
        {
            let p = dir.join(file);
            let actual = read(&p)?;
            if actual.as_ref() == after.get(file) {
                continue;
            }
            ensure!(
                actual.as_ref() == before.get(file),
                "文件已在外部变化，已停止覆盖"
            );
            if let Some(text) = after.get(file) {
                store(&p, text, &actual.as_deref().map(digest).unwrap_or_default())?;
            } else {
                fs::remove_file(p)?;
            }
        }
        self.db
            .execute("DELETE FROM spec_pending WHERE id=?", [&next.id])?;
        Ok(())
    }
    fn recover(&self, id: &str) -> Result<()> {
        let mut q = self
            .db
            .prepare("SELECT body FROM spec_pending WHERE id=?")?;
        let rows = q
            .query_map([id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for raw in rows {
            let old: Option<Record> = serde_json::from_str(&raw)?;
            self.apply(&self.latest(id)?, old.as_ref())?;
        }
        Ok(())
    }
}
impl SpecStore for LocalSpecs {
    fn current(&self, id: &str) -> Result<Record> {
        if self._lock.is_some() {
            self.recover(id)?;
        }
        let r = self.latest(id)?;
        let dir = self.directory(id)?;
        for (file, doc) in docs(&r)? {
            ensure!(
                read(&dir.join(file))?.as_ref() == Some(&doc),
                "Markdown 已被外部修改。为防覆盖，请对照历史版本恢复原文件，再通过编辑器提交变更"
            );
        }
        Ok(r)
    }
    fn list(&self) -> Result<Vec<Value>> {
        let mut stmt=self.db.prepare("SELECT summary FROM spec_revisions a WHERE rev=(SELECT max(rev) FROM spec_revisions WHERE id=a.id) ORDER BY updated DESC,id")?;
        let mut out = vec![];
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let mut summary: Value = serde_json::from_str(&row?)?;
            if summary.get("associations").is_none() {
                let nodes: Nodes = serde_json::from_value(summary.clone())?;
                summary["associations"] = json!(nodes.associations());
            }
            out.push(summary)
        }
        Ok(out)
    }
    fn history(&self, id: &str) -> Result<Vec<Value>> {
        let mut stmt = self
            .db
            .prepare("SELECT summary FROM spec_revisions WHERE id=? ORDER BY rev DESC")?;
        let mut out = vec![];
        for row in stmt.query_map([id], |r| r.get::<_, String>(0))? {
            let mut summary: Value = serde_json::from_str(&row?)?;
            if summary.get("associations").is_none() {
                let nodes: Nodes = serde_json::from_value(summary.clone())?;
                summary["associations"] = json!(nodes.associations());
            }
            out.push(summary)
        }
        Ok(out)
    }
    fn commit(&self, r: &Record, old: Option<&Record>) -> Result<()> {
        let after = docs(r)?;
        let dir = self.directory(&r.id)?;
        let before = old.map(docs).transpose()?.unwrap_or_default();
        for file in before.keys().chain(after.keys()) {
            ensure!(
                read(&dir.join(file))?.as_ref() == before.get(file),
                "文件已在外部变化，已停止覆盖"
            );
        }
        let d = &r.definition;
        let total_tasks = entries_with_meta(&d.execution)
            .into_iter()
            .filter(|item| {
                item.id.starts_with('T')
                    && item.id.len() > 1
                    && item.id[1..].bytes().all(|b| b.is_ascii_digit())
            })
            .count();
        let summary = json!({"id":r.id,"title":d.title,"associations":d.nodes.associations(),"stage":r.stage,"updated":r.updated,"revision":r.revision,"action":r.action,"source":r.source,"done":r.done.len(),"totalTasks":total_tasks});
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO spec_revisions VALUES (?,?,?,?,?,?)",
            params![
                r.id,
                r.revision,
                serde_json::to_string(r)?,
                summary.to_string(),
                r.updated,
                r.source
            ],
        )
        .context("版本冲突或该记录已导入")?;
        tx.execute(
            "INSERT INTO spec_pending VALUES (?,?)",
            params![r.id, serde_json::to_string(&old)?],
        )?;
        if let Some(id) = r
            .action
            .strip_prefix("proposal:")
            .and_then(|s| s.split_once(':').map(|p| p.1))
        {
            ensure!(
                tx.execute(
                    "DELETE FROM spec_proposals WHERE id=? AND spec=? AND rev=?",
                    params![id, r.id, r.revision - 1]
                )? == 1,
                "提案已变化"
            );
        }
        tx.commit()?;
        self.apply(r, old)
    }
    fn delete(&self, id: &str) -> Result<()> {
        let dir = self.directory(id)?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM spec_revisions WHERE id=?", [id])?;
        tx.execute("DELETE FROM spec_links WHERE spec=?", [id])?;
        tx.execute("DELETE FROM spec_proposals WHERE spec=?", [id])?;
        tx.execute("DELETE FROM spec_pending WHERE id=?", [id])?;
        tx.commit()?;
        if dir.try_exists()? {
            fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }
}

#[allow(dead_code)]
fn lock_file(path: &Path) -> Result<fs::File> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    f.try_lock().context("工作区正在被其他进程写入")?;
    Ok(f)
}
