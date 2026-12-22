use std::{env, fs, path::Path};

pub struct AuthInspection {
    pub mode: Option<&'static str>,
    pub reusable: bool,
    pub warning: Option<&'static str>,
}

fn gemini_selected_type(dir: &Path) -> Option<String> {
    let file = dir.join("settings.json");
    let selected = file
        .metadata()
        .ok()
        .filter(|m| m.is_file() && m.len() < 1024 * 1024)
        .and_then(|_| fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    selected
        .as_ref()
        .and_then(|v| v.pointer("/security/auth/selectedType"))
        .and_then(|v| v.as_str())
        .map(str::to_owned)
}

// Only inspect the selected provider. Tokens and account records belong to the CLI.
fn gemini_hint(dir: &Path) -> &'static str {
    match gemini_selected_type(dir).as_deref() {
        Some("vertex-ai") => "Gemini CLI 当前选择 Vertex AI。若要使用 Google 账号，请选择直接登录，再选择 Google。切换方式可能会修改 CLI 默认设置。",
        Some("oauth-personal") => "Gemini CLI 已选择 Google 登录，将由 CLI 验证本机授权。",
        Some("gemini-api-key") => "Gemini CLI 当前选择 API Key。若要使用 Google 账号，请选择直接登录。",
        _ => "由 Gemini CLI 验证当前认证方式。浏览器登录不能保证 CLI 已获授权。",
    }
}

pub fn inspect(id: &str, local_cli: bool, desktop_detected: bool) -> AuthInspection {
    let Some(home) = env::home_dir() else {
        return AuthInspection {
            mode: None,
            reusable: desktop_detected,
            warning: None,
        };
    };
    inspect_in_home(id, &home, local_cli, desktop_detected)
}

