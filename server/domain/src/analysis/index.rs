//! Pre-link observations. These never contain review overlays or project-wide deductions.
use super::{CodeUnit, ParseIssue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
pub struct FileFacts {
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
