use std::{env, fs, path::Path};

// Only inspect the selected provider. Tokens and account records belong to the CLI.
fn gemini_hint(dir: &Path) -> &'static str {
    let file = dir.join("settings.json");
    let selected = file
        .metadata()
        .ok()
        .filter(|m| m.is_file() && m.len() < 1024 * 1024)
        .and_then(|_| fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    match selected.as_ref().and_then(|v|v.pointer("/security/auth/selectedType")).and_then(|v|v.as_str()){
        Some("vertex-ai")=>"Gemini CLI 当前选择 Vertex AI。若要使用 Google 账号，请选择直接登录，再选择 Google。切换方式可能会修改 CLI 默认设置。",
        Some("oauth-personal")=>"Gemini CLI 已选择 Google 登录，将由 CLI 验证本机授权。",
        Some("gemini-api-key")=>"Gemini CLI 当前选择 API Key。若要使用 Google 账号，请选择直接登录。",
        _=>"由 Gemini CLI 验证当前认证方式。浏览器登录不能保证 CLI 已获授权。",
    }
}

pub fn hint(id: &str) -> &'static str {
    match id {
        "gemini" => env::home_dir()
            .map(|home| gemini_hint(&home.join(".gemini")))
            .unwrap_or("请检查 Gemini CLI 的认证方式。"),
        "antigravity" => "由 agy 尝试复用本机共享登录。若无法复用，请通过官方授权登录。",
        "codex" => "由 Codex 验证本机登录。模型访问权限取决于当前账号与工作区。",
        "claude-code" => "由 Claude Code 验证本机认证，桌面应用账号不一定可复用。",
        _ => "由 Agent 验证已有授权，未授权时请选择直接登录。",
    }
}

#[test]
fn provider_diagnostics_do_not_return_settings() {
    let dir = tempfile::tempdir().unwrap();
    for (value, label) in [
        ("vertex-ai", "Vertex AI"),
        ("oauth-personal", "Google"),
        ("gemini-api-key", "API Key"),
        ("private-other", "浏览器"),
    ] {
        fs::write(
            dir.path().join("settings.json"),
            serde_json::json!({"security":{"auth":{"selectedType":value}},"other":"private"})
                .to_string(),
        )
        .unwrap();
        let msg = gemini_hint(dir.path());
        assert!(msg.contains(label) && !msg.contains("private"));
    }
}
