//! Human-managed changes. Definitions are versioned independently of scan results.
pub mod document;
pub mod trace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Scope {
    Workspace,
    Workbench {
        workbench_id: String,
    },
    Project {
        project_id: String,
    },
    Domain {
        domain_id: String,
    },
    Module {
        project_id: String,
        module_id: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Target {
    pub scope: Scope,
    pub label: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Core,
    Collaborator,
    Reference,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Association {
    #[serde(flatten)]
    pub target: Target,
    pub role: Role,
}

/// Retain the exact v2 representation when checking existing Markdown mirrors.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Nodes {
    Current { associations: Vec<Association> },
    Legacy { owner: Target, impacts: Vec<Target> },
}
impl Nodes {
    pub fn associations(&self) -> std::borrow::Cow<'_, [Association]> {
        match self {
            Self::Current { associations } => std::borrow::Cow::Borrowed(associations),
            Self::Legacy { owner, impacts } => std::borrow::Cow::Owned(
                std::iter::once(Association {
                    target: owner.clone(),
                    role: Role::Core,
                })
                .chain(impacts.iter().cloned().map(|target| Association {
                    target,
                    role: Role::Collaborator,
                }))
                .collect(),
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    pub title: String,
    #[serde(flatten)]
    pub nodes: Nodes,
    pub spec: String,
    pub execution: String,
    #[serde(default)]
    pub supplements: BTreeMap<String, String>,
    #[serde(default)]
    pub format_version: u8,
    #[serde(default)]
    pub node_keys: Vec<Scope>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Draft,
    Confirmed,
    Running,
    Review,
    Accepted,
    Archived,
    Cancelled,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub revision: u64,
    pub updated: i64,
    pub stage: Stage,
    pub definition: Definition,
    pub evidence: BTreeMap<String, String>,
    pub done: BTreeSet<String>,
    pub action: String,
    #[serde(default)]
    pub source: Option<String>,
}
pub fn entries(body: &str) -> Vec<(String, String)> {
    let mut fence = None;
    body.lines()
        .filter(|line| {
            let s = line.trim_start();
            if let Some(f) = fence {
                if s.starts_with(f) {
                    fence = None
                }
                return false;
            }
            fence = ["```", "~~~"].into_iter().find(|f| s.starts_with(f));
            fence.is_none()
        })
        .filter_map(|s| {
            let (key, text) = s.trim().strip_prefix("- ")?.split_once(' ')?;
            Some((key.to_owned(), text.trim().to_owned()))
        })
        .collect()
}
fn ids(body: &str, prefix: &str) -> Result<BTreeSet<String>, &'static str> {
    let mut seen = BTreeSet::new();
    for (id, text) in entries(body) {
        if !id.starts_with(prefix) || !id[prefix.len()..].starts_with(|c: char| c.is_ascii_digit())
        {
            continue;
        }
        let suffix = &id[prefix.len()..];
        if suffix.is_empty()
            || !suffix.bytes().all(|b| b.is_ascii_digit())
            || text.is_empty()
            || !seen.insert(id)
        {
            return Err("编号重复或格式错误，请使用 - AC1 内容 或 - T1 内容");
        }
    }
    if seen.is_empty() {
        return Err("请填写验收标准（- AC1 内容）和任务（- T1 内容）");
    }
    Ok(seen)
}
impl Record {
    pub fn advance(&mut self, action: &str) -> Result<(), &'static str> {
        use Stage::*;
        let d = &self.definition;
        if matches!(action, "plan" | "start" | "accept") && !self.trace().errors.is_empty() {
            return Err("存在无效编号、内容或引用，请检查追踪页");
        }
        if action == "confirm" && self.trace().invalid_requirements {
            return Err("请检查需求编号、内容与引用");
        }
        self.stage = match (self.stage, action) {
            (Draft | Confirmed, "supplement") => self.stage,
            (Draft, "confirm") => {
                ids(&d.spec, "AC")?;
                Confirmed
            }
            (Confirmed, "plan") => {
                ids(&d.execution, "T")?;
                Confirmed
            }
            (Confirmed, "start") => {
                ids(&d.execution, "T")?;
                Running
            }
            (Running, "progress")
            | (Review, "progress")
            | (Running, "review")
            | (Review, "accept") => {
                let tasks = ids(&d.execution, "T")?;
                let ac = ids(&d.spec, "AC")?;
                if !self.done.is_subset(&tasks)
                    || self
                        .evidence
                        .iter()
                        .any(|(k, v)| !ac.contains(k) || v.len() > 8192)
                {
                    return Err("任务或证据无效");
                }
                if action == "progress" {
                    self.stage
                } else {
                    if tasks != self.done {
                        return Err("仍有未完成的任务");
                    }
                    if action == "accept" {
                        if ac
                            .iter()
                            .any(|k| self.evidence.get(k).is_none_or(|v| v.trim().is_empty()))
                        {
                            return Err("请为每项验收标准填写人工验证证据");
                        }
                        Accepted
                    } else {
                        Review
                    }
                }
            }
            (Review, "return") => {
                self.evidence.clear();
                Running
            }
            (Accepted, "archive") => Archived,
            (Draft | Confirmed | Running | Review, "cancel") => Cancelled,
            (Draft | Confirmed | Running | Review, "save") => {
                if self.stage == Draft {
                    Draft
                } else {
                    self.done.clear();
                    self.evidence.clear();
                    Draft
                }
            }
            _ => return Err("当前状态不允许此操作"),
        };
        Ok(())
    }
}
