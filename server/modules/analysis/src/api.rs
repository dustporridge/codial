use crate::{
    domain::{
        build_effective_view, unit_fingerprint, EffectiveView, ProjectScanRequest,
        ProjectScanResult, ReviewDecision, ReviewSubmission, ReviewTarget,
    },
    storage::{
        commit_project_scan_tx, current_revision, init_tables, load_all_analyses, load_decisions,
        load_project_index, purge_project_tx, undo_decision_tx, upsert_decision_tx,
    },
};
use codial_engine::{model::Analysis, scan};
use codial_foundation::{
    sqlite::{in_tx, open_ro, open_rw, rusqlite::Transaction},
    CodialError, ProjectId, Result, Revision,
};
use std::path::{Path, PathBuf};

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Public service for L0-L2 static analysis, incremental cache, reviews, and effective views.
#[derive(Debug, Clone)]
pub struct AnalysisService {
    db_path: PathBuf,
    readonly: bool,
}

impl AnalysisService {
    pub fn new(db_path: impl AsRef<Path>, readonly: bool) -> Result<Self> {
        let db_path = db_path.as_ref().to_path_buf();
        if !readonly {
            let conn = open_rw(&db_path)?;
            init_tables(&conn)?;
        }
        Ok(Self { db_path, readonly })
    }

    fn require_writable(&self) -> Result<()> {
        if self.readonly {
            return Err(CodialError::read_only("当前工作区为只读模式"));
        }
        Ok(())
    }

    /// Detects supported stacks for a directory without depending on `codial-engine` outside `analysis`.
    pub fn detect_stacks(path: &Path) -> Result<Vec<String>> {
        scan::detect_stacks(path).map_err(|e| CodialError::invalid_input(format!("{e:#}")))
    }

    /// Runs a cold/incremental scan outside any transaction and returns the raw outputs for atomic commit.
    pub fn scan_offline(
        &self,
        req: &ProjectScanRequest,
    ) -> Result<(Analysis, String, codial_engine::model::ProjectIndex)> {
        if !req.absolute_path.is_dir() {
            return Err(CodialError::invalid_input(format!(
                "工程目录不存在：{}",
                req.absolute_path.display()
            )));
        }
        let ro = open_ro(&self.db_path)?;
        let mut index = load_project_index(&ro, &req.project_id, &req.source_identity)?;
        drop(ro);
        let analysis = scan::indexed_project(
            req.project_id.as_str(),
            &req.absolute_path,
            &req.stacks,
            &req.profiles,
            &req.selected_stacks,
            Default::default(),
            &mut index,
        )
        .map_err(|e| CodialError::internal(format!("工程扫描失败: {e:#}")))?;
        let signature = scan::signature(&analysis.units);
        Ok((analysis, signature, index))
    }

    /// Runs an offline engine scan outside any SQLite transaction, then commits atomically.
    /// If scanning fails, the previous snapshot in SQLite remains untouched.
    pub fn scan_project(&self, req: &ProjectScanRequest) -> Result<ProjectScanResult> {
        self.require_writable()?;
        if !req.absolute_path.is_dir() {
            return Err(CodialError::invalid_input(format!(
                "工程目录不存在：{}",
                req.absolute_path.display()
            )));
        }

        // Load incremental file index before running the engine outside any transaction.
        let ro = open_ro(&self.db_path)?;
        let mut index = load_project_index(&ro, &req.project_id, &req.source_identity)?;
        drop(ro);

        let analysis = scan::indexed_project(
            req.project_id.as_str(),
            &req.absolute_path,
            &req.stacks,
            &req.profiles,
            &req.selected_stacks,
            Default::default(),
            &mut index,
        )
        .map_err(|e| CodialError::internal(format!("工程扫描失败: {e:#}")))?;

        let signature = scan::signature(&analysis.units);
        let now = now_rfc3339();
        let mut conn = open_rw(&self.db_path)?;
        let revision = in_tx(&mut conn, |tx| {
            commit_project_scan_tx(
                tx,
                &req.project_id,
                &req.source_identity,
                &signature,
                &analysis,
                &index,
                &now,
            )
        })?;

        Ok(ProjectScanResult {
            project_id: req.project_id.clone(),
            analysis,
            signature,
            revision,
        })
    }

