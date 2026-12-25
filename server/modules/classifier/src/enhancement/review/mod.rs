pub mod overlay;

pub use crate::model::review::{fingerprint, note_key, Author, Decision, Reviews, Target};
pub use overlay::{
    explain as classify_explain, overlay as apply_overlay, queue as classify_queue, unit,
};

pub const QUEUE_REASONS: &[&str] = &[
    "feedback",
    "stale-override",
    "rule-conflict",
    "unclassified",
    "test-code",
    "generated-code",
    "abstract-contract",
    "model-conflict",
    "low-confidence",
    "review",
];

#[derive(Debug)]
pub struct ReviewIssue(pub &'static str, pub String, pub &'static str);

impl std::fmt::Display for ReviewIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{{\"error\":\"{}\",\"field\":\"{}\",\"next\":\"{}\"}}",
            self.0, self.1, self.2
        )
    }
}

impl std::error::Error for ReviewIssue {}
pub mod decisions;
