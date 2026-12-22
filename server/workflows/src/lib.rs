//! Cross-module use-case orchestrators.
//! Orchestrates sequencing, single-transaction atomicity, and cross-module snapshots.
//! Validation rules live exclusively in the owning business modules.

pub mod agent_planning;
pub mod analysis_sync;
pub mod project_import;
pub mod project_remove;
pub mod runtime;
pub mod spec_planning;
pub mod spec_progress;

use codial_analysis::AnalysisService;
use codial_foundation::Result;
use codial_knowledge::KnowledgeService;
use codial_spec::SpecService;
use codial_workbench::WorkbenchService;
use codial_workspace::{WorkspaceContext, WorkspaceService};

/// Bundle of business module services bound to one immutable `WorkspaceContext`.
#[derive(Clone)]
pub struct WorkspaceServices {
    pub workspace: WorkspaceService,
    pub analysis: AnalysisService,
    pub workbench: WorkbenchService,
    pub spec: SpecService,
    pub knowledge: KnowledgeService,
}

impl WorkspaceServices {
    pub fn open(root: impl AsRef<std::path::Path>, readonly: bool) -> Result<Self> {
        let (workspace, _) = WorkspaceService::open(root, readonly)?;
        Self::from_workspace(workspace)
    }

    pub fn init(root: impl AsRef<std::path::Path>, name: Option<&str>) -> Result<Self> {
        let (workspace, _) = WorkspaceService::init(root, name)?;
        Self::from_workspace(workspace)
    }

    pub fn from_workspace(workspace: WorkspaceService) -> Result<Self> {
        let ctx = workspace.context().clone();
        let analysis = AnalysisService::new(&ctx.db_path, ctx.readonly)?;
        let workbench = WorkbenchService::new(&ctx.db_path, ctx.readonly)?;
        let spec = SpecService::new(&ctx.root, &ctx.db_path, ctx.readonly)?;
        let knowledge = KnowledgeService::new(&ctx.root, &ctx.db_path, ctx.readonly)?;
        Ok(Self {
            workspace,
            analysis,
            workbench,
            spec,
            knowledge,
        })
    }

    pub fn context(&self) -> &WorkspaceContext {
        self.workspace.context()
    }
}