    /// Transaction-scoped commit for cross-module workflows (e.g. atomic project import).
    pub fn commit_scan_tx(
        &self,
        tx: &Transaction<'_>,
        project_id: &ProjectId,
        source_identity: &str,
        signature: &str,
        analysis: &Analysis,
        index: &codial_engine::model::ProjectIndex,
    ) -> Result<Revision> {
        self.require_writable()?;
        let now = now_rfc3339();
        commit_project_scan_tx(
            tx,
            project_id,
            source_identity,
            signature,
            analysis,
            index,
            &now,
        )
    }

    /// Transaction-scoped purge when removing a project.
    pub fn purge_project_tx(
        &self,
        tx: &Transaction<'_>,
        project_id: &ProjectId,
    ) -> Result<Revision> {
        self.require_writable()?;
        purge_project_tx(tx, project_id)
    }

    /// Returns raw static snapshots (without review overlays).
    pub fn raw_analyses(&self) -> Result<(Revision, Vec<(ProjectId, Analysis)>)> {
        let conn = open_ro(&self.db_path)?;
        let rev = current_revision(&conn)?;
        let rows = load_all_analyses(&conn)?;
        Ok((rev, rows))
    }

    /// Returns the effective view (static facts + valid review overlays + review queue).
    pub fn effective_view(&self) -> Result<EffectiveView> {
        let conn = open_ro(&self.db_path)?;
        let rev = current_revision(&conn)?;
        let analyses: Vec<Analysis> = load_all_analyses(&conn)?
            .into_iter()
            .map(|(_, a)| a)
            .collect();
        let decisions = load_decisions(&conn)?;
        Ok(build_effective_view(rev, &analyses, &decisions))
    }

    /// Submits a review decision after verifying unit existence, fingerprint freshness,
    /// human-lock precedence, and optimistic revision.
    pub fn submit_review(&self, sub: ReviewSubmission) -> Result<(ReviewDecision, Revision)> {
        self.require_writable()?;
        if sub.reason.trim().is_empty() {
            return Err(CodialError::invalid_input("复核理由不能为空"));
        }
        if !(0.0..=1.0).contains(&sub.confidence) {
            return Err(CodialError::invalid_input("置信度必须在 0..=1 之间"));
        }

        let conn = open_ro(&self.db_path)?;
        let analyses = load_all_analyses(&conn)?;
        let found = analyses
            .iter()
            .flat_map(|(pid, a)| a.units.iter().map(move |u| (pid, u)))
            .find(|(_, u)| u.id == sub.target.unit_id);

        let Some((project_id, unit)) = found else {
            return Err(CodialError::not_found(format!(
                "未找到目标单元：{}",
                sub.target.unit_id
            )));
        };

        let current_fp = unit_fingerprint(unit);
        if current_fp != sub.expected_fingerprint {
            return Err(CodialError::conflict(
                "目标单元源码已变化，指纹已过期，请刷新后重新复核",
            ));
        }
        let project_id = project_id.clone();
        drop(conn);

        let now = now_rfc3339();
        let decision_id = format!(
            "rev-{}",
            &blake3::hash(format!("{}|{}|{now}", sub.target.key(), current_fp).as_bytes()).to_hex()
                [..12]
        );
        let decision = ReviewDecision {
            id: decision_id,
            target: sub.target,
            role: sub.role,
            author: sub.author,
            reason: sub.reason,
            confidence: sub.confidence,
            evidence: sub.evidence,
            fingerprint: current_fp,
            decided_at: now.clone(),
        };

        let mut rw = open_rw(&self.db_path)?;
        let rev = in_tx(&mut rw, |tx| {
            upsert_decision_tx(tx, &project_id, &decision, sub.expected_revision, &now)
        })?;
        Ok((decision, rev))
    }

    pub fn undo_review(
        &self,
        target: &ReviewTarget,
        expected_revision: Revision,
    ) -> Result<Revision> {
        self.require_writable()?;
        let now = now_rfc3339();
        let mut rw = open_rw(&self.db_path)?;
        in_tx(&mut rw, |tx| {
            undo_decision_tx(tx, &target.key(), expected_revision, &now)
        })
    }
}
