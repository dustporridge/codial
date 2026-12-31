//! Classifier API. Language implementations stay private to this crate.
mod analysis;
mod enhancement;
pub mod incremental;
mod languages;
pub mod model;
pub mod planning;
pub mod service;
pub mod storage;

pub use analysis::{
    detect, http_key,
    registry::{is_web, supported, supports_framework},
    scan,
};
pub use enhancement::{agent::Producer, diagnostics, review, CLASSIFY_EVIDENCE_KINDS};
pub use planning::views;
pub use service::{digest, facts, query, scans, metadata_stamp, source_stamp, ScanOptions};
