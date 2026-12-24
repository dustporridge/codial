//! Classifier API. Language implementations stay private to this crate.
pub mod analysis;
pub mod enhancement;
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
pub use enhancement::{diagnostics, review};
pub use service::{digest, facts, query, scans, source_stamp, views, ScanOptions};
