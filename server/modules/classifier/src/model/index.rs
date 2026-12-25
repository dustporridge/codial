//! Pre-link observations and profile selection. Never contain review overlays.
use super::{CodeUnit, ParseIssue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
pub struct FileFacts {
    // Empty or comment-only files have no declaration to carry the cache key.
    pub stack: String,
    pub source_hash: String,
    pub declarations: Vec<CodeUnit>,
    pub diagnostics: Vec<ParseIssue>,
}

#[derive(Debug, Default)]
pub struct ProjectIndex {
    pub files: BTreeMap<String, FileFacts>,
    pub bindings: BindingIndex,
    pub hits: usize,
    pub reparsed: std::collections::HashSet<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct BindingIndex {
    pub revision: String,
    pub calls: BTreeMap<String, (String, String)>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileSelection {
    #[serde(default)]
    pub generic_only: bool,
    #[serde(default)]
    pub enabled: BTreeMap<String, bool>,
}
