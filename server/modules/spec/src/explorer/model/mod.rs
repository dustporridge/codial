//! Human-managed changes. Definitions are versioned independently of scan results.
pub mod document;
pub mod trace;
pub use codial_shared::{Scope, Target};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Draft,
    Running,
    Done,
    Archived,
}

impl<'de> Deserialize<'de> for Stage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        match raw.as_str() {
            "draft" | "confirmed" => Ok(Self::Draft),
            "running" | "review" => Ok(Self::Running),
            "done" | "accepted" => Ok(Self::Done),
            "archived" | "cancelled" => Ok(Self::Archived),
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["draft", "running", "done", "archived"],
            )),
        }
    }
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
#[derive(Debug, Clone)]
pub struct EntryItem {
    pub checked: Option<bool>,
    pub id: String,
    pub text: String,
    pub sublines: Vec<String>,
}

fn parse_list_header(line: &str) -> Option<(Option<bool>, String, String)> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))?;
    let (checked, content) = if let Some(r) = rest.strip_prefix("[ ] ") {
        (Some(false), r.trim())
    } else if let Some(r) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        (Some(true), r.trim())
    } else {
        (None, rest.trim())
    };
    let (key, text) = content.split_once(' ')?;
    Some((checked, key.to_owned(), text.trim().to_owned()))
}

pub fn entries_with_meta(body: &str) -> Vec<EntryItem> {
    let mut fence = None;
    let mut out: Vec<EntryItem> = Vec::new();
    let mut current_indent: Option<usize> = None;

    for line in body.lines() {
        let s = line.trim_start();
        if let Some(f) = fence {
            if s.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = ["```", "~~~"].into_iter().find(|f| s.starts_with(f)) {
            fence = Some(f);
            continue;
        }
        let indent = line.len() - s.len();
        if let Some(base_indent) = current_indent {
            if !s.is_empty() && indent > base_indent {
                if let Some(last) = out.last_mut() {
                    last.sublines.push(s.to_owned());
                }
                continue;
            }
        }
        if let Some((checked, id, text)) = parse_list_header(line) {
            current_indent = Some(indent);
            out.push(EntryItem {
                checked,
                id,
                text,
                sublines: Vec::new(),
            });
        } else if !s.is_empty() {
            current_indent = None;
        }
    }
    out
}

pub fn entries(body: &str) -> Vec<(String, String)> {
    entries_with_meta(body)
        .into_iter()
        .map(|item| (item.id, item.text))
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
    pub fn sync_checked_tasks(&mut self) {
        let mut valid_tasks = BTreeSet::new();
        for item in entries_with_meta(&self.definition.execution) {
            if item.id.starts_with('T')
                && item.id.len() > 1
                && item.id[1..].bytes().all(|b| b.is_ascii_digit())
            {
                valid_tasks.insert(item.id.clone());
                if item.checked == Some(true) {
                    self.done.insert(item.id);
                }
            }
        }
        self.done.retain(|id| valid_tasks.contains(id));
    }

    pub fn advance(&mut self, action: &str) -> Result<(), &'static str> {
        use Stage::*;
        let d = &self.definition;
        if matches!(action, "run" | "start") && !self.trace().errors.is_empty() {
            return Err("存在无效编号、内容或引用，请检查追踪页");
        }
        self.stage = match (self.stage, action) {
            (Draft | Running, "save" | "supplement") => {
                self.sync_checked_tasks();
                self.stage
            }
            (Draft | Running, "run" | "start") => {
                ids(&d.execution, "T")?;
                Running
            }
            (Draft | Running, "progress") => {
                let tasks = ids(&d.execution, "T")?;
                if !self.done.is_subset(&tasks) {
                    return Err("存在无效的任务编号");
                }
                Running
            }
            (Draft | Running, "done") => Done,
            (Draft | Running | Done, "archive") => Archived,
            (Done | Archived, "reopen") => Running,
            _ => return Err("当前状态不允许此操作"),
        };
        Ok(())
    }
}
