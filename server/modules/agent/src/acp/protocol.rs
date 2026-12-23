use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: &'static str,
    pub id: u64,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcMessage {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub params: Option<Value>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: Option<Value>,
}

/// Detects whether a user message starts with a pure ACP slash command (e.g. `/compact`).
pub fn detect_slash_command(prompt: &str) -> Option<&str> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let token = trimmed.split_whitespace().next()?;
    let cmd = &token[1..];
    if cmd.is_empty()
        || !cmd
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some(cmd)
}

#[cfg(test)]
mod tests {
    use super::detect_slash_command;

    #[test]
    fn detects_slash_commands_cleanly() {
        assert_eq!(detect_slash_command("/compact"), Some("compact"));
        assert_eq!(detect_slash_command("  /plan-v2 arg"), Some("plan-v2"));
        assert_eq!(detect_slash_command("/not/a/cmd"), None);
        assert_eq!(detect_slash_command("hello /compact"), None);
    }
}
