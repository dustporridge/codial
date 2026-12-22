use crate::{
    domain::{
        content_digest, parse_tasks, validate_task_references, Actor, CreateDraftInput,
        MirrorDrift, SpecDoc, SpecEvidence, SpecNodeBinding, SpecRecord, SpecStage, TaskStatus,
        UpdateDocsInput,
    },
    storage::{
        find_by_idempotency_key, init_tables, insert_spec_tx, list_specs, load_spec,
        mark_mirror_synced_tx, mark_project_invalid_tx, update_spec_tx,
    },
};
use codial_foundation::{
    atomic_write,
    sqlite::{in_tx, open_ro, open_rw, rusqlite::Transaction},
    CodialError, ProjectId, Result, Revision, SpecId,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[derive(Debug, Clone)]
pub struct SpecService {
    workspace_root: PathBuf,
    db_path: PathBuf,
    readonly: bool,
}

impl SpecService {
    pub fn new(
        workspace_root: impl AsRef<Path>,
        db_path: impl AsRef<Path>,
        readonly: bool,
    ) -> Result<Self> {
        let db_path = db_path.as_ref().to_path_buf();
        if !readonly {
            let conn = open_rw(&db_path)?;
            init_tables(&conn)?;
        }
        Ok(Self {
            workspace_root: workspace_root.as_ref().to_path_buf(),
            db_path,
            readonly,
        })
    }

    fn require_writable(&self) -> Result<()> {
        if self.readonly {
            return Err(CodialError::read_only("当前工作区为只读模式"));
        }
        Ok(())
    }

    fn spec_mirror_dir(&self, spec_id: &SpecId) -> PathBuf {
        self.workspace_root
            .join(".codial")
            .join("specs")
            .join(spec_id.as_str())
    }

    fn write_mirror(&self, record: &SpecRecord) -> Result<()> {
        let dir = self.spec_mirror_dir(&record.id);
        for doc in &record.docs {
            atomic_write(&dir.join(&doc.name), doc.content.as_bytes())?;
        }
        Ok(())
    }

    fn build_docs(
        requirements_md: String,
        dev_md: String,
        extra_docs: Vec<(String, String)>,
    ) -> Result<Vec<SpecDoc>> {
        if requirements_md.trim().is_empty() || dev_md.trim().is_empty() {
            return Err(CodialError::invalid_input("需求文档和开发文档均不能为空"));
        }
        let mut docs = vec![
            SpecDoc {
                name: "requirements.md".into(),
                digest: content_digest(&requirements_md),
                content: requirements_md,
            },
            SpecDoc {
                name: "dev.md".into(),
                digest: content_digest(&dev_md),
                content: dev_md,
            },
        ];
        for (name, content) in extra_docs {
            if name.contains(['/', '\\', ':', '\0'])
                || name.contains("..")
                || name.trim().is_empty()
            {
                return Err(CodialError::invalid_input("非法扩展文档名"));
            }
            docs.push(SpecDoc {
                digest: content_digest(&content),
                name,
                content,
            });
        }
        Ok(docs)
    }

    /// Creates a new Spec draft (no execution side effects). Idempotent when `idempotency_key` is set.
    pub fn create_draft(&self, input: CreateDraftInput) -> Result<SpecRecord> {
        self.require_writable()?;
        if input.title.trim().is_empty() {
            return Err(CodialError::invalid_input("Spec 标题不能为空"));
        }
        if input.nodes.is_empty() {
            return Err(CodialError::invalid_input("Spec 至少需要关联一个节点"));
        }
        if let Some(key) = input.idempotency_key.as_deref() {
            let ro = open_ro(&self.db_path)?;
            if let Some(existing) = find_by_idempotency_key(&ro, key)? {
                return Ok(existing);
            }
        }

        let nodes: Vec<SpecNodeBinding> = input
            .nodes
            .into_iter()
            .enumerate()
            .map(|(idx, node)| SpecNodeBinding {
                code: format!("N{}", idx + 1),
                node,
                invalid: false,
            })
            .collect();

        let tasks = parse_tasks(&input.dev_md)?;
        validate_task_references(&input.requirements_md, &nodes, &tasks)?;
        let docs = Self::build_docs(input.requirements_md, input.dev_md, input.extra_docs)?;

        let now = now_rfc3339();
        let seed = format!(
            "{}|{}|{}",
            input.title,
            now,
            input.idempotency_key.as_deref().unwrap_or("")
        );
        let id = SpecId::new(format!(
            "spec-{}",
            &blake3::hash(seed.as_bytes()).to_hex()[..12]
        ));
        let mut record = SpecRecord {
            id: id.clone(),
            title: input.title.trim().to_owned(),
            stage: SpecStage::Draft,
            revision: Revision(1),
            nodes,
            docs,
            tasks,
            evidence: Vec::new(),
            mirror_pending: true,
            created_at: now.clone(),
            updated_at: now,
        };

        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| {
            insert_spec_tx(tx, &record, input.idempotency_key.as_deref())
        })?;

        if self.write_mirror(&record).is_ok() {
            record.mirror_pending = false;
            let _ = in_tx(&mut conn, |tx| mark_mirror_synced_tx(tx, &id));
        }
        Ok(record)
    }

    pub fn get(&self, spec_id: &SpecId) -> Result<SpecRecord> {
        let conn = open_ro(&self.db_path)?;
        load_spec(&conn, spec_id)
    }

    pub fn list(&self) -> Result<Vec<SpecRecord>> {
        let conn = open_ro(&self.db_path)?;
        list_specs(&conn)
    }

    /// Updates Spec documents. Editing after `Confirmed` resets stage back to `Draft`.
    pub fn update_docs(&self, input: UpdateDocsInput) -> Result<SpecRecord> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        let mut record = load_spec(&conn, &input.spec_id)?;
        if matches!(record.stage, SpecStage::Accepted | SpecStage::Archived) {
            return Err(CodialError::conflict("已验收或归档的 Spec 不可修改文档"));
        }
        let tasks = parse_tasks(&input.dev_md)?;
        validate_task_references(&input.requirements_md, &record.nodes, &tasks)?;
        let docs = Self::build_docs(input.requirements_md, input.dev_md, input.extra_docs)?;

        record.docs = docs;
        record.tasks = tasks;
        if record.stage == SpecStage::Confirmed {
            record.stage = SpecStage::Draft;
        }
        record.revision = input.expected_revision.next();
        record.mirror_pending = true;
        record.updated_at = now_rfc3339();

        in_tx(&mut conn, |tx| {
            update_spec_tx(tx, &record, input.expected_revision)
        })?;
        if self.write_mirror(&record).is_ok() {
            record.mirror_pending = false;
            let _ = in_tx(&mut conn, |tx| mark_mirror_synced_tx(tx, &record.id));
        }
        Ok(record)
    }

    pub fn confirm(
        &self,
        spec_id: &SpecId,
        expected_revision: Revision,
        actor: Actor,
    ) -> Result<SpecRecord> {
        self.require_writable()?;
        if actor != Actor::Human {
            return Err(CodialError::read_only("仅人工可确认 Spec 计划"));
        }
        let mut conn = open_rw(&self.db_path)?;
        let mut rec = load_spec(&conn, spec_id)?;
        if rec.stage != SpecStage::Draft {
            return Err(CodialError::conflict("仅草稿状态的 Spec 可确认"));
        }
        if rec.tasks.is_empty() {
            return Err(CodialError::invalid_input("开发文档缺少可执行任务列表"));
        }
        rec.stage = SpecStage::Confirmed;
        rec.revision = expected_revision.next();
        rec.updated_at = now_rfc3339();
        in_tx(&mut conn, |tx| update_spec_tx(tx, &rec, expected_revision))?;
        Ok(rec)
    }

    pub fn start_task(
        &self,
        spec_id: &SpecId,
        task_id: &str,
        expected_revision: Revision,
    ) -> Result<SpecRecord> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        let mut rec = load_spec(&conn, spec_id)?;
        if !matches!(rec.stage, SpecStage::Confirmed | SpecStage::InProgress) {
            return Err(CodialError::conflict("仅已确认的 Spec 才能启动任务"));
        }
        let task = rec
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| CodialError::not_found(format!("任务不存在：{task_id}")))?;
        task.status = TaskStatus::InProgress;
        rec.stage = SpecStage::InProgress;
        rec.revision = expected_revision.next();
        rec.updated_at = now_rfc3339();
        in_tx(&mut conn, |tx| update_spec_tx(tx, &rec, expected_revision))?;
        Ok(rec)
    }

    pub fn record_evidence(
        &self,
        spec_id: &SpecId,
        task_id: &str,
        summary: &str,
        actor: Actor,
        expected_revision: Revision,
    ) -> Result<SpecRecord> {
        self.require_writable()?;
        if summary.trim().is_empty() {
            return Err(CodialError::invalid_input("验证证据说明不能为空"));
        }
        let mut conn = open_rw(&self.db_path)?;
        let mut rec = load_spec(&conn, spec_id)?;
        let task = rec
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| CodialError::not_found(format!("任务不存在：{task_id}")))?;
        task.status = TaskStatus::Done;
        let now = now_rfc3339();
        let ev_id = format!(
            "ev-{}",
            &blake3::hash(format!("{spec_id}|{task_id}|{now}").as_bytes()).to_hex()[..10]
        );
        rec.evidence.push(SpecEvidence {
            id: ev_id,
            task_id: task_id.to_owned(),
            summary: summary.trim().to_owned(),
            recorded_by: actor,
            recorded_at: now.clone(),
        });
        rec.revision = expected_revision.next();
        rec.updated_at = now;
        in_tx(&mut conn, |tx| update_spec_tx(tx, &rec, expected_revision))?;
        Ok(rec)
    }

    pub fn accept(
        &self,
        spec_id: &SpecId,
        expected_revision: Revision,
        actor: Actor,
    ) -> Result<SpecRecord> {
        self.require_writable()?;
        if actor != Actor::Human {
            return Err(CodialError::read_only("Agent 不能代替人工验收 Spec"));
        }
        let mut conn = open_rw(&self.db_path)?;
        let mut rec = load_spec(&conn, spec_id)?;
        if !matches!(rec.stage, SpecStage::Confirmed | SpecStage::InProgress) {
            return Err(CodialError::conflict("当前阶段不可验收"));
        }
        if rec.evidence.is_empty() {
            return Err(CodialError::invalid_input("验收前至少需要一条验证证据"));
        }
        rec.stage = SpecStage::Accepted;
        rec.revision = expected_revision.next();
        rec.updated_at = now_rfc3339();
        in_tx(&mut conn, |tx| update_spec_tx(tx, &rec, expected_revision))?;
        Ok(rec)
    }

    pub fn archive(
        &self,
        spec_id: &SpecId,
        expected_revision: Revision,
        actor: Actor,
    ) -> Result<SpecRecord> {
        self.require_writable()?;
        if actor != Actor::Human {
            return Err(CodialError::read_only("Agent 不能代替人工归档 Spec"));
        }
        let mut conn = open_rw(&self.db_path)?;
        let mut rec = load_spec(&conn, spec_id)?;
        if rec.stage != SpecStage::Accepted {
            return Err(CodialError::conflict("仅已验收的 Spec 可归档"));
        }
        rec.stage = SpecStage::Archived;
        rec.revision = expected_revision.next();
        rec.updated_at = now_rfc3339();
        in_tx(&mut conn, |tx| update_spec_tx(tx, &rec, expected_revision))?;
        Ok(rec)
    }

    /// Detects external edits to Markdown mirrors without overwriting user edits.
    pub fn check_mirror_drift(&self, spec_id: &SpecId) -> Result<Vec<MirrorDrift>> {
        let rec = self.get(spec_id)?;
        let dir = self.spec_mirror_dir(spec_id);
        let mut drifts = Vec::new();
        for doc in &rec.docs {
            let p = dir.join(&doc.name);
            if let Ok(disk) = fs::read_to_string(&p) {
                if content_digest(&disk) != doc.digest {
                    drifts.push(MirrorDrift {
                        doc_name: doc.name.clone(),
                        db_content: doc.content.clone(),
                        disk_content: disk,
                    });
                }
            }
        }
        Ok(drifts)
    }

    pub fn restore_mirror(&self, spec_id: &SpecId) -> Result<()> {
        self.require_writable()?;
        let rec = self.get(spec_id)?;
        self.write_mirror(&rec)?;
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| mark_mirror_synced_tx(tx, spec_id))
    }

    pub fn mark_project_invalid_tx(
        &self,
        tx: &Transaction<'_>,
        project_id: &ProjectId,
    ) -> Result<()> {
        self.require_writable()?;
        let now = now_rfc3339();
        mark_project_invalid_tx(tx, project_id, &now)
    }
}
