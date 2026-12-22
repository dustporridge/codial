pub mod api;
pub mod config;
pub mod domain;
pub mod files;
pub mod index;
pub mod registry;
pub mod storage;
pub mod user_registry;

pub use api::WorkspaceService;
pub use domain::{
    CreateEmptyProjectInput, ProjectRecord, ProjectScanConfig, RegisterProjectInput,
    WorkspaceContext, WorkspaceInfo, WorkspaceSettings,
};
pub use registry::{RecentWorkspace, WorkspaceRegistry};
