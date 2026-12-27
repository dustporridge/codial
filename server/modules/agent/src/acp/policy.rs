use crate::managed::{acp_config::PermissionMode, chat_sync};
// Permission requests are untrusted. Never infer a tool identity from prose or
// grant persistent approval. CodeBuddy defers MCP calls through a named wrapper.
pub(super) fn sync_tool_allowed(call: &serde_json::Value) -> bool {
    let meta = &call["_meta"];
    let input = &call["rawInput"];
    // Antigravity categorizes even read-only MCP requests as execute.
    // Match both structured fields and the exact MCP title. Never allow shell execution.
    if call["kind"] == "execute" {
        return meta.get("codebuddy.ai/toolName").is_none()
            && input["ServerName"] == "codial"
            && input.as_object().is_some_and(|o| {
                o.keys()
                    .all(|k| matches!(k.as_str(), "ServerName" | "ToolName" | "Arguments"))
            })
            && input["ToolName"].as_str().is_some_and(|tool| {
                chat_sync::TOOLS.contains(&tool) && call["title"] == format!("MCP Tool {tool}")
            });
    }
    if meta.get("codebuddy.ai/runtimeSecurity").is_some()
        || !matches!(
            call["kind"].as_str(),
            None | Some("other" | "read" | "fetch" | "search")
        )
    {
        return false;
    }
    let qualified = |name: &str| {
        chat_sync::TOOLS.iter().any(|t| {
            name == format!("mcp__codial__{t}")
                || name == format!("codial.{t}")
                || name == format!("codial/{t}")
        })
    };
    let declared = meta["codebuddy.ai/toolName"].as_str();
    let server = input["server"]
        .as_str()
        .or_else(|| input["serverName"].as_str());
    if server.is_some_and(|s| s != "codial") {
        return false;
    }
    if declared == Some("DeferExecuteTool") {
        return input["toolName"].as_str().is_some_and(qualified);
    }
    if let Some(name) = declared {
        return qualified(name);
    }
    if let Some(server) = server {
        let tool = input["tool"]
            .as_str()
            .or_else(|| input["toolName"].as_str())
            .unwrap_or_default();
        return server == "codial" && (chat_sync::TOOLS.contains(&tool) || qualified(tool));
    }
    call["title"].as_str().is_some_and(qualified)
}

pub(super) fn should_auto_approve(
    mode: PermissionMode,
    read_only: bool,
    tool_kind: Option<&str>,
) -> bool {
    let lower = tool_kind.map(|s| s.to_ascii_lowercase());
    let is_safe_read = matches!(
        lower.as_deref(),
        Some("read" | "search" | "think" | "fetch")
    );
    let is_mutating = matches!(
        lower.as_deref(),
        Some("edit" | "delete" | "move" | "execute")
    );
    match mode {
        PermissionMode::Review => false,
        PermissionMode::Auto => is_safe_read,
        PermissionMode::Turbo => {
            if read_only {
                !is_mutating
            } else {
                true
            }
        }
    }
}

#[test]
fn policy_baseline() {
    use PermissionMode::*;
    for kind in ["read", "search", "think", "fetch"] {
        assert!(should_auto_approve(Auto, true, Some(kind)));
        assert!(!should_auto_approve(Review, false, Some(kind)));
    }
    for kind in ["edit", "move", "delete", "execute"] {
        assert!(!should_auto_approve(Turbo, true, Some(kind)));
        assert!(!should_auto_approve(Auto, false, Some(kind)));
        assert!(should_auto_approve(Turbo, false, Some(kind)));
    }
    assert!(should_auto_approve(Turbo, true, None));
}
