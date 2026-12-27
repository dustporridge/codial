use codial_shared::{CodialError, Result, WorkspaceId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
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
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub message_count: usize,
    #[serde(default)]
    pub last_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRecord {
    pub summary: ChatSummary,
    #[serde(default)]
    pub messages: Vec<ChatMessageRecord>,
}

/// Persistent binding between a long-term chat ID and an ephemeral runtime session.
/// Runtime session IDs are NEVER used as long-term chat IDs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionBinding {
    pub chat_id: String,
    pub workspace_id: WorkspaceId,
    pub agent_id: String,
    pub model_id: Option<String>,
    pub permission_mode: String,
    pub account_identity: Option<String>,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthMethodInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Shared contract between Desktop direct-login UI and Server (`methodId`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectLoginRequest {
    pub agent_id: String,
    #[serde(rename = "methodId")]
    pub method_id: String,
    #[serde(
        default,
        rename = "targetVersion",
        skip_serializing_if = "Option::is_none"
    )]
    pub target_version: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum TaskAction {
    Install,
    Verify,
    ListAuthMethods,
    Authenticate {
        #[serde(rename = "methodId")]
        method_id: String,
    },
    Update,
    Uninstall {
        #[serde(default, rename = "clearData")]
        clear_data: bool,
    },
}

/// Platform-configured external MCP / Skill entry (distinct from Agent private tools & Codial MCP).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityEntry {
    pub id: String,
    pub kind: String,  // "external-mcp" | "skill"
    pub scope: String, // "global" | "workspace"
    pub enabled: bool,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityCatalog {
    pub entries: Vec<CapabilityEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptRequest {
    pub workspace_id: WorkspaceId,
    pub chat_id: String,
    pub agent_id: String,
    pub prompt: String,
    pub allowed_tools: BTreeSet<String>,
    pub account_identity: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolApprovalDecision {
    AllowOnce,
    AllowAlways,
    Deny { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RuntimeEvent {
    TextDelta {
        text: String,
    },
    ThoughtDelta {
        text: String,
    },
    ToolCallRequest {
        tool_call_id: String,
        tool_name: String,
        title: String,
    },
    ToolCallResult {
        tool_call_id: String,
        status: String,
    },
    Done,
    Cancelled,
    Error {
        message: String,
    },
}

pub fn validate_chat_id(chat_id: &str) -> Result<&str> {
    let trimmed = chat_id.trim();
    if trimmed != chat_id
        || trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(CodialError::invalid_input("非法的会话 ID"));
    }
    Ok(trimmed)
}

/// Generic conversation history compaction (stays in `codial-agent`).
pub fn build_history_summary(record: &ChatRecord) -> Option<String> {
    if record.messages.is_empty() {
        return None;
    }
    let start = record.messages.len().saturating_sub(6);
    let mut lines = vec![
        "[Previous Conversation History]".to_owned(),
        "以下是此前对话的最近几轮摘要，请在此基础上继续响应用户的新请求：".to_owned(),
    ];
    let mut budget = 3000usize;
    for msg in &record.messages[start..] {
        if budget == 0 {
            break;
        }
        let role = if msg.role == "user" {
            "User"
        } else {
            "Assistant"
        };
        let snippet: String = msg.text.trim().chars().take(budget.min(600)).collect();
        if snippet.is_empty() {
            continue;
        }
        budget = budget.saturating_sub(snippet.chars().count());
        lines.push(format!("{role}: {snippet}"));
    }
    if lines.len() <= 2 {
        None
    } else {
        Some(lines.join("\n"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetupBody {
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub install: bool,
    #[serde(default)]
    pub methods_only: bool,
    pub method_id: Option<String>,
    #[serde(default)]
    pub clear_data: bool,
}

impl SetupBody {
    pub fn into_task(self) -> anyhow::Result<TaskAction> {
        use anyhow::ensure;
        ensure!(
            !self.clear_data || self.action.as_deref() == Some("uninstall"),
            "清理数据仅适用于卸载"
        );
        ensure!(!(self.install && self.methods_only), "操作冲突");
        let legacy = if self.install {
            "install"
        } else if self.methods_only {
            "list-auth-methods"
        } else if self.method_id.is_some() {
            "authenticate"
        } else {
            "verify"
        };
        let action = self.action.as_deref().unwrap_or(legacy);
        ensure!(
            (!self.install && !self.methods_only) || action == legacy,
            "操作冲突"
        );
        ensure!(
            self.method_id.is_none() || action == "authenticate",
            "登录方式仅适用于授权"
        );
        Ok(match action {
            "install" => TaskAction::Install,
            "verify" => TaskAction::Verify,
            "list-auth-methods" => TaskAction::ListAuthMethods,
            "authenticate" => TaskAction::Authenticate {
                method_id: self
                    .method_id
                    .filter(|v| !v.trim().is_empty())
                    .ok_or_else(|| anyhow::anyhow!("缺少登录方式"))?,
            },
            "update" => TaskAction::Update,
            "uninstall" => TaskAction::Uninstall {
                clear_data: self.clear_data,
            },
            _ => anyhow::bail!("不支持的操作"),
        })
    }
}

#[cfg(test)]
mod setup_tests {
    use super::*;
    #[test]
    fn desktop_login_action_uses_method_id() {
        let request: SetupBody =
            serde_json::from_str(r#"{"action":"authenticate","methodId":"browser"}"#).unwrap();
        assert!(
            matches!(request.into_task().unwrap(),TaskAction::Authenticate{method_id,..} if method_id=="browser")
        );
        let missing: SetupBody = serde_json::from_str(r#"{"action":"authenticate"}"#).unwrap();
        assert!(missing.into_task().is_err());
    }
}
