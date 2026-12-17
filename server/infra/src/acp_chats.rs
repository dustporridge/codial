use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolCallRecord {
    pub tool_call_id: String,
    pub title: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDiffRecord {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageRecord {
    pub id: String,
    pub role: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ChatToolCallRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diffs: Vec<ChatDiffRecord>,
    pub created_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub agent_id: String,
    pub agent_name: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub message_count: usize,
    #[serde(default)]
    pub last_preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRecord {
    pub summary: ChatSummary,
    #[serde(default)]
    pub messages: Vec<ChatMessageRecord>,
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn chats_dir(root: &Path) -> PathBuf {
    root.join("codial").join("chats")
}

fn index_path(root: &Path) -> PathBuf {
    chats_dir(root).join("index.json")
}

fn chat_file_path(root: &Path, id: &str) -> Result<PathBuf> {
    let trimmed = id.trim();
    anyhow::ensure!(
        !trimmed.is_empty()
            && trimmed.len() <= 128
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "非法的会话 ID"
    );
    Ok(chats_dir(root).join(format!("{trimmed}.json")))
}

fn write_atomic_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let dir = path.parent().context("无效的会话存储路径")?;
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut tmp, value)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn derive_title(text: &str) -> String {
    let cleaned: String = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("新对话")
        .chars()
        .take(36)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "新对话".to_owned()
    } else if text.trim().chars().count() > 36 {
        format!("{trimmed}…")
    } else {
        trimmed.to_owned()
    }
}

pub fn derive_preview(text: &str) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let preview: String = single_line.chars().take(80).collect();
    if single_line.chars().count() > 80 {
        format!("{preview}…")
    } else {
        preview
    }
}

pub fn list(root: &Path) -> Result<Vec<ChatSummary>> {
    let path = index_path(root);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
    let mut items: Vec<ChatSummary> = serde_json::from_slice(&bytes).unwrap_or_default();
    items.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    Ok(items)
}

pub fn get(root: &Path, id: &str) -> Result<Option<ChatRecord>> {
    let path = chat_file_path(root, id)?;
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
    let record: ChatRecord =
        serde_json::from_slice(&bytes).with_context(|| path.display().to_string())?;
    Ok(Some(record))
}

pub fn save(root: &Path, record: &ChatRecord) -> Result<ChatSummary> {
    let path = chat_file_path(root, &record.summary.id)?;
    write_atomic_json(&path, record)?;

    let mut items = list(root).unwrap_or_default();
    if let Some(slot) = items.iter_mut().find(|item| item.id == record.summary.id) {
        *slot = record.summary.clone();
    } else {
        items.push(record.summary.clone());
    }
    items.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    write_atomic_json(&index_path(root), &items)?;
    Ok(record.summary.clone())
}

pub fn rename(root: &Path, id: &str, title: &str) -> Result<ChatSummary> {
    let title = title.trim();
    anyhow::ensure!(!title.is_empty(), "会话标题不能为空");
    let mut record = get(root, id)?.context("会话不存在")?;
    record.summary.title = title.chars().take(80).collect();
    record.summary.updated_at = now_millis();
    save(root, &record)
}

pub fn delete(root: &Path, id: &str) -> Result<bool> {
    let path = chat_file_path(root, id)?;
    let existed = if path.exists() {
        fs::remove_file(&path)?;
        true
    } else {
        false
    };
    let mut items = list(root).unwrap_or_default();
    let before = items.len();
    items.retain(|item| item.id != id);
    if items.len() != before {
        write_atomic_json(&index_path(root), &items)?;
        return Ok(true);
    }
    Ok(existed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record(id: &str, title: &str, updated_at: u64) -> ChatRecord {
        ChatRecord {
            summary: ChatSummary {
                id: id.into(),
                title: title.into(),
                agent_id: "codex".into(),
                agent_name: "Codex".into(),
                scope: "workspace".into(),
                project_id: None,
                module_id: None,
                created_at: updated_at,
                updated_at,
                message_count: 1,
                last_preview: "hello".into(),
            },
            messages: vec![ChatMessageRecord {
                id: "m1".into(),
                role: "user".into(),
                text: "hello".into(),
                thought: None,
                tool_calls: vec![],
                diffs: vec![],
                created_at: updated_at,
            }],
        }
    }

    #[test]
    fn saves_lists_renames_and_deletes_chats() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        save(root, &sample_record("chat-1", "First", 100)).unwrap();
        save(root, &sample_record("chat-2", "Second", 200)).unwrap();

        let items = list(root).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "chat-2");
        assert_eq!(items[1].id, "chat-1");

        let renamed = rename(root, "chat-1", "Renamed Title").unwrap();
        assert_eq!(renamed.title, "Renamed Title");
        let loaded = get(root, "chat-1").unwrap().unwrap();
        assert_eq!(loaded.summary.title, "Renamed Title");

        assert!(delete(root, "chat-2").unwrap());
        let after = list(root).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "chat-1");
    }

    #[test]
    fn rejects_path_traversal_chat_ids() {
        let dir = tempfile::tempdir().unwrap();
        assert!(get(dir.path(), "../evil").is_err());
        assert!(delete(dir.path(), "a/b").is_err());
    }
}
