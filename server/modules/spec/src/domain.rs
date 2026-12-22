use codial_foundation::{CodialError, NodeRef, Result, Revision, SpecId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Actor {
    Human,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpecStage {
    Draft,
    Confirmed,
    InProgress,
    Accepted,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecNodeBinding {
    pub code: String, // e.g. "N1"
    pub node: NodeRef,
    #[serde(default)]
    pub invalid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecDoc {
    pub name: String, // "requirements.md", "dev.md", or extra
    pub content: String,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecTask {
    pub id: String,
    pub title: String,
    pub ac_refs: Vec<String>,
    pub node_refs: Vec<String>,
    pub status: TaskStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecEvidence {
    pub id: String,
    pub task_id: String,
    pub summary: String,
    pub recorded_by: Actor,
    pub recorded_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecRecord {
    pub id: SpecId,
    pub title: String,
    pub stage: SpecStage,
    pub revision: Revision,
    pub nodes: Vec<SpecNodeBinding>,
    pub docs: Vec<SpecDoc>,
    pub tasks: Vec<SpecTask>,
    pub evidence: Vec<SpecEvidence>,
    pub mirror_pending: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct CreateDraftInput {
    pub title: String,
    pub nodes: Vec<NodeRef>,
    pub requirements_md: String,
    pub dev_md: String,
    pub extra_docs: Vec<(String, String)>,
    pub idempotency_key: Option<String>,
    pub actor: Actor,
}

#[derive(Debug, Clone)]
pub struct UpdateDocsInput {
    pub spec_id: SpecId,
    pub expected_revision: Revision,
    pub requirements_md: String,
    pub dev_md: String,
    pub extra_docs: Vec<(String, String)>,
    pub actor: Actor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorDrift {
    pub doc_name: String,
    pub db_content: String,
    pub disk_content: String,
}

/// Canonical task line example shared with prompts & contract tests.
pub fn canonical_task_example() -> &'static str {
    "- T1 [AC1] [N1] Implement order checkout endpoint"
}

pub fn content_digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

/// Extracts `AC#` identifiers declared in requirements markdown (e.g. `AC1`, `AC2`).
pub fn extract_ac_ids(requirements_md: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for token in requirements_md.split(|c: char| !c.is_ascii_alphanumeric()) {
        if let Some(rest) = token.strip_prefix("AC") {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                out.insert(token.to_owned());
            }
        }
    }
    out
}

/// Parses task lines of the form `- T1 [AC1] [N1] <title>` from `dev.md`.
pub fn parse_tasks(dev_md: &str) -> Result<Vec<SpecTask>> {
    let mut tasks = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for raw_line in dev_md.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix("- ") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        if !first
            .strip_prefix('T')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            continue;
        }
        if !seen_ids.insert(first.to_owned()) {
            return Err(CodialError::invalid_input(format!(
                "重复的任务编号：{first}"
            )));
        }

        let mut ac_refs = Vec::new();
        let mut node_refs = Vec::new();
        let mut title_parts = Vec::new();
        let mut in_title = false;
        for tok in parts {
            if !in_title && tok.starts_with('[') && tok.ends_with(']') {
                let inner = &tok[1..tok.len() - 1];
                if inner
                    .strip_prefix("AC")
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                {
                    ac_refs.push(inner.to_owned());
                    continue;
                }
                if inner
                    .strip_prefix('N')
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
                {
                    node_refs.push(inner.to_owned());
                    continue;
                }
            }
            in_title = true;
            title_parts.push(tok);
        }
        let title = title_parts.join(" ");
        if title.is_empty() {
            return Err(CodialError::invalid_input(format!(
                "任务 {first} 缺少标题，标准格式：{}",
                canonical_task_example()
            )));
        }
        tasks.push(SpecTask {
            id: first.to_owned(),
            title,
            ac_refs,
            node_refs,
            status: TaskStatus::Pending,
        });
    }
    Ok(tasks)
}

/// Validates that all task `[AC#]` and `[N#]` references exist in requirements & bound nodes.
pub fn validate_task_references(
    requirements_md: &str,
    nodes: &[SpecNodeBinding],
    tasks: &[SpecTask],
) -> Result<()> {
    let valid_acs = extract_ac_ids(requirements_md);
    let valid_nodes: BTreeSet<&str> = nodes.iter().map(|n| n.code.as_str()).collect();
    for t in tasks {
        for ac in &t.ac_refs {
            if !valid_acs.contains(ac) {
                return Err(CodialError::invalid_input(format!(
                    "任务 {} 引用了未定义的验收标准 [{}]",
                    t.id, ac
                )));
            }
        }
        for n in &t.node_refs {
            if !valid_nodes.contains(n.as_str()) {
                return Err(CodialError::invalid_input(format!(
                    "任务 {} 引用了未关联的节点 [{}]",
                    t.id, n
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_example_parses_cleanly() {
        let tasks = parse_tasks(canonical_task_example()).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, "T1");
        assert_eq!(tasks[0].ac_refs, vec!["AC1"]);
        assert_eq!(tasks[0].node_refs, vec!["N1"]);
    }
}
