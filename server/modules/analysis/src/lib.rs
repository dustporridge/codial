pub mod api;
pub mod diagnostics;
pub mod digest;
pub mod domain;
pub mod engine_facade;
pub mod enhancement;
pub mod facts;
pub mod query;
pub mod review;
pub mod snapshot_store;
pub mod source_index_store;
pub mod storage;
pub mod views;

pub use api::AnalysisService;
pub use codial_engine::http_key;
pub use codial_engine::registry::{is_web, supported, supports_plugin};
pub use domain::{
    unit_fingerprint, EffectiveUnit, EffectiveView, ProjectScanRequest, ProjectScanResult,
    ReviewAuthor, ReviewDecision, ReviewQueueItem, ReviewReason, ReviewSubmission, ReviewTarget,
};
