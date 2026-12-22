use crate::{
    domain::{
        mirror_filename, text_digest, CreateProposalInput, KnowledgeDoc, KnowledgeMirrorDrift,
        KnowledgeProposal, ProposalStatus,
    },
    storage::{
        init_tables, list_docs, list_proposals, load_doc, load_proposal, mark_mirror_synced_tx,
        mark_project_invalid_tx, upsert_doc_tx, upsert_proposal_tx,
    },
};
use codial_foundation::{
    atomic_write,
    sqlite::{in_tx, open_ro, open_rw, rusqlite::Transaction},
    CodialError, NodeRef, ProjectId, Result, Revision,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[derive(Debug, Clone)]
pub struct KnowledgeService {
    workspace_root: PathBuf,
    db_path: PathBuf,
    readonly: bool,
}

impl KnowledgeService {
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

    fn mirror_path(&self, node_key: &str) -> PathBuf {
        self.workspace_root
            .join(".codial")
            .join("notes")
            .join(mirror_filename(node_key))
    }

    fn write_mirror(&self, doc: &KnowledgeDoc) -> Result<()> {
        atomic_write(&self.mirror_path(&doc.node_key), doc.content.as_bytes())
    }

    pub fn get(&self, node: &NodeRef) -> Result<Option<KnowledgeDoc>> {
        let conn = open_ro(&self.db_path)?;
        load_doc(&conn, &node.canonical_key())
    }

    pub fn list(&self) -> Result<Vec<KnowledgeDoc>> {
        let conn = open_ro(&self.db_path)?;
        list_docs(&conn)
    }

    /// Saves or updates a node's persistent status document (DB-first, then atomic Markdown mirror).
    pub fn save_doc(
        &self,
        node: NodeRef,
        content: String,
        fact_digest: String,
        expected_revision: Revision,
    ) -> Result<KnowledgeDoc> {
        self.require_writable()?;
        let node_key = node.canonical_key();
        let now = now_rfc3339();
        let mut doc = KnowledgeDoc {
            node,
            node_key: node_key.clone(),
            content_digest: text_digest(&content),
            content,
            fact_digest,
            revision: expected_revision.next(),
            invalid_ref: false,
            mirror_pending: true,
            updated_at: now,
        };
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| {
            upsert_doc_tx(tx, &doc, Some(expected_revision))
        })?;
        if self.write_mirror(&doc).is_ok() {
            doc.mirror_pending = false;
            let _ = in_tx(&mut conn, |tx| mark_mirror_synced_tx(tx, &node_key));
        }
        Ok(doc)
    }

    pub fn create_proposal(&self, input: CreateProposalInput) -> Result<KnowledgeProposal> {
        self.require_writable()?;
        let node_key = input.node.canonical_key();
        let ro = open_ro(&self.db_path)?;
        let base_revision = load_doc(&ro, &node_key)?
            .map(|d| d.revision)
            .unwrap_or(Revision(0));
        drop(ro);

        let now = now_rfc3339();
        let id = format!(
            "kp-{}",
            &blake3::hash(format!("{node_key}|{now}|{}", input.rationale).as_bytes()).to_hex()
                [..12]
        );
        let proposal = KnowledgeProposal {
            id,
            node: input.node,
            node_key,
            source_spec_id: input.source_spec_id,
            base_revision,
            base_fact_digest: input.base_fact_digest,
            proposed_content: input.proposed_content,
            rationale: input.rationale,
            status: ProposalStatus::Pending,
            created_at: now.clone(),
            updated_at: now,
        };
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| upsert_proposal_tx(tx, &proposal))?;
        Ok(proposal)
    }

    pub fn list_proposals(&self) -> Result<Vec<KnowledgeProposal>> {
        let conn = open_ro(&self.db_path)?;
        list_proposals(&conn)
    }

    /// Adopts a pending proposal after verifying neither document revision nor fact summary went stale.
    pub fn adopt_proposal(
        &self,
        proposal_id: &str,
        current_fact_digest: &str,
    ) -> Result<KnowledgeDoc> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        let mut proposal = load_proposal(&conn, proposal_id)?;
        if proposal.status != ProposalStatus::Pending {
            return Err(CodialError::conflict("该提案已处理，不可重复采纳"));
        }
        if proposal.base_fact_digest != current_fact_digest {
            return Err(CodialError::conflict(
                "节点静态事实摘要已变化，过期提案必须重新复核",
            ));
        }
        let existing = load_doc(&conn, &proposal.node_key)?;
        let cur_rev = existing.as_ref().map(|d| d.revision).unwrap_or(Revision(0));
        if cur_rev != proposal.base_revision {
            return Err(CodialError::conflict(
                "节点正文已有更新版本，过期提案不可直接采纳",
            ));
        }

        let now = now_rfc3339();
        proposal.status = ProposalStatus::Adopted;
        proposal.updated_at = now.clone();
        let mut doc = KnowledgeDoc {
            node: proposal.node.clone(),
            node_key: proposal.node_key.clone(),
            content_digest: text_digest(&proposal.proposed_content),
            content: proposal.proposed_content.clone(),
            fact_digest: current_fact_digest.to_owned(),
            revision: cur_rev.next(),
            invalid_ref: false,
            mirror_pending: true,
            updated_at: now,
        };

        in_tx(&mut conn, |tx| {
            upsert_doc_tx(tx, &doc, Some(cur_rev))?;
            upsert_proposal_tx(tx, &proposal)
        })?;
        if self.write_mirror(&doc).is_ok() {
            doc.mirror_pending = false;
            let _ = in_tx(&mut conn, |tx| mark_mirror_synced_tx(tx, &doc.node_key));
        }
        Ok(doc)
    }

    pub fn reject_proposal(&self, proposal_id: &str) -> Result<KnowledgeProposal> {
        self.require_writable()?;
        let mut conn = open_rw(&self.db_path)?;
        let mut proposal = load_proposal(&conn, proposal_id)?;
        if proposal.status != ProposalStatus::Pending {
            return Err(CodialError::conflict("该提案已处理"));
        }
        proposal.status = ProposalStatus::Rejected;
        proposal.updated_at = now_rfc3339();
        in_tx(&mut conn, |tx| upsert_proposal_tx(tx, &proposal))?;
        Ok(proposal)
    }

    /// Detects external edits to the node's Markdown mirror without losing them.
    pub fn check_mirror_drift(&self, node: &NodeRef) -> Result<Option<KnowledgeMirrorDrift>> {
        let Some(doc) = self.get(node)? else {
            return Ok(None);
        };
        let path = self.mirror_path(&doc.node_key);
        let Ok(disk) = fs::read_to_string(&path) else {
            return Ok(None);
        };
        if text_digest(&disk) != doc.content_digest {
            Ok(Some(KnowledgeMirrorDrift {
                node_key: doc.node_key,
                db_content: doc.content,
                disk_content: disk,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn import_external_edit(&self, node: &NodeRef) -> Result<KnowledgeDoc> {
        self.require_writable()?;
        let doc = self
            .get(node)?
            .ok_or_else(|| CodialError::not_found("节点状态文档不存在"))?;
        let disk = fs::read_to_string(self.mirror_path(&doc.node_key))
            .map_err(|e| CodialError::not_found(format!("读取外部镜像失败: {e}")))?;
        self.save_doc(doc.node, disk, doc.fact_digest, doc.revision)
    }

    pub fn restore_mirror(&self, node: &NodeRef) -> Result<()> {
        self.require_writable()?;
        let doc = self
            .get(node)?
            .ok_or_else(|| CodialError::not_found("节点状态文档不存在"))?;
        self.write_mirror(&doc)?;
        let mut conn = open_rw(&self.db_path)?;
        in_tx(&mut conn, |tx| mark_mirror_synced_tx(tx, &doc.node_key))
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
