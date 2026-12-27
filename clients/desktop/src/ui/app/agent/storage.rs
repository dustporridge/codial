//! Local persistence for per-agent preferences and per-session bindings.
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AgentPrefEntry {
    #[serde(default)]
    pub(super) permission_mode: Option<String>,
    #[serde(default)]
    pub(super) config_options: Vec<Value>,
    #[serde(default)]
    pub(super) selected: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) per_model: BTreeMap<String, BTreeMap<String,String>>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionPref {
    #[serde(default)]
    pub(super) agent: String,
    #[serde(default)]
    pub(super) selected: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) permission_mode: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionStore {
    #[serde(default)]
    pub(super) last_agent: String,
    #[serde(default)]
    pub(super) sessions: HashMap<String, SessionPref>,
    #[serde(default)]
    pub(super) bindings: HashMap<String, String>,
}

fn prefs_file_path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::PathBuf::from(home).join(".codial").join("desktop-agent-prefs.json"))
}

fn session_store_path() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        std::path::PathBuf::from(home)
            .join(".codial")
            .join("desktop-agent-sessions.json"),
    )
}

pub(super) fn load_agent_prefs() -> HashMap<String, AgentPrefEntry> {
    let Some(path) = prefs_file_path() else {
        return HashMap::new();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(super) fn save_agent_prefs(prefs: &HashMap<String, AgentPrefEntry>) {
    let Some(path) = prefs_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(path, json);
    }
}

pub(super) fn load_session_store() -> SessionStore {
    let Some(path) = session_store_path() else {
        return SessionStore::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(super) fn save_session_store(store: &SessionStore) {
    let Some(path) = session_store_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let _ = std::fs::write(path, json);
    }
}