fn inspect_in_home(
    id: &str,
    home: &Path,
    local_cli: bool,
    desktop_detected: bool,
) -> AuthInspection {
    // Only check presence of known non-secret state files/dirs or env vars; never read or return tokens.
    match id {
        "gemini" => {
            let dir = home.join(".gemini");
            let selected = gemini_selected_type(&dir);
            let has_oauth = dir.join("oauth_creds.json").is_file();
            let has_api_key = env::var_os("GEMINI_API_KEY").is_some();
            let has_gcp = env::var_os("GOOGLE_CLOUD_PROJECT").is_some()
                || env::var_os("GOOGLE_APPLICATION_CREDENTIALS").is_some();
            match selected.as_deref() {
                Some("oauth-personal") => AuthInspection {
                    mode: Some("Google 账号"),
                    reusable: has_oauth,
                    warning: (!has_oauth)
                        .then_some("已选择 Google 登录但缺少本地凭据，请点击直接登录完成授权"),
                },
                Some("vertex-ai") => AuthInspection {
                    mode: Some(if has_gcp {
                        "Vertex AI"
                    } else {
                        "Vertex AI（未配项目）"
                    }),
                    reusable: has_gcp,
                    warning: (!has_gcp).then_some(
                        "当前为 Vertex AI 但未配置 GCP 项目环境变量，建议点击直接登录切换为 Google 账号",
                    ),
                },
                Some("gemini-api-key") => AuthInspection {
                    mode: Some("API Key"),
                    reusable: has_api_key,
                    warning: (!has_api_key)
                        .then_some("当前为 API Key 模式但未检测到 GEMINI_API_KEY，建议切换登录方式"),
                },
                _ => AuthInspection {
                    mode: if has_oauth {
                        Some("Google 账号")
                    } else if has_api_key {
                        Some("API Key")
                    } else {
                        None
                    },
                    reusable: has_oauth || has_api_key,
                    warning: None,
                },
            }
        }
        "codex" => {
            if home.join(".codex/auth.json").is_file() {
                AuthInspection {
                    mode: Some("Codex CLI"),
                    reusable: true,
                    warning: None,
                }
            } else if env::var_os("OPENAI_API_KEY").is_some() {
                AuthInspection {
                    mode: Some("OPENAI_API_KEY"),
                    reusable: true,
                    warning: None,
                }
            } else {
                AuthInspection {
                    mode: desktop_detected.then_some("桌面应用"),
                    reusable: desktop_detected,
                    warning: None,
                }
            }
        }
        "claude-code" => {
            if home.join(".claude/.credentials.json").is_file()
                || home.join(".claude.json").is_file()
            {
                AuthInspection {
                    mode: Some("Claude CLI"),
                    reusable: true,
                    warning: None,
                }
            } else if env::var_os("ANTHROPIC_API_KEY").is_some() {
                AuthInspection {
                    mode: Some("ANTHROPIC_API_KEY"),
                    reusable: true,
                    warning: None,
                }
            } else {
                AuthInspection {
                    mode: None,
                    reusable: false,
                    warning: None,
                }
            }
        }
        "antigravity" => AuthInspection {
            mode: (desktop_detected || local_cli).then_some("Antigravity"),
            reusable: desktop_detected || local_cli,
            warning: None,
        },
        "copilot" => {
            let ok = home.join(".config/github-copilot/hosts.json").is_file()
                || home.join(".config/gh/hosts.yml").is_file()
                || env::var_os("GITHUB_TOKEN").is_some();
            AuthInspection {
                mode: ok.then_some("GitHub"),
                reusable: ok,
                warning: None,
            }
        }
        "opencode" => {
            let ok = home.join(".local/share/opencode/auth.json").is_file()
                || home.join(".config/opencode").is_dir();
            AuthInspection {
                mode: ok.then_some("OpenCode"),
                reusable: ok,
                warning: None,
            }
        }
        "qwen" => {
            let ok = home.join(".qwen/oauth_creds.json").is_file()
                || home.join(".qwen/settings.json").is_file();
            AuthInspection {
                mode: ok.then_some("Qwen CLI"),
                reusable: ok,
                warning: None,
            }
        }
        "kimi" => {
            let ok = home.join(".kimi").is_dir() || env::var_os("MOONSHOT_API_KEY").is_some();
            AuthInspection {
                mode: ok.then_some("Kimi"),
                reusable: ok,
                warning: None,
            }
        }
        _ => AuthInspection {
            mode: None,
            reusable: desktop_detected || local_cli,
            warning: None,
        },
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

/// Return per-agent environment variables that redirect credentials/config into a
/// Codial-managed isolated directory, so "direct login" can use a separate account
/// without touching the user's host CLI/desktop credentials.
pub fn isolation_env(pkg_id: &str, dir: &Path) -> Vec<(String, String)> {
    let root = dir.to_string_lossy().into_owned();
    let cfg_dir = dir.join("config");
    let data_dir = dir.join("data");
    let _ = fs::create_dir_all(&cfg_dir);
    let _ = fs::create_dir_all(&data_dir);
    let cfg_str = cfg_dir.to_string_lossy().into_owned();
    let data_str = data_dir.to_string_lossy().into_owned();
    match pkg_id {
        "codex" => vec![("CODEX_HOME".into(), root)],
        "claude-code" => vec![("CLAUDE_CONFIG_DIR".into(), root)],
        "gemini" => vec![
            ("GEMINI_CLI_HOME".into(), root.clone()),
            ("HOME".into(), root.clone()),
            ("USERPROFILE".into(), root),
        ],
        "opencode" => vec![
            ("XDG_CONFIG_HOME".into(), cfg_str),
            ("XDG_DATA_HOME".into(), data_str),
            ("HOME".into(), root.clone()),
            ("USERPROFILE".into(), root),
        ],
        "qwen" => vec![("HOME".into(), root.clone()), ("USERPROFILE".into(), root)],
        _ => vec![
            ("XDG_CONFIG_HOME".into(), cfg_str),
            ("XDG_DATA_HOME".into(), data_str),
        ],
    }
}

/// After an explicit ACP `authenticate(method_id)` succeeds, sync the CLI's persisted
/// auth mode when the CLI itself fails to update it (e.g. Gemini CLI keeping old `vertex-ai`).
pub fn sync_selected_auth_method(
    pkg_id: &str,
    method_id: &str,
    auth_scope: crate::managed::acp_config::AuthScope,
    agent_id: &str,
) -> anyhow::Result<()> {
    let base = match auth_scope {
        crate::managed::acp_config::AuthScope::Isolated => {
            crate::managed::acp_config::isolated_auth_dir(agent_id)?
        }
        crate::managed::acp_config::AuthScope::Shared => {
            let Some(home) = env::home_dir() else {
                return Ok(());
            };
            home
        }
    };
    sync_selected_auth_method_in_home(pkg_id, method_id, &base)
}

fn sync_selected_auth_method_in_home(id: &str, method_id: &str, home: &Path) -> anyhow::Result<()> {
    if id != "gemini" {
        return Ok(());
    }
    if !matches!(method_id, "oauth-personal" | "gemini-api-key" | "vertex-ai") {
        return Ok(());
    }
    let dir = home.join(".gemini");
    fs::create_dir_all(&dir)?;
    let file = dir.join("settings.json");
    let mut root = if file.is_file() {
        serde_json::from_slice::<serde_json::Value>(&fs::read(&file)?)
            .unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };
    if !root.is_object() {
        root = serde_json::json!({});
    }
    let sec = root
        .as_object_mut()
        .unwrap()
        .entry("security")
        .or_insert_with(|| serde_json::json!({}));
    if !sec.is_object() {
        *sec = serde_json::json!({});
    }
    let auth = sec
        .as_object_mut()
        .unwrap()
        .entry("auth")
        .or_insert_with(|| serde_json::json!({}));
    if !auth.is_object() {
        *auth = serde_json::json!({});
    }
    auth.as_object_mut().unwrap().insert(
        "selectedType".to_owned(),
        serde_json::Value::String(method_id.to_owned()),
    );
    fs::write(&file, serde_json::to_vec_pretty(&root)?)?;
    Ok(())
}

/// Clear host CLI authentication state ONLY when explicitly requested by the user
/// (e.g. to switch accounts on shared-credential CLIs like `agy logout`).
pub async fn clear_host_cli_auth(id: &str, executable: Option<&Path>) -> anyhow::Result<()> {
    if id == "antigravity" {
        if let Some(exe) = executable.filter(|p| p.is_file()) {
            let mut cmd = tokio::process::Command::new(exe);
            cmd.arg("logout")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            let _ = tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output()).await;
        }
        return Ok(());
    }
    let Some(home) = env::home_dir() else {
        return Ok(());
    };
    clear_local_auth_in_home(id, &home)
}

fn remove_if_exists(path: &Path) -> anyhow::Result<()> {
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn clear_local_auth_in_home(id: &str, home: &Path) -> anyhow::Result<()> {
    match id {
        "gemini" => {
            let dir = home.join(".gemini");
            remove_if_exists(&dir.join("oauth_creds.json"))?;
            let file = dir.join("settings.json");
            if file.is_file() {
                if let Ok(mut root) = serde_json::from_slice::<serde_json::Value>(&fs::read(&file)?)
                {
                    if let Some(auth) = root
                        .get_mut("security")
                        .and_then(|s| s.get_mut("auth"))
                        .and_then(|a| a.as_object_mut())
                    {
                        auth.remove("selectedType");
                        fs::write(&file, serde_json::to_vec_pretty(&root)?)?;
                    }
                }
            }
        }
        "codex" => {
            remove_if_exists(&home.join(".codex/auth.json"))?;
        }
        "claude-code" => {
            remove_if_exists(&home.join(".claude/.credentials.json"))?;
        }
        "opencode" => {
            remove_if_exists(&home.join(".local/share/opencode/auth.json"))?;
        }
        "qwen" => {
            remove_if_exists(&home.join(".qwen/oauth_creds.json"))?;
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn gemini_auth_sync_and_logout_preserve_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let gemini = dir.path().join(".gemini");
    fs::create_dir_all(&gemini).unwrap();
    fs::write(
        gemini.join("settings.json"),
        r#"{"theme":"dark","security":{"auth":{"selectedType":"vertex-ai"}}}"#,
    )
    .unwrap();
    fs::write(gemini.join("oauth_creds.json"), "{}").unwrap();

    sync_selected_auth_method_in_home("gemini", "oauth-personal", dir.path()).unwrap();
    let after_sync: serde_json::Value =
        serde_json::from_slice(&fs::read(gemini.join("settings.json")).unwrap()).unwrap();
    assert_eq!(after_sync["theme"], "dark");
    assert_eq!(
        after_sync
            .pointer("/security/auth/selectedType")
            .and_then(|v| v.as_str()),
        Some("oauth-personal")
    );

    clear_local_auth_in_home("gemini", dir.path()).unwrap();
    assert!(!gemini.join("oauth_creds.json").exists());
    let after_logout: serde_json::Value =
        serde_json::from_slice(&fs::read(gemini.join("settings.json")).unwrap()).unwrap();
    assert_eq!(after_logout["theme"], "dark");
    assert!(after_logout
        .pointer("/security/auth/selectedType")
        .is_none());
}

#[test]
fn detects_reusable_auth_presence_without_reading_secrets() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!inspect_in_home("codex", dir.path(), false, false).reusable);
    fs::create_dir_all(dir.path().join(".codex")).unwrap();
    fs::write(dir.path().join(".codex/auth.json"), "{}").unwrap();
    let codex = inspect_in_home("codex", dir.path(), false, false);
    assert!(codex.reusable);
    assert_eq!(codex.mode, Some("Codex CLI"));

    assert!(!inspect_in_home("gemini", dir.path(), false, false).reusable);
    fs::create_dir_all(dir.path().join(".gemini")).unwrap();
    fs::write(
        dir.path().join(".gemini/settings.json"),
        r#"{"security":{"auth":{"selectedType":"vertex-ai"}}}"#,
    )
    .unwrap();
    let vertex = inspect_in_home("gemini", dir.path(), false, false);
    if env::var_os("GOOGLE_CLOUD_PROJECT").is_none()
        && env::var_os("GOOGLE_APPLICATION_CREDENTIALS").is_none()
    {
        assert!(!vertex.reusable);
        assert!(vertex.warning.is_some());
    }
    fs::write(
        dir.path().join(".gemini/settings.json"),
        r#"{"security":{"auth":{"selectedType":"oauth-personal"}}}"#,
    )
    .unwrap();
    fs::write(dir.path().join(".gemini/oauth_creds.json"), "{}").unwrap();
    let oauth = inspect_in_home("gemini", dir.path(), false, false);
    assert!(oauth.reusable);
    assert_eq!(oauth.mode, Some("Google 账号"));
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
