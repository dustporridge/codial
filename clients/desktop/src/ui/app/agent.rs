mod settings;
use super::*;
use crate::api::acp::endpoint;
use gpui::ScrollHandle;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentPrefEntry {
    #[serde(default)]
    config_options: Vec<Value>,
    #[serde(default)]
    selected: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SessionPref {
    #[serde(default)]
    agent: String,
    #[serde(default)]
    selected: BTreeMap<String, String>,
    #[serde(default)]
    permission_mode: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionStore {
    #[serde(default)]
    sessions: HashMap<String, SessionPref>,
    #[serde(default)]
    bindings: HashMap<String, String>,
}

fn prefs_file_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::PathBuf::from(home).join(".codial").join("desktop-agent-prefs.json"))
}

fn session_store_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        std::path::PathBuf::from(home)
            .join(".codial")
            .join("desktop-agent-sessions.json"),
    )
}

fn load_agent_prefs() -> HashMap<String, AgentPrefEntry> {
    let Some(path) = prefs_file_path() else {
        return HashMap::new();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_agent_prefs(prefs: &HashMap<String, AgentPrefEntry>) {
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

fn load_session_store() -> SessionStore {
    let Some(path) = session_store_path() else {
        return SessionStore::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_session_store(store: &SessionStore) {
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum ToolChip {
    CodialWorkspace,
    CodialProject { project_id: String, name: String },
    SpecCreate,
    SpecRun { spec_id: String, title: String },
    SpecCheck { spec_id: String, title: String },
    Native { name: String },
}

impl ToolChip {
    fn icon(&self) -> &'static str {
        match self {
            Self::CodialWorkspace | Self::CodialProject { .. } => "✦",
            Self::SpecCreate | Self::SpecRun { .. } | Self::SpecCheck { .. } => "✦",
            Self::Native { name } => native_cmd_icon(name),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::CodialWorkspace => "codial · 工作台".into(),
            Self::CodialProject { name, .. } => format!("codial · {name}"),
            Self::SpecCreate => "spec-create".into(),
            Self::SpecRun { title, .. } => format!("spec-run · {title}"),
            Self::SpecCheck { title, .. } => format!("spec-check · {title}"),
            Self::Native { name } => name.clone(),
        }
    }

    fn is_platform(&self) -> bool {
        !matches!(self, Self::Native { .. })
    }
}

fn native_cmd_icon(name: &str) -> &'static str {
    match name.to_ascii_lowercase().as_str() {
        "compact" => "⇕",
        "goal" => "⏱",
        "browser" => "🌐",
        "plan" => "☰",
        "schedule" => "◔",
        "teamwork" => "⌘",
        "grill-me" => "💬",
        "btw" => "✎",
        _ => "/",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SlashStage {
    #[default]
    Root,
    CodialTarget,
    SpecRunTarget,
    SpecCheckTarget,
}

#[derive(Clone, Debug)]
enum SlashOptionAction {
    EnterStage(SlashStage),
    AttachChip(ToolChip),
}

#[derive(Clone, Debug)]
struct SlashOption {
    icon: &'static str,
    name: String,
    description: String,
    badge: Option<String>,
    is_platform: bool,
    action: SlashOptionAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QueuedTurn {
    display: String,
    content: String,
    action: Option<String>,
    action_project_id: Option<String>,
    action_spec_id: Option<String>,
}

impl QueuedTurn {
    fn plain(text: String) -> Self {
        Self {
            display: text.clone(),
            content: text,
            action: None,
            action_project_id: None,
            action_spec_id: None,
        }
    }
}

#[derive(Clone, Default)]
struct ChatTabSnapshot {
    id: u64,
    title: String,
    agent: String,
    scope: Value,
    chat_id: Option<String>,
    binding_key: Option<String>,
    session: Value,
    messages: Vec<(String, String)>,
    pending: VecDeque<Value>,
    notice: String,
    busy: bool,
    accepted: bool,
    queued_messages: VecDeque<QueuedTurn>,
    active_tools: Vec<ToolChip>,
    interrupting: bool,
    pending_cancel: bool,
    user_stopped: bool,
    expanded_tool_groups: HashSet<usize>,
    expanded_user_messages: HashSet<usize>,
    external_busy: bool,
    skill: String,
    draft: String,
    session_configs: BTreeMap<String, String>,
    permission_mode: Option<String>,
}

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn rows<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Page {
    #[default]
    Chat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SlashCommand {
    name: String,
    description: String,
    input_hint: Option<String>,
}

/// Detects `/<query>` only when `/` starts the current cursor line (ignoring leading spaces),
/// returning `(slash_byte_start, cursor_byte_end, query_after_slash)`.
fn slash_line_range(text: &str, cursor: usize) -> Option<(usize, usize, &str)> {
    let cur = text.floor_char_boundary(cursor.min(text.len()));
    let line_start = text[..cur].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &text[line_start..cur];
    let trimmed = prefix.trim_start_matches([' ', '\t']);
    let rest = trimmed.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    let slash_pos = cur - trimmed.len();
    Some((slash_pos, cur, rest))
}

#[cfg(test)]
fn slash_query(text: &str) -> Option<&str> {
    slash_line_range(text, text.len()).map(|(_, _, q)| q)
}

fn filter_slash_commands(commands: &[SlashCommand], query: &str) -> Vec<SlashCommand> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return commands.to_vec();
    }
    let mut prefix_hits = Vec::new();
    let mut name_hits = Vec::new();
    let mut desc_hits = Vec::new();
    for cmd in commands {
        let name_lc = cmd.name.to_ascii_lowercase();
        let desc_lc = cmd.description.to_ascii_lowercase();
        if name_lc.starts_with(&q) {
            prefix_hits.push(cmd.clone());
        } else if name_lc.contains(&q) {
            name_hits.push(cmd.clone());
        } else if desc_lc.contains(&q) {
            desc_hits.push(cmd.clone());
        }
    }
    prefix_hits.extend(name_hits);
    prefix_hits.extend(desc_hits);
    prefix_hits
}

#[derive(Default)]
pub(super) struct Agent {
    page: Page,
    catalog: Value,
    agent: String,
    scope: Value,
    history: Vec<Value>,
    history_open: bool,
    agent_menu_open: bool,
    model_menu_open: bool,
    perm_menu_open: bool,
    slash_menu_open: bool,
    slash_stage: SlashStage,
    slash_refreshing: bool,
    slash_dismissed_text: Option<String>,
    pub(super) slash_index: usize,
    active_model_hover: Option<String>,
    queued_messages: VecDeque<QueuedTurn>,
    active_tools: Vec<ToolChip>,
    interrupting: bool,
    pending_cancel: bool,
    user_stopped: bool,
    expanded_tool_groups: HashSet<usize>,
    expanded_user_messages: HashSet<usize>,
    prefs: HashMap<String, AgentPrefEntry>,
    prefs_loaded: bool,
    session_store: SessionStore,
    auto_prepared_agents: HashSet<String>,
    active_tab_id: u64,
    next_tab_id: u64,
    tabs: Vec<ChatTabSnapshot>,
    tab_title: String,
    binding_key: Option<String>,
    session_configs: BTreeMap<String, String>,
    permission_mode: Option<String>,
    chat_id: Option<String>,
    session: Value,
    messages: Vec<(String, String)>,
    pending: VecDeque<Value>,
    notice: String,
    pub(super) busy: bool,
    loading: bool,
    accepted: bool,
    scroll: ScrollHandle,
    task: Value,
    external_busy: bool,
    settings: settings::Settings,
    skill: String,
}

#[derive(Clone, Copy)]
pub(super) enum Request {
    Agents,
    History,
    Chat,
    DeleteChat,
    CapSave,
    Probe,
    Discover,
    Mode,
    Prepare,
    StopTask,
    Config,
    Permission,
    Cancel,
    Save,
}
pub(super) enum Update {
    Response(Request, Result<Value, String>),
    Session(u64, Value),
    Task(Value),
    Stream(u64, Value),
    Failure(u64, String),
}

impl Agent {
    pub(super) fn initialized(&self) -> bool {
        !self.scope.is_null()
    }
    fn task_running(&self) -> bool {
        matches!(
            field(&self.task, "status"),
            "running" | "saving" | "cancelling"
        )
    }
    fn sid(&self) -> Option<&str> {
        self.session["sessionId"].as_str()
    }
    fn ensure_prefs_loaded(&mut self) {
        if !self.prefs_loaded {
            self.prefs = load_agent_prefs();
            self.session_store = load_session_store();
            self.prefs_loaded = true;
        }
        self.ensure_tabs_initialized();
    }
    fn ensure_tabs_initialized(&mut self) {
        if self.tabs.is_empty() {
            let id = if self.next_tab_id == 0 {
                1
            } else {
                self.next_tab_id
            };
            self.next_tab_id = id + 1;
            self.active_tab_id = id;
            self.tabs.push(ChatTabSnapshot {
                id,
                title: self.tab_title.clone(),
                agent: self.agent.clone(),
                scope: self.scope.clone(),
                chat_id: self.chat_id.clone(),
                binding_key: self.binding_key.clone(),
                session: self.session.clone(),
                messages: self.messages.clone(),
                pending: self.pending.clone(),
                notice: self.notice.clone(),
                busy: self.busy,
                accepted: self.accepted,
                queued_messages: self.queued_messages.clone(),
                active_tools: self.active_tools.clone(),
                interrupting: self.interrupting,
                pending_cancel: self.pending_cancel,
                user_stopped: self.user_stopped,
                expanded_tool_groups: self.expanded_tool_groups.clone(),
                expanded_user_messages: self.expanded_user_messages.clone(),
                external_busy: self.external_busy,
                skill: self.skill.clone(),
                draft: String::new(),
                session_configs: self.session_configs.clone(),
                permission_mode: self.permission_mode.clone(),
            });
        }
    }
    fn effective_permission_mode(&self) -> &str {
        if self.scope["profile"] == "spec-plan" {
            return "review";
        }
        self.permission_mode
            .as_deref()
            .or(self.session["permissionMode"].as_str())
            .or(self.catalog["permissionMode"].as_str())
            .unwrap_or("auto")
    }
    fn effective_selected_configs(&self) -> BTreeMap<String, String> {
        let mut merged = self
            .prefs
            .get(&self.agent)
            .map(|p| p.selected.clone())
            .unwrap_or_default();
        for (k, v) in &self.session_configs {
            merged.insert(k.clone(), v.clone());
        }
        merged
    }
    fn set_tab_permission_mode(&mut self, mode: &str) {
        self.ensure_prefs_loaded();
        self.permission_mode = Some(mode.to_owned());
        self.session["permissionMode"] = json!(mode);
        self.persist_active_session_pref();
    }
    fn persist_active_session_pref(&mut self) {
        if !self.prefs_loaded {
            return;
        }
        let mut dirty = false;
        if let Some(cid) = self.chat_id.as_deref().filter(|s| !s.is_empty()) {
            let pref = SessionPref {
                agent: self.agent.clone(),
                selected: self.effective_selected_configs(),
                permission_mode: Some(self.effective_permission_mode().to_owned()),
            };
            self.session_store.sessions.insert(cid.to_owned(), pref);
            dirty = true;
            if let Some(bkey) = self.binding_key.as_deref().filter(|s| !s.is_empty()) {
                self.session_store
                    .bindings
                    .insert(bkey.to_owned(), cid.to_owned());
            }
        }
        if dirty {
            save_session_store(&self.session_store);
        }
    }
    fn restore_session_pref(&mut self, chat_id: &str) {
        self.ensure_prefs_loaded();
        if let Some(pref) = self.session_store.sessions.get(chat_id).cloned() {
            if !pref.agent.is_empty() {
                self.agent = pref.agent;
            }
            self.session_configs = pref.selected;
            self.permission_mode = pref.permission_mode;
        } else {
            self.session_configs.clear();
            self.permission_mode = None;
        }
    }
    fn active_tab_display_title(&self) -> String {
        if !self.tab_title.trim().is_empty() {
            return self.tab_title.clone();
        }
        if let Some(cid) = self.chat_id.as_deref()
            && let Some(t) = self
                .history
                .iter()
                .find(|c| field(c, "id") == cid)
                .map(|c| field(c, "title"))
                .filter(|t| !t.trim().is_empty())
        {
            return t.to_owned();
        }
        if let Some((_, first_user)) = self.messages.iter().find(|(r, _)| r == "user") {
            let line = first_user.lines().next().unwrap_or("").trim();
            if !line.is_empty() {
                return line.chars().take(24).collect();
            }
        }
        "新会话".to_owned()
    }
    fn save_active_into_tabs(&mut self, current_draft: String) {
        self.ensure_tabs_initialized();
        let display_title = self.active_tab_display_title();
        if let Some(slot) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id) {
            slot.title = display_title;
            slot.agent = self.agent.clone();
            slot.scope = self.scope.clone();
            slot.chat_id = self.chat_id.clone();
            slot.binding_key = self.binding_key.clone();
            slot.session = self.session.clone();
            slot.messages = self.messages.clone();
            slot.pending = self.pending.clone();
            slot.notice = self.notice.clone();
            slot.busy = self.busy;
            slot.accepted = self.accepted;
            slot.queued_messages = self.queued_messages.clone();
            slot.active_tools = self.active_tools.clone();
            slot.interrupting = self.interrupting;
            slot.pending_cancel = self.pending_cancel;
            slot.user_stopped = self.user_stopped;
            slot.expanded_tool_groups = self.expanded_tool_groups.clone();
            slot.expanded_user_messages = self.expanded_user_messages.clone();
            slot.external_busy = self.external_busy;
            slot.skill = self.skill.clone();
            slot.draft = current_draft;
            slot.session_configs = self.session_configs.clone();
            slot.permission_mode = self.permission_mode.clone();
        }
    }
    fn load_tab_from_snapshot(&mut self, snap: &ChatTabSnapshot) {
        self.active_tab_id = snap.id;
        self.tab_title = snap.title.clone();
        if !snap.agent.is_empty() {
            self.agent = snap.agent.clone();
        }
        self.scope = snap.scope.clone();
        self.chat_id = snap.chat_id.clone();
        self.binding_key = snap.binding_key.clone();
        self.session = snap.session.clone();
        self.messages = snap.messages.clone();
        self.pending = snap.pending.clone();
        self.notice = snap.notice.clone();
        self.busy = snap.busy;
        self.accepted = snap.accepted;
        self.queued_messages = snap.queued_messages.clone();
        self.active_tools = snap.active_tools.clone();
        self.interrupting = snap.interrupting;
        self.pending_cancel = snap.pending_cancel;
        self.user_stopped = snap.user_stopped;
        self.expanded_tool_groups = snap.expanded_tool_groups.clone();
        self.expanded_user_messages = snap.expanded_user_messages.clone();
        self.external_busy = snap.external_busy;
        self.skill = snap.skill.clone();
        self.session_configs = snap.session_configs.clone();
        self.permission_mode = snap.permission_mode.clone();
        self.close_popovers();
        self.scroll.scroll_to_bottom();
    }
    fn switch_tab_inner(&mut self, target_id: u64, current_draft: String) -> Option<String> {
        self.ensure_tabs_initialized();
        if target_id == self.active_tab_id {
            return None;
        }
        let target = self.tabs.iter().find(|t| t.id == target_id)?.clone();
        self.save_active_into_tabs(current_draft);
        self.load_tab_from_snapshot(&target);
        Some(target.draft)
    }
    fn open_new_tab_inner(
        &mut self,
        current_draft: String,
        title: String,
        scope: Value,
        binding_key: Option<String>,
    ) -> u64 {
        self.ensure_tabs_initialized();
        self.save_active_into_tabs(current_draft);
        let id = self.next_tab_id.max(1);
        self.next_tab_id = id + 1;
        let default_agent = self.agent.clone();
        let snap = ChatTabSnapshot {
            id,
            title,
            agent: default_agent,
            scope,
            binding_key,
            ..Default::default()
        };
        self.tabs.push(snap.clone());
        self.load_tab_from_snapshot(&snap);
        id
    }
    fn close_tab_inner(&mut self, target_id: u64, current_draft: String) -> Option<String> {
        self.ensure_tabs_initialized();
        if self.tabs.len() <= 1 {
            self.reset_chat();
            self.tab_title.clear();
            self.binding_key = None;
            self.session_configs.clear();
            self.permission_mode = None;
            self.save_active_into_tabs(String::new());
            return Some(String::new());
        }
        let Some(pos) = self.tabs.iter().position(|t| t.id == target_id) else {
            return None;
        };
        if target_id != self.active_tab_id {
            self.tabs.remove(pos);
            return None;
        }
        self.save_active_into_tabs(current_draft);
        self.tabs.remove(pos);
        let next_idx = pos.min(self.tabs.len() - 1);
        let next_snap = self.tabs[next_idx].clone();
        self.load_tab_from_snapshot(&next_snap);
        Some(next_snap.draft)
    }
    fn effective_config_options(&self) -> Vec<Value> {
        let live = rows(&self.session["capabilities"]["session"], "configOptions");
        let base: Vec<Value> = if !live.is_empty() {
            live.to_vec()
        } else {
            self.prefs
                .get(&self.agent)
                .map(|p| p.config_options.clone())
                .unwrap_or_default()
        };
        let selected = self.effective_selected_configs();
        if selected.is_empty() {
            base
        } else {
            base.into_iter()
                .map(|mut opt| {
                    let id = field(&opt, "id").to_owned();
                    if let Some(sel) = selected.get(&id) {
                        opt["currentValue"] = json!(sel);
                    }
                    opt
                })
                .collect()
        }
    }
    fn record_session_options(&mut self, opts: &[Value]) {
        if self.agent.is_empty() || opts.is_empty() {
            return;
        }
        self.ensure_prefs_loaded();
        let entry = self.prefs.entry(self.agent.clone()).or_default();
        entry.config_options = opts.to_vec();
        for opt in opts {
            let id = field(opt, "id");
            let cur = field(opt, "currentValue");
            if !id.is_empty() && !cur.is_empty() {
                entry.selected.insert(id.to_owned(), cur.to_owned());
                self.session_configs
                    .entry(id.to_owned())
                    .or_insert_with(|| cur.to_owned());
            }
        }
        save_agent_prefs(&self.prefs);
        self.persist_active_session_pref();
    }
    fn set_local_pref(&mut self, key: &str, val: &str) {
        if self.agent.is_empty() {
            return;
        }
        self.ensure_prefs_loaded();
        self.session_configs.insert(key.to_owned(), val.to_owned());
        let entry = self.prefs.entry(self.agent.clone()).or_default();
        entry.selected.insert(key.to_owned(), val.to_owned());
        for opt in &mut entry.config_options {
            if field(opt, "id") == key {
                opt["currentValue"] = json!(val);
            }
        }
        save_agent_prefs(&self.prefs);
        self.persist_active_session_pref();
    }
    fn reset_chat(&mut self) {
        self.skill.clear();
        self.external_busy = false;
        self.session = Value::Null;
        self.chat_id = None;
        self.messages.clear();
        self.pending.clear();
        self.queued_messages.clear();
        self.active_tools.clear();
        self.interrupting = false;
        self.pending_cancel = false;
        self.user_stopped = false;
        self.expanded_tool_groups.clear();
        self.expanded_user_messages.clear();
        self.history_open = false;
        self.agent_menu_open = false;
        self.model_menu_open = false;
        self.perm_menu_open = false;
        self.slash_menu_open = false;
        self.slash_stage = SlashStage::Root;
        self.slash_dismissed_text = None;
        self.slash_index = 0;
        self.notice.clear();
        self.page = Page::Chat;
    }
    fn close_popovers(&mut self) {
        self.history_open = false;
        self.agent_menu_open = false;
        self.model_menu_open = false;
        self.perm_menu_open = false;
        self.slash_menu_open = false;
        self.slash_stage = SlashStage::Root;
        self.active_model_hover = None;
    }
    fn available_commands(&self) -> Vec<SlashCommand> {
        if self.scope["profile"] == "spec-plan" {
            return Vec::new();
        }
        let live = self.session["availableCommands"].as_array();
        let cached = self.catalog["agentCapabilities"][&self.agent]["availableCommands"].as_array();
        let source = live
            .filter(|a| !a.is_empty())
            .or(cached)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut out = Vec::new();
        for item in source {
            let raw_name = field(item, "name").trim();
            let name = raw_name.strip_prefix('/').unwrap_or(raw_name).trim();
            if name.is_empty() {
                continue;
            }
            let description = field(item, "description").trim().to_owned();
            let input_hint = item
                .pointer("/input/hint")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            out.push(SlashCommand {
                name: name.to_owned(),
                description,
                input_hint,
            });
        }
        out
    }
    fn event(&mut self, v: Value) {
        match field(&v, "type") {
            "accepted" => {
                self.accepted = true;
                if let Some(id) = v["chatId"].as_str() {
                    self.chat_id = Some(id.into());
                    self.persist_active_session_pref();
                }
                self.notice = "等待回复…".into();
            }
            "message" => {
                if !self
                    .messages
                    .last()
                    .is_some_and(|(role, _)| role == "assistant")
                {
                    self.messages.push(("assistant".into(), String::new()));
                }
                self.messages
                    .last_mut()
                    .unwrap()
                    .1
                    .push_str(field(&v, "text"));
                self.notice = "正在回复…".into();
                self.scroll.scroll_to_bottom();
            }
            "tool_call" => {
                let tag = format!("tool:{}", field(&v, "toolCallId"));
                let status = format!("{} · {}", field(&v, "title"), field(&v, "status"));
                if let Some((_, s)) = self.messages.iter_mut().find(|(id, _)| id == &tag) {
                    *s = status
                } else {
                    self.messages.push((tag, status));
                }
                self.scroll.scroll_to_bottom();
            }
            "update" => {
                let opts = &v["update"]["configOptions"];
                if opts.is_array() {
                    self.session["capabilities"]["session"]["configOptions"] = opts.clone();
                    let list = opts.as_array().cloned().unwrap_or_default();
                    self.record_session_options(&list);
                }
                if v["update"]["sessionUpdate"].as_str() == Some("available_commands_update")
                    && v["update"]["availableCommands"].is_array()
                {
                    let cmds = v["update"]["availableCommands"].clone();
                    self.session["availableCommands"] = cmds.clone();
                    if !self.agent.is_empty() {
                        self.catalog["agentCapabilities"][&self.agent]["availableCommands"] = cmds;
                    }
                }
            }
            "permission_request" => {
                self.pending.push_back(v);
                self.page = Page::Chat;
                self.notice = "需要确认操作".into();
            }
            "done" | "error" => {
                self.busy = false;
                self.pending.clear();
                self.notice = if v["type"] == "error" {
                    field(&v, "message").to_owned()
                } else if field(&v, "stopReason").eq_ignore_ascii_case("cancelled") {
                    "已停止".into()
                } else {
                    String::new()
                };
            }
            _ => {}
        }
    }
    fn response(&mut self, r: Request, v: Value) {
        self.notice.clear();
        match r {
            Request::Agents | Request::Save => {
                let enabled = |id: &str| {
                    rows(&v, "agents")
                        .iter()
                        .any(|a| a["id"] == id && a["enabled"] != false)
                };
                if !enabled(&self.agent) {
                    if self.sid().is_some() || self.chat_id.is_some() {
                        let page = self.page;
                        self.reset_chat();
                        self.page = page;
                    }
                    let default = field(&v, "defaultAgentId");
                    self.agent = if enabled(default) {
                        default.into()
                    } else {
                        rows(&v, "agents")
                            .iter()
                            .find(|a| a["enabled"] != false)
                            .map(|a| field(a, "id").to_owned())
                            .unwrap_or_default()
                    };
                }
                self.settings.load(&v);
                self.catalog = v;
                if matches!(r, Request::Save) {
                    self.auto_prepared_agents.clear();
                    self.notice = "已保存".into();
                    self.settings.close();
                }
            }
            Request::CapSave => {
                self.auto_prepared_agents.clear();
                self.settings.caps = v;
                self.settings.close();
                self.settings.tools = Value::Null;
                self.notice = "已保存，新会话生效".into();
            }
            Request::Probe => {
                self.settings.tools = v;
                self.notice = "已读取工具列表".into();
            }
            Request::Discover => {
                self.settings.discovery = v;
                self.notice = "已更新 Agent 列表".into();
            }
            Request::Mode => {
                if v["permissionMode"].is_string() {
                    self.session["permissionMode"] = v["permissionMode"].clone();
                    self.permission_mode = v["permissionMode"].as_str().map(str::to_owned);
                    self.persist_active_session_pref();
                }
                self.notice = "已更新会话权限".into();
            }
            Request::DeleteChat => {
                self.notice = "已删除历史会话".into();
            }
            Request::History => self.history = rows(&v, "chats").to_vec(),
            Request::Chat => {
                let chat = &v["chat"];
                let summary = &chat["summary"];
                let keep_binding = self.binding_key.clone();
                let keep_title = self.tab_title.clone();
                self.reset_chat();
                self.binding_key = keep_binding;
                let server_title = field(summary, "title");
                self.tab_title = if !keep_title.is_empty() {
                    keep_title
                } else {
                    server_title.to_owned()
                };
                let cid = field(summary, "id").to_owned();
                self.agent = field(summary, "agentId").into();
                self.chat_id = Some(cid.clone());
                self.scope = json!({"scope":summary["scope"],"projectId":summary["projectId"],"moduleId":summary["moduleId"]});
                if summary["profile"] == "spec-plan" {
                    self.scope["profile"] = json!("spec-plan");
                }
                self.restore_session_pref(&cid);
                self.messages = rows(chat, "messages")
                    .iter()
                    .map(|m| (field(m, "role").to_owned(), field(m, "text").to_owned()))
                    .collect();
                self.scroll.scroll_to_bottom();
                if v["activeSession"]["busy"] == true {
                    self.external_busy = true;
                    self.notice = "此对话正在其他窗口运行，请稍后重新打开".into();
                }
            }
            Request::Prepare => {
                self.slash_refreshing = false;
                let opts = rows(&v["capabilities"]["session"], "configOptions").to_vec();
                let resp_agent = field(&v, "agentId").to_owned();
                let target_agent = if resp_agent.is_empty() {
                    self.agent.clone()
                } else {
                    resp_agent
                };
                if v["availableCommands"].is_array() && !target_agent.is_empty() {
                    self.catalog["agentCapabilities"][&target_agent]["availableCommands"] =
                        v["availableCommands"].clone();
                }
                if target_agent == self.agent && !self.busy {
                    self.session = v;
                    self.record_session_options(&opts);
                }
            }
            Request::StopTask => {
                self.notice = if v["cancelled"] == true {
                    "已请求取消".into()
                } else {
                    "当前阶段无法取消".into()
                }
            }
            Request::Config => {
                if v["mode"].is_string() {
                    self.session["capabilities"]["session"]["modes"]["currentModeId"] =
                        v["mode"].clone();
                }
                if v["configOptions"].is_array() {
                    self.session["capabilities"]["session"]["configOptions"] =
                        v["configOptions"].clone();
                    let list = v["configOptions"].as_array().cloned().unwrap_or_default();
                    self.record_session_options(&list);
                }
                self.page = Page::Chat;
                self.notice = "已应用会话配置".into();
            }
            Request::Permission => {
                self.pending.pop_front();
                self.notice = "已答复权限请求".into();
            }
            Request::Cancel => self.notice = "已请求停止".into(),
        }
    }
}

impl CodialApp {
    #[allow(dead_code)]
    pub(super) fn spec_agent(&mut self,action:&str,cx:&mut Context<Self>)->Result<(),String>{
        if self.agent.busy || self.agent.loading || self.agent.external_busy{return Err("Agent 忙碌中，请稍后再试".into());}
        let had_draft = !self.composer.read(cx).text.trim().is_empty();
        let scope=json!({"scope":"module","projectId":self.spec.project,"moduleId":self.spec.id,"profile":"dev"});
        if self.agent.scope!=scope {self.agent.reset_chat();}
        self.agent.scope=scope;
        self.agent.page=Page::Chat;
        self.agent.close_popovers();
        self.sidebar_collapsed = false;
        self.ordinary_agent();
        self.layout.show_agent();
        self.init_agent();
        let task=match action{
            "plan"=>"先核对模块与上下游契约。基于已有需求整理验收标准，并在开发文档写明设计、测试和 Task 清单。通过 codial_spec_write 逐份保存，保持相同 change。需求不明确先询问我，等待确认后再改代码。需求说明：",
            "build"=>"按已确认的需求和开发文档执行未完成的任务。若无进行中需求或计划，先停下确认。每完成一项运行相关测试并更新开发清单。通过 codial_change_summary 对照实际影响，必要时按工程增量扫描，复核新增功能归属。更新模块档案的状态并追加必要决策。不要代替我验收或归档。",
            _=>"只读核对验收。用 codial_spec_check、codial_change_summary 和源码逐项核对需求、设计、测试证据和跨工程依赖，区分已实现、缺失和待验证，报告未完成项，不修改文件。"
        };
        let prompt=format!("请先通过 codial_spec_read 读取工程 {} 的模块 {} 及相关档案。{}",self.spec.project,self.spec.id,task);
        self.composer.update(cx,|c,cx|c.replace_with_undo(prompt,cx));
        if had_draft {
            self.agent.notice = "已填入新任务提示词，可按 Ctrl+Z 恢复原草稿".into();
        }
        Ok(())
    }

    fn workspace_binding_prefix(&self) -> String {
        self.workspace
            .as_ref()
            .map(|w| w.root.clone())
            .unwrap_or_default()
    }

    fn switch_chat_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let draft = self.composer.read(cx).text.clone();
        if let Some(next_draft) = self.agent.switch_tab_inner(tab_id, draft) {
            self.composer.update(cx, |c, cx| c.set(next_draft, cx));
            self.maybe_prepare_uncached_agent();
        }
    }

    fn open_new_chat_tab(
        &mut self,
        title: String,
        scope: Value,
        binding_key: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let draft = self.composer.read(cx).text.clone();
        self.agent.open_new_tab_inner(draft, title, scope, binding_key);
        self.composer.update(cx, |c, cx| c.set(String::new(), cx));
        self.maybe_prepare_uncached_agent();
    }

    fn close_chat_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let draft = self.composer.read(cx).text.clone();
        if let Some(next_draft) = self.agent.close_tab_inner(tab_id, draft) {
            self.composer.update(cx, |c, cx| c.set(next_draft, cx));
        }
    }

    fn delete_history_chat(&mut self, chat_id: String, cx: &mut Context<Self>) {
        self.agent.ensure_prefs_loaded();
        self.agent.history.retain(|c| field(c, "id") != chat_id);
        let mut store_dirty = self.agent.session_store.sessions.remove(&chat_id).is_some();
        let before_bindings = self.agent.session_store.bindings.len();
        self.agent
            .session_store
            .bindings
            .retain(|_, cid| cid != &chat_id);
        if self.agent.session_store.bindings.len() != before_bindings {
            store_dirty = true;
        }
        if store_dirty {
            save_session_store(&self.agent.session_store);
        }
        let open_tab_ids: Vec<u64> = self
            .agent
            .tabs
            .iter()
            .filter(|t| t.chat_id.as_deref() == Some(chat_id.as_str()))
            .map(|t| t.id)
            .collect();
        for tid in open_tab_ids {
            self.close_chat_tab(tid, cx);
        }
        if self.agent.chat_id.as_deref() == Some(chat_id.as_str()) {
            let active_tid = self.agent.active_tab_id;
            self.close_chat_tab(active_tid, cx);
        }
        let path = endpoint("chats", &chat_id, "");
        self.agent_request(Request::DeleteChat, "DELETE", path, Value::Null);
    }

    fn open_history_chat_in_tab(
        &mut self,
        chat_id: String,
        title: String,
        binding_key: Option<String>,
        fallback_scope: Value,
        cx: &mut Context<Self>,
    ) {
        self.agent.ensure_prefs_loaded();
        if self.agent.chat_id.as_deref() == Some(chat_id.as_str()) {
            if let Some(bk) = binding_key {
                self.agent.binding_key = Some(bk);
            }
            return;
        }
        if let Some(existing_id) = self
            .agent
            .tabs
            .iter()
            .find(|t| t.chat_id.as_deref() == Some(chat_id.as_str()))
            .map(|t| t.id)
        {
            self.switch_chat_tab(existing_id, cx);
            if let Some(bk) = binding_key {
                self.agent.binding_key = Some(bk);
            }
            return;
        }
        self.open_new_chat_tab(title, fallback_scope, binding_key, cx);
        self.agent.chat_id = Some(chat_id.clone());
        self.agent.restore_session_pref(&chat_id);
        let path = endpoint("chats", &chat_id, "");
        self.agent_request(Request::Chat, "GET", path, Value::Null);
    }

    fn open_bound_plan_tab(
        &mut self,
        binding_key: String,
        tab_title: String,
        next_scope: Value,
        cx: &mut Context<Self>,
    ) {
        self.agent.ensure_prefs_loaded();
        self.agent.page = Page::Chat;
        self.agent.close_popovers();
        self.sidebar_collapsed = false;
        self.ordinary_agent();
        self.layout.show_agent();
        self.init_agent();

        // 1) Reuse already-open tab bound to this project/workbench
        if self.agent.binding_key.as_deref() == Some(binding_key.as_str()) {
            // Already active on the bound tab
        } else if let Some(tid) = self
            .agent
            .tabs
            .iter()
            .find(|t| t.binding_key.as_deref() == Some(binding_key.as_str()))
            .map(|t| t.id)
        {
            self.switch_chat_tab(tid, cx);
        } else if let Some(bound_chat_id) = self.agent.session_store.bindings.get(&binding_key).cloned() {
            // 2) Reopen persisted bound session in a tab
            self.open_history_chat_in_tab(
                bound_chat_id,
                tab_title,
                Some(binding_key),
                next_scope.clone(),
                cx,
            );
        } else {
            // 3) First time planning this project/workbench: open a dedicated tab
            self.open_new_chat_tab(tab_title, next_scope.clone(), Some(binding_key), cx);
        }
        self.agent.scope = next_scope;
    }

    pub(super) fn init_agent(&mut self) {
        self.agent.ensure_prefs_loaded();
        if self.agent.scope.is_null() {
            self.agent.scope = json!({"scope":"workspace"});
            if let Some(id) = self.selected_node_id.as_deref() {
                if let Some(m) = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .find(|m| Some(m.id.as_str()) == id.strip_prefix("module:"))
                {
                    self.agent.scope =
                        json!({"scope":"module","projectId":m.project_id,"moduleId":m.id});
                } else if let Some(unit) = self
                    .facts
                    .units
                    .iter()
                    .find(|u| Some(u.id.as_str()) == id.split('#').next())
                {
                    self.agent.scope = json!({"scope":"project","projectId":unit.project_id});
                }
            }
        }
        if self.connected && self.agent.catalog.is_null() {
            self.agent_request(Request::Agents, "GET", "agents".into(), Value::Null);
        } else {
            self.maybe_prepare_uncached_agent();
        }
    }

    /// Silently warm/sync the active logged-in agent once per app session (Stale-While-Revalidate)
    /// so models and ACP slash commands stay fresh without blocking user input.
    fn maybe_prepare_uncached_agent(&mut self) {
        if !self.connected
            || self.agent.busy
            || self.agent.external_busy
            || self.agent.agent.is_empty()
            || self.agent.sid().is_some()
        {
            return;
        }
        let id = self.agent.agent.clone();
        let enabled = rows(&self.agent.catalog, "agents")
            .iter()
            .any(|ag| ag["id"] == id && ag["enabled"] != false);
        if !enabled {
            return;
        }
        self.agent.ensure_prefs_loaded();
        if !self.agent.auto_prepared_agents.insert(id) {
            return;
        }
        self.prepare_agent_silently(false);
    }

    fn prepare_agent_silently(&mut self, force_fresh: bool) {
        if !self.connected
            || self.agent.busy
            || self.agent.external_busy
            || self.agent.agent.is_empty()
        {
            return;
        }
        let old_sid = if force_fresh {
            self.agent.sid().map(str::to_owned)
        } else {
            None
        };
        if force_fresh {
            self.agent.slash_refreshing = true;
            if old_sid.is_some() {
                self.agent.session = Value::Null;
            }
        }
        let mut start = self.agent.scope.clone();
        start["agentId"] = json!(self.agent.agent);
        if !force_fresh {
            start["chatId"] = json!(self.agent.chat_id);
        }
        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        std::thread::spawn(move || {
            if let Some(sid) = old_sid {
                let _ = client.acp("DELETE", &endpoint("sessions", &sid, ""), Value::Null);
            }
            let result = client
                .acp("POST", "sessions", start)
                .map_err(|e| e.to_string());
            let _ = tx.send(AsyncMsg::Agent(
                epoch,
                Update::Response(Request::Prepare, result),
            ));
        });
    }
    fn agent_request(&mut self, kind: Request, method: &'static str, path: String, body: Value) {
        if self.agent.loading {
            return;
        }
        self.agent.loading = true;
        self.agent.notice = "正在连接…".into();
        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        std::thread::spawn(move || {
            let result = client
                .acp(method, &path, body)
                .map(|mut v| {
                    if matches!(kind, Request::Agents | Request::Save) {
                        for key in ["capabilities", "discover"] {
                            v[key] = client
                                .acp("GET", key, Value::Null)
                                .unwrap_or_else(|e| json!({"error":e.to_string()}));
                        }
                    }
                    v
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(AsyncMsg::Agent(epoch, Update::Response(kind, result)));
        });
    }
    pub(super) fn handle_agent(&mut self, update: Update, cx: &mut Context<Self>) {
        let a = &mut self.agent;
        match update {
            Update::Response(kind, res) => {
                if !matches!(kind, Request::Prepare) {
                    a.loading = false;
                }
                match res {
                    Ok(v) => {
                        a.response(kind, v);
                        if matches!(kind, Request::Agents | Request::Save | Request::CapSave) {
                            self.maybe_prepare_uncached_agent();
                        }
                    }
                    Err(e) => {
                        if matches!(kind, Request::Prepare) {
                            a.slash_refreshing = false;
                        } else if matches!(kind, Request::Chat) {
                            // Bound or historical chat may have been deleted; clear stale binding and keep fresh tab.
                            if let Some(bk) = a.binding_key.as_deref() {
                                if a.session_store.bindings.remove(bk).is_some() {
                                    save_session_store(&a.session_store);
                                }
                            }
                            a.chat_id = None;
                            a.notice = "原历史会话不存在，已准备新会话".into();
                        } else {
                            a.notice = e;
                        }
                    }
                }
            }
            Update::Task(task) => {
                let status = field(&task, "status");
                let refresh = status == "completed" && !a.busy;
                let task_agent = field(&task, "agentId");
                if refresh && !task_agent.is_empty() {
                    a.auto_prepared_agents.remove(task_agent);
                }
                let mut closed_modal_name: Option<String> = None;
                if let Some(modal) = a.settings.login_modal.as_mut()
                    && modal.id == task_agent
                    && modal.submitting
                {
                    if status == "completed" && task["result"]["ok"] == true {
                        closed_modal_name = Some(modal.name.clone());
                    } else if matches!(status, "completed" | "failed" | "cancelled") {
                        modal.submitting = false;
                    }
                }
                if let Some(name) = closed_modal_name {
                    a.settings.login_modal = None;
                    a.task = Value::Null;
                    a.notice = format!("{name} 登录成功");
                } else {
                    a.task = task;
                }
                if refresh {
                    self.agent_request(Request::Agents, "GET", "agents".into(), Value::Null);
                }
            }
            Update::Session(tid, s) => {
                let sid_to_cancel = field(&s, "sessionId").to_owned();
                let mut should_cancel = false;
                if tid == a.active_tab_id {
                    let opts = rows(&s["capabilities"]["session"], "configOptions").to_vec();
                    a.session = s;
                    a.record_session_options(&opts);
                    if a.pending_cancel {
                        a.pending_cancel = false;
                        should_cancel = true;
                    }
                } else if let Some(tab) = a.tabs.iter_mut().find(|t| t.id == tid) {
                    tab.session = s;
                    if tab.pending_cancel {
                        tab.pending_cancel = false;
                        should_cancel = true;
                    }
                }
                if should_cancel && !sid_to_cancel.is_empty() {
                    let path = endpoint("sessions", &sid_to_cancel, "/cancel");
                    self.agent_request(Request::Cancel, "POST", path, Value::Null);
                }
            }
            Update::Stream(tid, v) => {
                let event_type = field(&v, "type").to_owned();
                let terminal = matches!(event_type.as_str(), "done" | "error");
                let refresh_specs = terminal && if tid == a.active_tab_id {
                    a.scope["profile"] == "spec-plan"
                } else {
                    a.tabs.iter().any(|t| t.id == tid && t.scope["profile"] == "spec-plan")
                };
                if tid == a.active_tab_id {
                    a.event(v);
                    if terminal {
                        a.interrupting = false;
                        a.pending_cancel = false;
                        let was_user_stopped = std::mem::take(&mut a.user_stopped);
                        if event_type == "done" && !was_user_stopped {
                            if let Some(next) = a.queued_messages.pop_front() {
                                self.dispatch_turn_for_tab(tid, next);
                            }
                        }
                    }
                } else if let Some(tab) = a.tabs.iter_mut().find(|t| t.id == tid) {
                    let mut next_for_bg: Option<QueuedTurn> = None;
                    match event_type.as_str() {
                        "accepted" => {
                            tab.accepted = true;
                            if let Some(id) = v["chatId"].as_str() {
                                tab.chat_id = Some(id.into());
                                let pref = SessionPref {
                                    agent: tab.agent.clone(),
                                    selected: tab.session_configs.clone(),
                                    permission_mode: tab.permission_mode.clone(),
                                };
                                a.session_store.sessions.insert(id.to_owned(), pref);
                                if let Some(bk) = tab.binding_key.as_deref() {
                                    a.session_store.bindings.insert(bk.to_owned(), id.to_owned());
                                }
                                save_session_store(&a.session_store);
                            }
                            tab.notice = "等待回复…".into();
                        }
                        "message" => {
                            if !tab.messages.last().is_some_and(|(r, _)| r == "assistant") {
                                tab.messages.push(("assistant".into(), String::new()));
                            }
                            tab.messages.last_mut().unwrap().1.push_str(field(&v, "text"));
                            tab.notice = "正在回复…".into();
                        }
                        "tool_call" => {
                            let tag = format!("tool:{}", field(&v, "toolCallId"));
                            let status = format!("{} · {}", field(&v, "title"), field(&v, "status"));
                            if let Some((_, s)) = tab.messages.iter_mut().find(|(id, _)| id == &tag) {
                                *s = status;
                            } else {
                                tab.messages.push((tag, status));
                            }
                        }
                        "update" => {
                            if v["update"]["sessionUpdate"].as_str()
                                == Some("available_commands_update")
                                && v["update"]["availableCommands"].is_array()
                            {
                                tab.session["availableCommands"] =
                                    v["update"]["availableCommands"].clone();
                            }
                        }
                        "permission_request" => {
                            tab.pending.push_back(v);
                            tab.notice = "需要确认操作".into();
                        }
                        "done" | "error" => {
                            tab.busy = false;
                            tab.interrupting = false;
                            tab.pending_cancel = false;
                            let was_user_stopped = std::mem::take(&mut tab.user_stopped);
                            tab.pending.clear();
                            tab.notice = if event_type == "error" {
                                field(&v, "message").to_owned()
                            } else if field(&v, "stopReason").eq_ignore_ascii_case("cancelled") {
                                "已停止".into()
                            } else {
                                String::new()
                            };
                            if event_type == "done" && !was_user_stopped {
                                next_for_bg = tab.queued_messages.pop_front();
                            }
                        }
                        _ => {}
                    }
                    if let Some(next) = next_for_bg {
                        self.dispatch_turn_for_tab(tid, next);
                    }
                }
                if refresh_specs {
                    self.spec_request("list", String::new(), Value::Null);
                }
            }
            Update::Failure(tid, e) => {
                if tid == a.active_tab_id {
                    a.busy = false;
                    a.interrupting = false;
                    a.pending_cancel = false;
                    a.user_stopped = false;
                    a.pending.clear();
                    a.notice = e;
                    a.session = Value::Null;
                    if !a.accepted
                        && let Some((_, last)) = a.messages.pop()
                    {
                        self.composer.update(cx, |c, cx| c.set(last, cx));
                    }
                } else if let Some(tab) = a.tabs.iter_mut().find(|t| t.id == tid) {
                    tab.busy = false;
                    tab.interrupting = false;
                    tab.pending_cancel = false;
                    tab.user_stopped = false;
                    tab.pending.clear();
                    tab.notice = e;
                    tab.session = Value::Null;
                    if !tab.accepted
                        && let Some((_, last)) = tab.messages.pop()
                    {
                        tab.draft = last;
                    }
                }
            }
        }
    }

    fn interrupt_and_send_queued(&mut self) {
        if !self.agent.busy || self.agent.queued_messages.is_empty() || self.agent.interrupting {
            return;
        }
        self.agent.user_stopped = false;
        self.agent.interrupting = true;
        self.agent.notice = "正在中断当前回复并发送…".into();
        if let Some(id) = self.agent.sid().map(str::to_owned) {
            let path = endpoint("sessions", &id, "/cancel");
            self.agent_request(Request::Cancel, "POST", path, Value::Null);
        } else {
            self.agent.pending_cancel = true;
        }
    }

    fn cancel_current_turn(&mut self) {
        if !self.agent.busy {
            return;
        }
        self.agent.user_stopped = true;
        self.agent.interrupting = false;
        self.agent.notice = "正在停止…".into();
        if let Some(id) = self.agent.sid().map(str::to_owned) {
            let path = endpoint("sessions", &id, "/cancel");
            self.agent_request(Request::Cancel, "POST", path, Value::Null);
        } else {
            self.agent.pending_cancel = true;
        }
    }

    fn apply_config_choice(&mut self, key: String, val: String) {
        self.agent.set_local_pref(&key, &val);
        if let Some(sid) = self.agent.sid().map(str::to_owned) {
            let path = endpoint("sessions", &sid, "/config");
            let req = json!({"key": key, "value": val});
            self.agent_request(Request::Config, "POST", path, req);
        }
    }

    fn dispatch_turn(&mut self, turn: QueuedTurn) {
        let tid = self.agent.active_tab_id;
        self.dispatch_turn_for_tab(tid, turn);
    }

    fn dispatch_turn_for_tab(&mut self, tab_id: u64, turn: QueuedTurn) {
        let a = &mut self.agent;
        if turn.content.trim().is_empty() && turn.action.is_none() {
            return;
        }
        a.ensure_prefs_loaded();
        let is_active = tab_id == a.active_tab_id;
        let (agent_id, scope, chat_id, sid, skill, replay_configs, replay_perm) = if is_active {
            if a.agent.is_empty() {
                a.notice = "请先在设置中选择 Agent".into();
                return;
            }
            let replay_configs: Vec<(String, String)> =
                a.effective_selected_configs().into_iter().collect();
            let replay_perm = a.permission_mode.clone();
            let sid = a.sid().map(str::to_owned);
            let skill = if !a.skill.is_empty()
                && a.settings.skills(&a.agent).any(|m| m["name"] == a.skill)
            {
                Some(a.skill.clone())
            } else {
                None
            };
            a.messages.push(("user".into(), turn.display.clone()));
            a.busy = true;
            a.accepted = false;
            a.user_stopped = false;
            a.pending_cancel = false;
            a.notice = "正在建立会话…".into();
            a.scroll.scroll_to_bottom();
            (
                a.agent.clone(),
                a.scope.clone(),
                a.chat_id.clone(),
                sid,
                skill,
                replay_configs,
                replay_perm,
            )
        } else {
            let Some(tab) = a.tabs.iter_mut().find(|t| t.id == tab_id) else {
                return;
            };
            if tab.agent.is_empty() {
                tab.notice = "请先在设置中选择 Agent".into();
                return;
            }
            let mut merged = a
                .prefs
                .get(&tab.agent)
                .map(|p| p.selected.clone())
                .unwrap_or_default();
            for (k, v) in &tab.session_configs {
                merged.insert(k.clone(), v.clone());
            }
            let replay_configs: Vec<(String, String)> = merged.into_iter().collect();
            let replay_perm = tab.permission_mode.clone();
            let sid = tab.session["sessionId"].as_str().map(str::to_owned);
            let skill = if !tab.skill.is_empty()
                && a.settings.skills(&tab.agent).any(|m| m["name"] == tab.skill)
            {
                Some(tab.skill.clone())
            } else {
                None
            };
            tab.messages.push(("user".into(), turn.display.clone()));
            tab.busy = true;
            tab.accepted = false;
            tab.user_stopped = false;
            tab.pending_cancel = false;
            tab.notice = "正在建立会话…".into();
            (
                tab.agent.clone(),
                tab.scope.clone(),
                tab.chat_id.clone(),
                sid,
                skill,
                replay_configs,
                replay_perm,
            )
        };

        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        let mut start = scope.clone();
        start["agentId"] = json!(agent_id);
        start["chatId"] = json!(chat_id);
        let mut prompt = scope;
        prompt["content"] = json!(turn.content);
        if turn.display != turn.content {
            prompt["displayContent"] = json!(turn.display);
        }
        if let Some(act) = turn.action {
            prompt["action"] = json!(act);
        }
        if let Some(pid) = turn.action_project_id {
            prompt["projectId"] = json!(pid);
        }
        if let Some(sid_spec) = turn.action_spec_id {
            prompt["specId"] = json!(sid_spec);
        }
        if let Some(sk) = skill {
            prompt["skill"] = json!(sk);
        }

        std::thread::spawn(move || {
            let push = |event| tx.send(AsyncMsg::Agent(epoch, event)).is_ok();
            let create_session = || -> anyhow::Result<String> {
                let mut session = client.acp("POST", "sessions", start.clone())?;
                let id = field(&session, "sessionId").to_owned();
                anyhow::ensure!(!id.is_empty(), "服务端没有返回会话编号");
                if let Some(pm) = &replay_perm {
                    if let Ok(mode_res) = client.acp(
                        "POST",
                        &endpoint("sessions", &id, "/permission-mode"),
                        json!({"mode": pm}),
                    ) {
                        if mode_res["permissionMode"].is_string() {
                            session["permissionMode"] = mode_res["permissionMode"].clone();
                        }
                    }
                }
                for (k, v) in &replay_configs {
                    if let Ok(cfg_res) = client.acp(
                        "POST",
                        &endpoint("sessions", &id, "/config"),
                        json!({"key": k, "value": v}),
                    ) {
                        if cfg_res["configOptions"].is_array() {
                            session["capabilities"]["session"]["configOptions"] =
                                cfg_res["configOptions"].clone();
                        }
                    }
                }
                if !push(Update::Session(tab_id, session)) {
                    return Ok(String::new());
                }
                Ok(id)
            };

            let run = || -> anyhow::Result<()> {
                if let Some(existing_sid) = sid {
                    let mut accepted_emitted = false;
                    match client.turn(&existing_sid, prompt.clone(), |v| {
                        if v["type"] == "accepted" {
                            accepted_emitted = true;
                        }
                        push(Update::Stream(tab_id, v))
                    }) {
                        Ok(()) => return Ok(()),
                        Err(_) if !accepted_emitted => {
                            // The previous ACP session was closed (e.g. force-killed after cancel
                            // timeout). Automatically respawn a fresh session with the same chatId.
                            let fresh_sid = create_session()?;
                            if fresh_sid.is_empty() {
                                return Ok(());
                            }
                            return client.turn(&fresh_sid, prompt, |v| {
                                push(Update::Stream(tab_id, v))
                            });
                        }
                        Err(e) => return Err(e),
                    }
                }
                let fresh_sid = create_session()?;
                if fresh_sid.is_empty() {
                    return Ok(());
                }
                client.turn(&fresh_sid, prompt, |v| push(Update::Stream(tab_id, v)))
            };
            if let Err(e) = run() {
                push(Update::Failure(tab_id, format!("{e:#}")));
            }
        });
    }

    fn slash_menu_options(&self, draft: &str, cursor: usize) -> Option<(SlashStage, String, Vec<SlashOption>, usize)> {
        let line_match = slash_line_range(draft, cursor)
            .filter(|_| self.agent.slash_dismissed_text.as_deref() != Some(draft));
        if !self.agent.slash_menu_open && line_match.is_none() {
            return None;
        }
        let stage = self.agent.slash_stage;
        let query = line_match.map(|(_, _, q)| q).unwrap_or("").to_owned();
        let q_lc = query.trim().to_ascii_lowercase();

        match stage {
            SlashStage::Root => {
                let mut opts = Vec::new();
                let (wb_pending, _) = self.workspace_sync_badge();
                let platform = [
                    SlashOption {
                        icon: "✦",
                        name: "codial".into(),
                        description: "按需增量同步工作台或指定工程（L1/L3/L5）".into(),
                        badge: (wb_pending > 0).then(|| format!("{wb_pending}")),
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::CodialTarget),
                    },
                    SlashOption {
                        icon: "✦",
                        name: "spec-create".into(),
                        description: "新建 Spec 需求与开发草稿（按标准 5 节格式）".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(ToolChip::SpecCreate),
                    },
                    SlashOption {
                        icon: "✦",
                        name: "spec-run".into(),
                        description: "选择 Spec 按开发文档与任务清单执行落地".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::SpecRunTarget),
                    },
                    SlashOption {
                        icon: "✦",
                        name: "spec-check".into(),
                        description: "选择 Spec 执行只读验收核对与差距分析".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::SpecCheckTarget),
                    },
                ];
                for p in platform {
                    if q_lc.is_empty()
                        || p.name.to_ascii_lowercase().contains(&q_lc)
                        || p.description.to_ascii_lowercase().contains(&q_lc)
                    {
                        opts.push(p);
                    }
                }
                let native_all = self.agent.available_commands();
                let native_filtered = filter_slash_commands(&native_all, &query);
                for cmd in native_filtered {
                    opts.push(SlashOption {
                        icon: native_cmd_icon(&cmd.name),
                        name: cmd.name.clone(),
                        description: if !cmd.description.is_empty() {
                            cmd.description
                        } else {
                            cmd.input_hint.unwrap_or_default()
                        },
                        badge: None,
                        is_platform: false,
                        action: SlashOptionAction::AttachChip(ToolChip::Native { name: cmd.name }),
                    });
                }
                let total = 4 + native_all.len();
                Some((stage, query, opts, total))
            }
            SlashStage::CodialTarget => {
                let mut opts = Vec::new();
                let (wb_pending, _) = self.workspace_sync_badge();
                opts.push(SlashOption {
                    icon: "◈",
                    name: "全部工作台".into(),
                    description: "自底向上按需同步全部工程与跨工程业务域".into(),
                    badge: Some(if wb_pending > 0 {
                        format!("{wb_pending} 待同步")
                    } else {
                        "已同步".into()
                    }),
                    is_platform: true,
                    action: SlashOptionAction::AttachChip(ToolChip::CodialWorkspace),
                });
                for proj in &self.tree {
                    let (p_pending, _) = self.project_sync_badge(&proj.project_id);
                    opts.push(SlashOption {
                        icon: "▪",
                        name: proj.project_name.clone(),
                        description: format!("同步工程 {} 的 L1 基础分类与 L3 业务模块", proj.project_id),
                        badge: Some(if p_pending > 0 {
                            format!("{p_pending} 待同步")
                        } else {
                            "已同步".into()
                        }),
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(ToolChip::CodialProject {
                            project_id: proj.project_id.clone(),
                            name: proj.project_name.clone(),
                        }),
                    });
                }
                let total = opts.len();
                Some((stage, query, opts, total))
            }
            SlashStage::SpecRunTarget | SlashStage::SpecCheckTarget => {
                let is_run = stage == SlashStage::SpecRunTarget;
                let mut opts = Vec::new();
                for entry in self.specs.entries() {
                    let sid = entry["id"].as_str().unwrap_or_default().to_owned();
                    if sid.is_empty() {
                        continue;
                    }
                    let title = entry["title"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&sid)
                        .to_owned();
                    let st = specs::stage(entry).to_owned();
                    let chip = if is_run {
                        ToolChip::SpecRun {
                            spec_id: sid.clone(),
                            title: title.clone(),
                        }
                    } else {
                        ToolChip::SpecCheck {
                            spec_id: sid.clone(),
                            title: title.clone(),
                        }
                    };
                    opts.push(SlashOption {
                        icon: if is_run { "▶" } else { "✓" },
                        name: title,
                        description: sid,
                        badge: Some(st),
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(chip),
                    });
                }
                let total = opts.len();
                Some((stage, query, opts, total))
            }
        }
    }

    fn apply_slash_option(
        &mut self,
        opt: &SlashOption,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        match &opt.action {
            SlashOptionAction::EnterStage(next_stage) => {
                self.agent.slash_menu_open = true;
                self.agent.slash_stage = *next_stage;
                self.agent.slash_index = 0;
                if matches!(
                    next_stage,
                    SlashStage::SpecRunTarget | SlashStage::SpecCheckTarget
                ) && self.specs.entries().is_empty()
                {
                    self.spec_request("index", String::new(), Value::Null);
                }
                return;
            }
            SlashOptionAction::AttachChip(chip) => {
                // Remove the line-start `/<query>` trigger from composer, keeping surrounding text intact.
                let (draft, cursor) = {
                    let c = self.composer.read(cx);
                    (c.text.clone(), c.cursor)
                };
                if let Some((start, end, _)) = slash_line_range(&draft, cursor) {
                    let mut next = String::with_capacity(draft.len() - (end - start));
                    next.push_str(&draft[..start]);
                    next.push_str(&draft[end..]);
                    self.composer.update(cx, |c, cx| {
                        c.replace_with_undo(next, cx);
                        if let Some(w) = window {
                            c.focus(w, cx);
                        }
                    });
                } else if let Some(w) = window {
                    self.composer.update(cx, |c, cx| c.focus(w, cx));
                }

                // Route to dedicated tab if needed for SpecCreate / Codial
                match chip {
                    ToolChip::SpecCreate => {
                        if self.agent.scope["profile"] != "spec-plan" {
                            if !self.agent.messages.is_empty() {
                                self.open_new_chat_tab(
                                    "Spec 规划".into(),
                                    json!({"scope":"workspace","profile":"spec-plan"}),
                                    None,
                                    cx,
                                );
                            } else {
                                self.agent.scope =
                                    json!({"scope":"workspace","profile":"spec-plan"});
                                if self.agent.tab_title.is_empty() {
                                    self.agent.tab_title = "Spec 规划".into();
                                }
                            }
                        }
                    }
                    ToolChip::CodialWorkspace | ToolChip::CodialProject { .. } => {
                        let ws = self.workspace_binding_prefix();
                        let binding_key = format!("plan:{ws}");
                        self.open_bound_plan_tab(
                            binding_key,
                            "架构规划".into(),
                            json!({"scope":"workspace","profile":"plan"}),
                            cx,
                        );
                    }
                    _ => {}
                }

                if chip.is_platform() {
                    self.agent.active_tools.retain(|t| !t.is_platform());
                    self.agent.active_tools.insert(0, chip.clone());
                } else if !self.agent.active_tools.contains(chip) {
                    self.agent.active_tools.push(chip.clone());
                }
                self.agent.slash_menu_open = false;
                self.agent.slash_stage = SlashStage::Root;
                self.agent.slash_index = 0;
                self.agent.slash_dismissed_text = None;
            }
        }
    }

    fn build_turn_from_chips(&self, text: String, chips: &[ToolChip]) -> Option<QueuedTurn> {
        let trimmed = text.trim().to_owned();
        if chips.is_empty() {
            return (!trimmed.is_empty()).then(|| QueuedTurn::plain(trimmed));
        }
        // Platform tool chip takes priority
        if let Some(platform) = chips.iter().find(|c| c.is_platform()) {
            let header = format!("{} {}", platform.icon(), platform.label());
            let display = if trimmed.is_empty() {
                header.clone()
            } else {
                format!("{header}\n{trimmed}")
            };
            let content = if trimmed.is_empty() {
                header
            } else {
                trimmed.clone()
            };
            return match platform {
                ToolChip::CodialWorkspace => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("sync_workspace".into()),
                    action_project_id: None,
                    action_spec_id: None,
                }),
                ToolChip::CodialProject { project_id, .. } => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("sync_project".into()),
                    action_project_id: Some(project_id.clone()),
                    action_spec_id: None,
                }),
                ToolChip::SpecCreate => {
                    if trimmed.is_empty() {
                        return None;
                    }
                    Some(QueuedTurn {
                        display,
                        content: trimmed,
                        action: Some("spec_create".into()),
                        action_project_id: None,
                        action_spec_id: None,
                    })
                }
                ToolChip::SpecRun { spec_id, .. } => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("spec_run".into()),
                    action_project_id: None,
                    action_spec_id: Some(spec_id.clone()),
                }),
                ToolChip::SpecCheck { spec_id, .. } => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("spec_check".into()),
                    action_project_id: None,
                    action_spec_id: Some(spec_id.clone()),
                }),
                ToolChip::Native { .. } => None,
            };
        }

        // Native ACP command chips (e.g. [compact] or [goal, browser] + user text)
        let native_cmds: Vec<&str> = chips
            .iter()
            .filter_map(|c| match c {
                ToolChip::Native { name } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        if native_cmds.is_empty() {
            return (!trimmed.is_empty()).then(|| QueuedTurn::plain(trimmed));
        }
        let wire_prefix = native_cmds
            .iter()
            .map(|n| format!("/{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let display_prefix = chips
            .iter()
            .map(|c| format!("{} {}", c.icon(), c.label()))
            .collect::<Vec<_>>()
            .join("  ");
        let content = if trimmed.is_empty() {
            wire_prefix
        } else {
            format!("{wire_prefix} {trimmed}")
        };
        let display = if trimmed.is_empty() {
            display_prefix
        } else {
            format!("{display_prefix}\n{trimmed}")
        };
        Some(QueuedTurn {
            display,
            content,
            action: None,
            action_project_id: None,
            action_spec_id: None,
        })
    }

    pub(super) fn submit_agent(&mut self, cx: &mut Context<Self>) {
        if self.agent.external_busy || self.agent.page != Page::Chat {
            return;
        }
        let (raw_draft, cursor) = {
            let c = self.composer.read(cx);
            (c.text.clone(), c.cursor)
        };
        if let Some((_, _, options, _)) = self.slash_menu_options(&raw_draft, cursor)
            && !options.is_empty()
        {
            let idx = self.agent.slash_index.min(options.len() - 1);
            let chosen = options[idx].clone();
            self.apply_slash_option(&chosen, None, cx);
            return;
        }
        let chips = self.agent.active_tools.clone();
        let text = raw_draft.trim().to_string();
        if self.agent.busy {
            if let Some(turn) = self.build_turn_from_chips(text, &chips) {
                self.agent.queued_messages.push_back(turn);
                self.agent.active_tools.clear();
                self.composer.update(cx, |c, cx| c.set(String::new(), cx));
            } else if !self.agent.queued_messages.is_empty() {
                self.interrupt_and_send_queued();
            }
            return;
        }
        if self.agent.loading {
            return;
        }
        let Some(turn) = self.build_turn_from_chips(text, &chips) else {
            if chips.iter().any(|c| matches!(c, ToolChip::SpecCreate)) {
                self.agent.notice = "请先输入需求描述再发送".into();
            }
            return;
        };
        self.agent.close_popovers();
        self.agent.slash_dismissed_text = None;
        self.agent.active_tools.clear();
        self.composer.update(cx, |c, cx| c.set(String::new(), cx));
        self.dispatch_turn(turn);
    }
}

pub(super) fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    cx: &mut Context<CodialApp>,
    action: impl Fn(&mut CodialApp, &mut Context<CodialApp>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(ElementId::Name(id.into()))
        .cursor_pointer()
        .px(px(7.))
        .py(px(5.))
        .rounded(px(5.))
        .text_size(px(12.))
        .text_color(if active {
            Theme::primary_fg()
        } else {
            Theme::text_secondary()
        })
        .border_1()
        .border_color(if active {
            Theme::accent_blue()
        } else {
            Theme::border()
        })
        .bg(if active {
            Theme::accent_blue()
        } else {
            Theme::bg_card()
        })
        .hover(move |d| {
            if active {
                d.opacity(0.88)
            } else {
                d.bg(Theme::bg_hover()).text_color(Theme::text_primary())
            }
        })
        .child(label.into())
        .on_click(cx.listener(move |this, _, _, cx| {
            action(this, cx);
            cx.notify();
        }))
}
fn line() -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.))
        .flex_none()
}
fn caption(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(11.))
        .text_color(Theme::text_muted())
        .child(label.into())
}
fn column() -> gpui::Div {
    div().flex().flex_col().gap(px(8.)).min_w_0()
}

impl CodialApp {
    fn start_task(&mut self, id: String, body: Value) {
        if self.agent.loading || self.agent.task_running() {
            return;
        }
        self.agent.task = json!({"agentId":id,"status":"running","message":"正在启动…"});
        self.agent.notice.clear();
        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        std::thread::spawn(move || {
            let push = |task| tx.send(AsyncMsg::Agent(epoch, Update::Task(task))).is_ok();
            if let Err(e) = client.run_task(&id, body, push) {
                push(json!({"agentId":id,"status":"failed","message":format!("{e:#}")}));
            }
        });
    }

    fn render_model_popover(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let opts = a.effective_config_options();

        let find_opt = |preds: &[&str]| -> Option<&Value> {
            opts.iter().find(|o| {
                let id = field(o, "id").to_ascii_lowercase();
                let cat = field(o, "category").to_ascii_lowercase();
                let name = field(o, "name").to_ascii_lowercase();
                preds
                    .iter()
                    .any(|p| id.contains(p) || cat.contains(p) || name.contains(p))
            })
        };
        fn flatten_opts(opt: &Value) -> Vec<&Value> {
            rows(opt, "options")
                .iter()
                .flat_map(|o| {
                    if o["options"].is_array() {
                        rows(o, "options")
                    } else {
                        std::slice::from_ref(o)
                    }
                })
                .collect()
        }

        let model_opt = find_opt(&["model", "模型"]);
        let effort_opt = find_opt(&["effort", "reason", "think", "思考"]);
        let speed_opt = find_opt(&["speed", "fast", "速度"]);

        let mut main_panel = div()
            .w(px(230.0))
            .max_h(px(280.0))
            .id("model-popover-main")
            .overflow_y_scroll()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .p(px(6.0))
            .rounded(px(8.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .px(px(6.0))
                    .py(px(3.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("Model"),
            );

        if opts.is_empty() && a.sid().is_none() {
            let mut start = a.scope.clone();
            start["agentId"] = json!(a.agent);
            start["chatId"] = json!(a.chat_id);
            main_panel = main_panel.child(
                div()
                    .p(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(caption(if a.loading {
                        "正在读取模型参数…"
                    } else if a.agent.is_empty() {
                        "请先选择已登录的 Agent"
                    } else {
                        "暂无本地模型缓存，发送消息后自动记录，或手动读取"
                    }))
                    .when(!a.agent.is_empty() && !a.loading, |d| {
                        d.child(button(
                            "prepare-model-session",
                            "读取可选模型",
                            true,
                            cx,
                            move |s, _| {
                                s.agent_request(
                                    Request::Prepare,
                                    "POST",
                                    "sessions".into(),
                                    start.clone(),
                                )
                            },
                        ))
                    }),
            );
            return div().flex().items_end().gap(px(6.0)).child(main_panel);
        }

        let has_effort = effort_opt.is_some();

        if let Some(mopt) = model_opt {
            let mkey = field(mopt, "id").to_owned();
            let cur_model = field(mopt, "currentValue");
            let cur_effort_name = effort_opt
                .and_then(|eo| {
                    let cv = field(eo, "currentValue");
                    flatten_opts(eo)
                        .into_iter()
                        .find(|o| field(o, "value") == cv)
                        .map(|o| field(o, "name"))
                })
                .unwrap_or_default();

            for (mi, item) in flatten_opts(mopt).into_iter().enumerate() {
                let val = field(item, "value").to_owned();
                let label = field(item, "name").to_owned();
                let selected = cur_model == val;
                let hovered_active = a.active_model_hover.as_deref() == Some(val.as_str());
                let val_for_hover = val.clone();
                let val_for_click = val.clone();
                let key_for_click = mkey.clone();

                main_panel = main_panel.child(
                    div()
                        .id(("model-opt", mi))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(if hovered_active || selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_popover()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_hover(cx.listener(move |s, hovered: &bool, _, cx| {
                            if *hovered
                                && s.agent.active_model_hover.as_deref()
                                    != Some(val_for_hover.as_str())
                            {
                                s.agent.active_model_hover = Some(val_for_hover.clone());
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.agent.active_model_hover = Some(val_for_click.clone());
                            s.apply_config_choice(key_for_click.clone(), val_for_click.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(label)),
                                )
                                .when(selected && !cur_effort_name.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_muted())
                                            .child(SharedString::from(cur_effort_name.to_owned())),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(if selected {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_muted()
                                })
                                .child(if selected {
                                    "✓"
                                } else if has_effort {
                                    "›"
                                } else {
                                    ""
                                }),
                        ),
                );
            }
        } else if opts.is_empty() {
            main_panel = main_panel.child(
                div()
                    .p(px(8.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .child("当前 Agent 未提供可切换的模型参数"),
            );
        }

        // Speed selector rendered as a separate container below the model list card
        // (only shown when the active Agent actually exposes a speed option).
        let mut left_col = div().flex().flex_col().gap(px(6.0)).child(main_panel);
        if let Some(sopt) = speed_opt {
            let skey = field(sopt, "id").to_owned();
            let cur = field(sopt, "currentValue");
            let mut speed_row = div().flex().items_center().gap(px(4.0)).flex_wrap();
            for (si, item) in flatten_opts(sopt).into_iter().enumerate() {
                let val = field(item, "value").to_owned();
                let label = field(item, "name").to_owned();
                let selected = cur == val;
                let key_c = skey.clone();
                let val_c = val.clone();
                speed_row = speed_row.child(
                    div()
                        .id(("speed-opt", si))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_panel_header()
                        })
                        .border_1()
                        .border_color(if selected {
                            Theme::border_active()
                        } else {
                            Theme::border()
                        })
                        .text_color(if selected {
                            Theme::accent_blue()
                        } else {
                            Theme::text_secondary()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.apply_config_choice(key_c.clone(), val_c.clone());
                            cx.notify();
                        }))
                        .child(SharedString::from(label)),
                );
            }
            let speed_panel = div()
                .w(px(236.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_muted())
                        .child("Speed"),
                )
                .child(speed_row);
            left_col = left_col.child(speed_panel);
        }

        // Secondary Thinking effort panel appears beside left_col ONLY when hovering a model.
        let mut wrapper = div().flex().items_end().gap(px(6.0)).child(left_col);
        if let Some(eopt) = effort_opt
            && a.active_model_hover.is_some()
        {
            let mut sub = div()
                .w(px(138.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(3.0));

            let ekey = field(eopt, "id").to_owned();
            let cur = field(eopt, "currentValue");
            sub = sub.child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("Thinking effort"),
            );
            for (ei, item) in flatten_opts(eopt).into_iter().enumerate() {
                let val = field(item, "value").to_owned();
                let label = field(item, "name").to_owned();
                let selected = cur == val;
                let key_c = ekey.clone();
                let val_c = val.clone();
                sub = sub.child(
                    div()
                        .id(("effort-opt", ei))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_popover()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.apply_config_choice(key_c.clone(), val_c.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_primary())
                                .child(SharedString::from(label)),
                        )
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::accent_blue())
                                    .child("✓"),
                            )
                        }),
                );
            }
            wrapper = wrapper.child(sub);
        }
        wrapper
    }

    fn render_permission_popover(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let current = a.effective_permission_mode();

        let mut pop = div()
            .w(px(276.0))
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("Local Permissions"),
            );

        for (id, title, desc, glyph) in [
            (
                "review",
                "Request Review",
                "敏感或受限操作前询问确认",
                "🔒",
            ),
            ("auto", "Auto", "只读自动放行，写入与命令前询问", "🛡"),
            ("turbo", "Turbo", "无限制自动执行全部命令", "⚡"),
        ] {
            let selected = current == id;
            pop = pop.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "perm-mode-{id}"
                    ))))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(if selected {
                        Theme::bg_selected()
                    } else {
                        Theme::bg_popover()
                    })
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.agent.perm_menu_open = false;
                        s.change_mode(id);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(8.0))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(if selected {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(glyph),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::text_primary())
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_muted())
                                            .child(desc),
                                    ),
                            ),
                    )
                    .when(selected, |d| {
                        d.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::accent_blue())
                                .child("✓"),
                        )
                    }),
            );
        }
        pop
    }

    pub(super) fn conversation_log(
        &self,
        a: &Agent,
        linked: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut log = column().w_full().min_w_0().gap(px(10.0)).p(px(10.0));
        if a.messages.is_empty() {
            log = log
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if linked{"讨论当前 Spec"}else{"围绕代码提问"}),
                )
                .child(caption(
                    if linked{"先输入需求，再生成文档提案。这里不会执行开发任务。"}else{"可从工程目录点击「✦ 智能规划」发起整体分类与规划，或直接输入问题按 Enter 发送。"},
                ));
        }
        let mut i = 0;
        while i < a.messages.len() {
            if a.messages[i].0.starts_with("tool:") {
                let group_start = i;
                let mut tools: Vec<String> = Vec::new();
                while i < a.messages.len() && a.messages[i].0.starts_with("tool:") {
                    let raw = a.messages[i].1.as_str();
                    let name = raw
                        .split(" · ")
                        .next()
                        .unwrap_or(raw)
                        .trim()
                        .to_string();
                    if !name.is_empty() {
                        tools.push(name);
                    }
                    i += 1;
                }
                let count = tools.len();
                let mut codial_calls = 0usize;
                let mut excerpt_calls = 0usize;
                let mut ext_reads = 0usize;
                for t in &tools {
                    let low = t.to_ascii_lowercase();
                    if low.contains("codial_") || low.contains("codial:") {
                        codial_calls += 1;
                        if low.contains("source_excerpt") {
                            excerpt_calls += 1;
                        }
                    } else if [
                        "read",
                        "grep",
                        "glob",
                        "find",
                        "view_file",
                        "list_dir",
                        "search",
                        "cat ",
                    ]
                    .iter()
                    .any(|k| low.contains(k))
                    {
                        ext_reads += 1;
                    }
                }
                let audit_text = if codial_calls > 0 || excerpt_calls > 0 || ext_reads > 0 {
                    format!(
                        "已调用 {count} 个工具 · Codial {codial_calls} · 摘录 {excerpt_calls} · 外部读源码 {ext_reads}"
                    )
                } else {
                    format!("已调用 {count} 个工具")
                };
                let expanded = a.expanded_tool_groups.contains(&group_start);
                let mut group_box = div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .id(("tool-group", group_start))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(Theme::bg_panel_header())
                            .border_1()
                            .border_color(if ext_reads > 0 {
                                gpui::rgb(0xd97706)
                            } else {
                                Theme::border()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .text_size(px(10.5))
                            .text_color(if ext_reads > 0 {
                                gpui::rgb(0xd97706)
                            } else {
                                Theme::text_muted()
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let chat=if linked{&mut s.linked.chat}else{&mut s.agent};
                                if !chat.expanded_tool_groups.remove(&group_start) {
                                    chat.expanded_tool_groups.insert(group_start);
                                }
                                cx.notify();
                            }))
                            .child(if expanded { "▼" } else { "▶" })
                            .child(audit_text),
                    );
                if expanded {
                    let list = crate::ui::selectable::with_selection_group(
                        format!("tools-{group_start}"),
                        || {
                            let mut list = div()
                                .id(("tool-group-list", group_start))
                                .max_h(px(148.0))
                                .overflow_y_scroll()
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                .mt(px(2.0))
                                .pl(px(10.0))
                                .pr(px(6.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(Theme::bg_canvas())
                                .border_1()
                                .border_color(Theme::border())
                                .flex()
                                .flex_col()
                                .gap(px(2.0));
                            for (ti, tool_name) in tools.into_iter().enumerate() {
                                list = list.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_secondary())
                                        .child(div().text_color(Theme::text_muted()).child("•"))
                                        .child(
                                            crate::ui::selectable::selectable_styled_text_with_format(
                                                format!("tool-name-{group_start}-{ti}"),
                                                tool_name,
                                                Vec::new(),
                                                crate::ui::selectable::BlockFormat {
                                                    sep_before: "\n",
                                                    copy_prefix: "• ".into(),
                                                },
                                            )
                                            .min_w_0(),
                                        ),
                                );
                            }
                            list
                        },
                    );
                    group_box = group_box.child(list);
                }
                log = log.child(group_box);
                continue;
            }
            let (role, text) = &a.messages[i];
            let msg_idx = if linked {i+10_000_000}else{i};
            i += 1;
            let is_user = role == "user";
            let content = text.clone();
            if is_user {
                let estimated_lines: usize = content
                    .split('\n')
                    .map(|line| {
                        let units: usize = line
                            .chars()
                            .map(|c| if c.is_ascii() { 1 } else { 2 })
                            .sum();
                        (units / 44) + 1
                    })
                    .sum();
                let collapsible = estimated_lines > 6;
                let expanded = a.expanded_user_messages.contains(&msg_idx);
                let bubble_group = SharedString::from(format!("user-msg-grp-{msg_idx}"));

                // User input: proportional left margin (18%) and natural shrink-wrapped width.
                // Long user messages default to max 6 lines (114px + 14px padding) with hover expand button.
                let text_el = crate::ui::selectable::with_selection_group(
                    format!("msg-{msg_idx}"),
                    || {
                        crate::ui::selectable::selectable_styled_text_with_format(
                            format!("chat-user-{msg_idx}"),
                            content,
                            Vec::new(),
                            crate::ui::selectable::BlockFormat {
                                sep_before: "\n\n",
                                copy_prefix: String::new(),
                            },
                        )
                        .max_w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .text_size(px(12.5))
                        .line_height(px(19.0))
                        .text_color(Theme::text_primary())
                    },
                );
                let mut bubble = div()
                    .relative()
                    .group(bubble_group.clone())
                    .max_w_full()
                    .rounded(px(8.0))
                    .bg(Theme::bg_selected())
                    .border_1()
                    .border_color(Theme::border())
                    .overflow_hidden()
                    .child(
                        div()
                            .max_w_full()
                            .when(collapsible && !expanded, |d| {
                                d.max_h(px(128.0)).overflow_hidden()
                            })
                            .child(text_el),
                    );
                if collapsible {
                    bubble = bubble.child(
                        div()
                            .id(SharedString::from(format!("user-msg-toggle-{msg_idx}")))
                            .invisible()
                            .group_hover(bubble_group, |s| s.visible())
                            .absolute()
                            .bottom(px(5.0))
                            .right(px(6.0))
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(99.0))
                            .bg(Theme::bg_popover())
                            .border_1()
                            .border_color(Theme::border_strong())
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(Theme::accent_blue())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                let chat = if linked { &mut s.linked.chat } else { &mut s.agent };
                                if !chat.expanded_user_messages.remove(&msg_idx) {
                                    chat.expanded_user_messages.insert(msg_idx);
                                }
                                cx.notify();
                            }))
                            .child(if expanded { "收起 ▴" } else { "展开 ▾" }),
                    );
                }
                log = log.child(
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .pl(gpui::relative(0.18))
                        .child(bubble),
                );
            } else {
                // Agent reply: full-width left-aligned native Markdown (cross-block selectable via Ctrl+C)
                let md_view = crate::ui::selectable::with_selection_group(
                    format!("msg-{msg_idx}"),
                    || crate::ui::markdown::render_markdown(msg_idx, text, cx),
                );
                log = log.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .px(px(2.0))
                        .py(px(2.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_muted())
                                .child("Agent"),
                        )
                        .child(md_view),
                );
            }
        }
        log
    }

    pub(super) fn render_agent(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .text_size(px(13.))
            .bg(Theme::bg_panel());

        if !self.connected && !a.busy {
            return root.p(px(12.)).gap(px(8.)).child("Agent 暂不可用").child(
                caption("请从顶栏启动本机服务端，或重试连接。"),
            ).child(button("retry-agent", "重新连接", true, cx, |s, _| {
                s.trigger_refresh()
            }));
        }

        let title = a
            .messages
            .iter()
            .find(|(role, _)| role == "user")
            .map(|(_, t)| t.lines().next().unwrap_or_default())
            .unwrap_or("新对话");

        let logged_in_agents: Vec<&Value> = rows(&a.catalog, "agents")
            .iter()
            .filter(|ag| ag["enabled"] != false)
            .collect();
        let current_agent_name = logged_in_agents
            .iter()
            .find(|ag| ag["id"] == a.agent)
            .map(|ag| field(ag, "name"))
            .filter(|s| !s.is_empty())
            .unwrap_or("选择 Agent");

        // Top header row: compact 28px bar with left-aligned history toggle, session tabs, and new-tab button.
        let ic = Theme::text_secondary();
        let icon_history = div()
            .flex()
            .flex_col()
            .justify_between()
            .w(px(11.0))
            .h(px(8.0))
            .child(div().h(px(1.4)).w_full().rounded(px(0.5)).bg(ic))
            .child(div().h(px(1.4)).w(px(8.0)).rounded(px(0.5)).bg(ic))
            .child(div().h(px(1.4)).w_full().rounded(px(0.5)).bg(ic));

        let mut tab_strip = div()
            .id("agent-tab-strip")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(3.0))
            .overflow_x_scroll();

        let active_title = a.active_tab_display_title();
        if a.tabs.is_empty() {
            tab_strip = tab_strip.child(
                div()
                    .id("agent-tab-default")
                    .h(px(21.0))
                    .max_w(px(136.0))
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .bg(Theme::bg_selected())
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .tooltip(tree::tooltip(active_title.clone()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::accent_blue())
                            .child(active_title),
                    ),
            );
        } else {
            for tab in &a.tabs {
                let tid = tab.id;
                let is_active = tid == a.active_tab_id;
                let is_busy = if is_active { a.busy } else { tab.busy };
                let tab_label = if is_active {
                    active_title.clone()
                } else if !tab.title.trim().is_empty() {
                    tab.title.clone()
                } else {
                    "新会话".to_owned()
                };
                let tip_label = tab_label.clone();
                tab_strip = tab_strip.child(
                    div()
                        .id(("agent-session-tab", tid))
                        .flex_none()
                        .h(px(21.0))
                        .max_w(px(136.0))
                        .pl(px(6.0))
                        .pr(px(3.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .bg(if is_active {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_panel()
                        })
                        .border_1()
                        .border_color(if is_active {
                            Theme::border_active()
                        } else {
                            Theme::border()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .tooltip(tree::tooltip(tip_label))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.switch_chat_tab(tid, cx);
                            cx.notify();
                        }))
                        .when(is_busy, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .w(px(5.0))
                                    .h(px(5.0))
                                    .rounded(px(3.0))
                                    .bg(Theme::accent_amber()),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.0))
                                .font_weight(if is_active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_active {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_secondary()
                                })
                                .child(tab_label),
                        )
                        .child(
                            div()
                                .id(("agent-session-tab-close", tid))
                                .flex_none()
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(3.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .hover(|s| {
                                    s.bg(Theme::bg_card())
                                        .text_color(Theme::text_primary())
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.close_chat_tab(tid, cx);
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                );
            }
        }

        let header = div()
            .relative()
            .h(px(28.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(4.0))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel_header())
            .flex_none()
            .child(
                div()
                    .id("agent-history-btn")
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .bg(if a.history_open {
                        Theme::bg_selected()
                    } else {
                        Theme::bg_panel_header()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .tooltip(tree::tooltip("历史会话"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.agent.history_open = !s.agent.history_open;
                        s.agent.agent_menu_open = false;
                        s.agent.model_menu_open = false;
                        s.agent.perm_menu_open = false;
                        if s.agent.history_open && !s.agent.loading {
                            s.agent_request(
                                Request::History,
                                "GET",
                                "chats".into(),
                                Value::Null,
                            );
                        }
                        cx.notify();
                    }))
                    .child(icon_history),
            )
            .child(tab_strip)
            .child(
                div()
                    .id("agent-new-tab-btn")
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_size(px(14.0))
                    .text_color(Theme::text_secondary())
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::accent_blue()))
                    .tooltip(tree::tooltip("新建会话"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.open_new_chat_tab(
                            String::new(),
                            json!({"scope":"workspace"}),
                            None,
                            cx,
                        );
                        cx.notify();
                    }))
                    .child("＋"),
            );

        let _ = title;
        root = root.child(header);

        let scroll_handle = (a.page == Page::Chat).then(|| a.scroll.clone());
        let body = crate::ui::selectable::selectable_scope(
            "agent-chat",
            scroll_handle,
            || match a.page {
                Page::Chat => self.conversation_log(a,false,cx),
            },
        );
        root = root.child(
            div()
                .id(("agent-body", a.page as usize))
                .w_full()
                .min_w_0()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .when(a.page == Page::Chat, |d| d.track_scroll(&a.scroll))
                .child(body),
        );

        // Left slide-over History Drawer (does NOT replace or cover the entire chat view)
        if a.history_open {
            let mut drawer = div()
                .id("agent-history-drawer")
                .w(px(230.0))
                .h_full()
                .flex()
                .flex_col()
                .bg(Theme::bg_popover())
                .border_r_1()
                .border_color(Theme::border_strong())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .p(px(6.0))
                        .border_b_1()
                        .border_color(Theme::border())
                        .child(
                            div()
                                .id("drawer-new-chat")
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(4.0))
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(5.0))
                                .bg(Theme::bg_selected())
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::accent_blue())
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.agent.history_open = false;
                                    s.open_new_chat_tab(
                                        String::new(),
                                        json!({"scope":"workspace"}),
                                        None,
                                        cx,
                                    );
                                    cx.notify();
                                }))
                                .child("+ 新增会话"),
                        ),
                );
            let mut list = div()
                .id("drawer-history-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(3.0));
            if a.history.is_empty() {
                list = list.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child("暂无历史对话"),
                );
            } else {
                for (hi, chat) in a.history.iter().enumerate() {
                    let id = field(chat, "id").to_owned();
                    let spec=chat["specId"].as_str().map(str::to_owned);
                    let mut chat_title=field(chat,"title").to_owned();
                    if spec.is_some() && !chat_title.starts_with("Spec · "){
                        chat_title=format!("Spec · {chat_title}");
                    }
                    let display_title = if chat_title.is_empty() {
                        "未命名对话".to_string()
                    } else {
                        chat_title
                    };
                    let tip_title = display_title.clone();
                    let click_title = display_title.clone();
                    let delete_id = id.clone();
                    let selected = a.chat_id.as_ref() == Some(&id);
                    list = list.child(
                        div()
                            .id(("drawer-chat", hi))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(4.0))
                            .pl(px(8.0))
                            .pr(px(4.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .tooltip(tree::tooltip(tip_title))
                            .bg(if selected {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_popover()
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.agent.history_open = false;
                                if let Some(sid)=&spec{
                                    let record=s.specs.entries().iter().find(|v|field(v,"id")==sid).cloned();
                                    if let Some(record)=record && s.health.as_ref().is_some_and(|h|!h.read_only){
                                        s.open_link(s.specs.workspace(),record,Some(("resume",id.clone())),cx);
                                    }else{
                                        s.agent.notice="未找到可用的 Spec，请检查工作区及只读状态".into();
                                    }
                                    cx.notify();
                                    return
                                }
                                s.open_history_chat_in_tab(
                                    id.clone(),
                                    click_title.clone(),
                                    None,
                                    json!({"scope":"workspace"}),
                                    cx,
                                );
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_primary())
                                    .child(SharedString::from(display_title)),
                            )
                            .child(
                                div()
                                    .id(("drawer-chat-del", hi))
                                    .flex_none()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| {
                                        s.bg(Theme::bg_card())
                                            .text_color(Theme::accent_red())
                                    })
                                    .tooltip(tree::tooltip("删除会话"))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.delete_history_chat(delete_id.clone(), cx);
                                        cx.notify();
                                    }))
                                    .child("×"),
                            ),
                    );
                }
            }
            drawer = drawer.child(list);

            root = root.child(
                gpui::deferred(
                    div()
                        .absolute()
                        .top(px(28.0))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .flex()
                        .flex_row()
                        .child(drawer)
                        .child(
                            div()
                                .id("drawer-backdrop")
                                .flex_1()
                                .h_full()
                                .bg(gpui::rgba(0x00000022))
                                .occlude()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|s, _, _, cx| {
                                        cx.stop_propagation();
                                        s.agent.history_open = false;
                                        cx.notify();
                                    }),
                                ),
                        ),
                )
                .with_priority(8),
            );
        }

        if !a.notice.is_empty() {
            root = root.child(
                div()
                    .px(px(10.0))
                    .py(px(2.0))
                    .text_color(Theme::accent_amber())
                    .text_size(px(11.))
                    .child(a.notice.clone()),
            );
        }

        if let Some(req) = a.pending.front() {
            let mut controls = line();
            for opt in rows(req, "options")
                .iter()
                .map(Some)
                .chain(std::iter::once(None))
            {
                let path = endpoint("sessions", a.sid().unwrap_or_default(), "/permission");
                let data = json!({"requestId":req["requestId"],"optionId":opt.map(|o|&o["optionId"]),"cancelled":opt.is_none()});
                let label = opt
                    .map(|o| field(o, "name"))
                    .unwrap_or("拒绝此次请求")
                    .to_owned();
                controls = controls.child(button(
                    format!("permission-{}", data["optionId"]),
                    label,
                    false,
                    cx,
                    move |s, _| {
                        s.agent_request(Request::Permission, "POST", path.clone(), data.clone())
                    },
                ));
            }
            root = root.child(
                column()
                    .mx(px(10.0))
                    .mb(px(6.0))
                    .p(px(8.))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(Theme::border_strong())
                    .bg(Theme::bg_card())
                    .child(field(req, "title").to_owned())
                    .child(controls),
            );
        }

        if a.page == Page::Chat {
            if a.external_busy {
                return root.child(
                    div()
                        .p(px(10.0))
                        .child(caption("此对话正在运行，请稍后从历史重新打开")),
                );
            }

            // FIFO queued messages waiting bar (supports Edit back to composer, Immediate Interrupt+Send, Delete, or Clear)
            if !a.queued_messages.is_empty() {
                let q_len = a.queued_messages.len();
                let header_text = if a.interrupting {
                    format!("正在中断并发送队头（共 {q_len} 条）…")
                } else if a.busy {
                    format!("待发送队列（{q_len}）· 再按 Enter 立即中断发送队头")
                } else {
                    format!("待发送队列（{q_len}）")
                };
                let mut rows_box = div()
                    .id("queued-messages-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .max_h(px(120.0))
                    .overflow_y_scroll();
                for (idx, item) in a.queued_messages.iter().enumerate() {
                    let preview = item.display.lines().next().unwrap_or("").trim().to_owned();
                    let edit_idx = idx;
                    let del_idx = idx;
                    let can_edit = item.action.is_none() || item.action.as_deref() == Some("spec_plan");
                    rows_box = rows_box.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_panel_header())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(10.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_muted())
                                            .child(format!("#{}", idx + 1)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_primary())
                                            .child(SharedString::from(preview)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .flex_none()
                                    .when(can_edit, |d| {
                                        d.child(
                                            div()
                                                .id(SharedString::from(format!("queued-edit-btn-{idx}")))
                                                .px(px(5.0))
                                                .py(px(1.5))
                                                .rounded(px(3.0))
                                                .border_1()
                                                .border_color(Theme::border())
                                                .cursor_pointer()
                                                .text_size(px(10.0))
                                                .text_color(Theme::text_secondary())
                                                .hover(|s| s.bg(Theme::bg_hover()))
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    if let Some(removed) =
                                                        s.agent.queued_messages.remove(edit_idx)
                                                    {
                                                        s.composer.update(cx, |c, cx| {
                                                            c.replace_with_undo(removed.content, cx)
                                                        });
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("编辑"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("queued-del-btn-{idx}")))
                                            .px(px(4.0))
                                            .py(px(1.0))
                                            .rounded(px(3.0))
                                            .cursor_pointer()
                                            .text_size(px(10.5))
                                            .text_color(Theme::text_muted())
                                            .hover(|s| s.text_color(Theme::accent_red()))
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                s.agent.queued_messages.remove(del_idx);
                                                cx.notify();
                                            }))
                                            .child("×"),
                                    ),
                            ),
                    );
                }

                let action_btn = if a.busy {
                    div()
                        .id("queued-send-now-btn")
                        .px(px(6.0))
                        .py(px(2.5))
                        .rounded(px(4.0))
                        .bg(Theme::accent_blue())
                        .cursor_pointer()
                        .text_size(px(10.0))
                        .text_color(Theme::primary_fg())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.interrupt_and_send_queued();
                            cx.notify();
                        }))
                        .child("立即发送")
                } else {
                    div()
                        .id("queued-send-next-btn")
                        .px(px(6.0))
                        .py(px(2.5))
                        .rounded(px(4.0))
                        .bg(Theme::accent_blue())
                        .cursor_pointer()
                        .text_size(px(10.0))
                        .text_color(Theme::primary_fg())
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(next) = s.agent.queued_messages.pop_front() {
                                s.dispatch_turn(next);
                            }
                            cx.notify();
                        }))
                        .child("发送下一条")
                };

                root = root.child(
                    div()
                        .mx(px(10.0))
                        .mb(px(6.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(Theme::bg_card())
                        .border_1()
                        .border_color(Theme::border_active())
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::accent_blue())
                                        .child(header_text),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .flex_none()
                                        .child(action_btn)
                                        .child(
                                            div()
                                                .id("queued-clear-btn")
                                                .px(px(5.0))
                                                .py(px(2.5))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .text_size(px(10.0))
                                                .text_color(Theme::text_muted())
                                                .hover(|s| s.text_color(Theme::accent_red()))
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    s.agent.queued_messages.clear();
                                                    cx.notify();
                                                }))
                                                .child("清空"),
                                        ),
                                ),
                        )
                        .child(rows_box),
                );
            }

            // Compute current model / effort / permission labels from live session or local preference cache
            let opts = a.effective_config_options();
            let current_opt_label = |preds: &[&str]| -> Option<String> {
                let opt = opts.iter().find(|o| {
                    let id = field(o, "id").to_ascii_lowercase();
                    let cat = field(o, "category").to_ascii_lowercase();
                    let name = field(o, "name").to_ascii_lowercase();
                    preds
                        .iter()
                        .any(|p| id.contains(p) || cat.contains(p) || name.contains(p))
                })?;
                let cv = field(opt, "currentValue");
                rows(opt, "options")
                    .iter()
                    .flat_map(|o| {
                        if o["options"].is_array() {
                            rows(o, "options")
                        } else {
                            std::slice::from_ref(o)
                        }
                    })
                    .find(|o| field(o, "value") == cv)
                    .map(|o| field(o, "name").to_owned())
                    .filter(|s| !s.is_empty())
            };
            let model_label = current_opt_label(&["model", "模型"]).unwrap_or_else(|| "模型".into());
            let effort_label = current_opt_label(&["effort", "reason", "think", "思考"]);
            let model_pill_text = match effort_label {
                Some(ef) => format!("{model_label} · {ef}"),
                None => model_label,
            };

            let perm_mode = a.effective_permission_mode();
            let (perm_icon, perm_label) = match perm_mode {
                "review" => ("🔒", "Request Review"),
                "turbo" => ("⚡", "Turbo"),
                _ => ("🛡", "Auto"),
            };

            let has_draft = !self.composer.read(cx).text.trim().is_empty() || !a.active_tools.is_empty();
            let fg = Theme::primary_fg();
            // Upward arrow drawn with crisp vector PathBuilder (no rotated-border artifacts)
            let icon_arrow_up = gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let cx = bounds.origin.x + bounds.size.width * 0.5;
                    let cy = bounds.origin.y + bounds.size.height * 0.5;
                    let mut p = PathBuilder::stroke(px(1.8));
                    // Vertical shaft
                    p.move_to(point(cx, cy + px(4.5)));
                    p.line_to(point(cx, cy - px(4.0)));
                    // Arrowhead wings
                    p.move_to(point(cx - px(3.8), cy - px(0.5)));
                    p.line_to(point(cx, cy - px(4.3)));
                    p.line_to(point(cx + px(3.8), cy - px(0.5)));
                    if let Ok(shape) = p.build() {
                        window.paint_path(shape, fg);
                    }
                },
            )
            .w(px(14.0))
            .h(px(14.0));
            // Square stop icon
            let icon_stop_square = div().w(px(9.0)).h(px(9.0)).rounded(px(2.0)).bg(fg);

            let (draft_text, draft_cursor) = {
                let c = self.composer.read(cx);
                (c.text.clone(), c.cursor)
            };
            let slash_popup = self.slash_menu_options(&draft_text, draft_cursor);
            let slash_open = slash_popup.is_some();
            let slash_total = 4 + a.available_commands().len();

            let mut dock = div()
                .relative()
                .mx(px(8.0))
                .mb(px(8.0))
                .border_1()
                .border_color(Theme::border_strong())
                .rounded(px(11.))
                .px(px(8.))
                .pt(px(6.))
                .pb(px(5.))
                .bg(Theme::bg_card())
                .flex()
                .flex_col()
                .gap(px(3.0))
                .flex_none()
                .capture_key_down(cx.listener(|s, ev: &gpui::KeyDownEvent, w, cx| {
                    let (draft, cursor) = {
                        let c = s.composer.read(cx);
                        (c.text.clone(), c.cursor)
                    };
                    // Backspace on empty composer removes the last attached tool chip.
                    if ev.keystroke.key == "backspace"
                        && draft.is_empty()
                        && !s.agent.active_tools.is_empty()
                        && s.slash_menu_options(&draft, cursor).is_none()
                    {
                        s.agent.active_tools.pop();
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    let Some((stage, _, options, _)) = s.slash_menu_options(&draft, cursor) else {
                        return;
                    };
                    match ev.keystroke.key.as_str() {
                        "up" if !options.is_empty() => {
                            let len = options.len();
                            s.agent.slash_index = (s.agent.slash_index + len - 1) % len;
                            cx.stop_propagation();
                            cx.notify();
                        }
                        "down" if !options.is_empty() => {
                            s.agent.slash_index = (s.agent.slash_index + 1) % options.len();
                            cx.stop_propagation();
                            cx.notify();
                        }
                        "tab" if !options.is_empty() => {
                            let idx = s.agent.slash_index.min(options.len() - 1);
                            let chosen = options[idx].clone();
                            s.apply_slash_option(&chosen, Some(w), cx);
                            cx.stop_propagation();
                            cx.notify();
                        }
                        "escape" => {
                            if stage != SlashStage::Root {
                                s.agent.slash_stage = SlashStage::Root;
                                s.agent.slash_index = 0;
                            } else {
                                s.agent.slash_menu_open = false;
                                s.agent.slash_dismissed_text = Some(draft);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }
                        _ => {}
                    }
                }));

            if let Some((stage, query, options, _total_cmds)) = slash_popup {
                let active_idx = if options.is_empty() {
                    0
                } else {
                    a.slash_index.min(options.len() - 1)
                };
                let mut menu = div()
                    .w_full()
                    .max_h(px(248.0))
                    .p(px(4.0))
                    .rounded(px(10.0))
                    .bg(Theme::bg_popover())
                    .border_1()
                    .border_color(Theme::border_strong())
                    .flex()
                    .flex_col();

                if stage != SlashStage::Root {
                    let sub_title = match stage {
                        SlashStage::CodialTarget => "← 选择同步目标（Esc 返回）",
                        SlashStage::SpecRunTarget => "← 选择要执行的 Spec（Esc 返回）",
                        SlashStage::SpecCheckTarget => "← 选择要核对的 Spec（Esc 返回）",
                        SlashStage::Root => "",
                    };
                    menu = menu.child(
                        div()
                            .id("slash-stage-back")
                            .px(px(10.0))
                            .py(px(4.0))
                            .mb(px(2.0))
                            .border_b_1()
                            .border_color(Theme::border())
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.text_color(Theme::text_primary()))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.agent.slash_stage = SlashStage::Root;
                                s.agent.slash_index = 0;
                                cx.notify();
                            }))
                            .child(sub_title),
                    );
                }

                if options.is_empty() {
                    let empty_msg = match stage {
                        SlashStage::SpecRunTarget | SlashStage::SpecCheckTarget => {
                            "当前工作区暂无 Spec，可先使用 /spec-create 新建".to_owned()
                        }
                        _ => format!("无匹配 \"/{query}\"，按 Enter 仍会原样发送"),
                    };
                    menu = menu.child(
                        div()
                            .px(px(10.0))
                            .py(px(7.0))
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .child(SharedString::from(empty_msg)),
                    );
                } else {
                    let mut list = div()
                        .id("slash-cmd-list")
                        .max_h(px(220.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(1.0));
                    for (ci, opt) in options.iter().enumerate() {
                        let selected = ci == active_idx;
                        let opt_click = opt.clone();
                        let mut item = div()
                            .id(("slash-cmd", ci))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .bg(if selected {
                                Theme::bg_hover()
                            } else {
                                Theme::bg_popover()
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.apply_slash_option(&opt_click, Some(w), cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(14.0))
                                    .text_size(px(11.5))
                                    .text_color(if opt.is_platform {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(opt.icon),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .child(SharedString::from(opt.name.clone())),
                            );
                        if !opt.description.is_empty() {
                            item = item.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_muted())
                                    .child(SharedString::from(opt.description.clone())),
                            );
                        }
                        if let Some(badge) = &opt.badge {
                            item = item.child(
                                div()
                                    .flex_none()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(Theme::bg_card())
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_secondary())
                                    .child(SharedString::from(badge.clone())),
                            );
                        }
                        list = list.child(item);
                    }
                    menu = menu.child(list);
                }

                dock = dock.child(
                    gpui::deferred(
                        div()
                            .absolute()
                            .bottom(gpui::relative(1.0))
                            .mb(px(6.0))
                            .left(px(0.0))
                            .right(px(0.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(menu),
                    )
                    .with_priority(7),
                );
            }

            if a.agent_menu_open {
                let mut menu = div()
                    .w(px(196.0))
                    .p(px(5.0))
                    .rounded(px(8.0))
                    .bg(Theme::bg_popover())
                    .border_1()
                    .border_color(Theme::border_strong())
                    .flex()
                    .flex_col()
                    .gap(px(2.0));
                if logged_in_agents.is_empty() {
                    menu = menu.child(
                        div()
                            .p(px(6.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_muted())
                            .child("暂无已登录 Agent"),
                    );
                } else {
                    for (ai, ag) in logged_in_agents.iter().enumerate() {
                        let ag_id = field(ag, "id").to_owned();
                        let ag_name = field(ag, "name").to_owned();
                        let selected = a.agent == ag_id;
                        menu = menu.child(
                            div()
                                .id(("pick-agent", ai))
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if selected {
                                    Theme::bg_selected()
                                } else {
                                    Theme::bg_popover()
                                })
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if !s.agent.busy && s.agent.agent != ag_id {
                                        s.agent.agent = ag_id.clone();
                                        s.agent.session_configs.clear();
                                        s.agent.reset_chat();
                                        s.agent.persist_active_session_pref();
                                        s.maybe_prepare_uncached_agent();
                                    } else {
                                        s.agent.agent_menu_open = false;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(ag_name)),
                                )
                                .when(selected, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(Theme::accent_blue())
                                            .child("✓"),
                                    )
                                }),
                        );
                    }
                }
                menu = menu
                    .child(div().h(px(1.0)).w_full().my(px(2.0)).bg(Theme::border()))
                    .child(
                        div()
                            .id("manage-agents-link")
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::accent_blue())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.agent.agent_menu_open = false;
                                s.agent.settings.show_registry();
                                s.open_settings(cx);
                                cx.notify();
                            }))
                            .child("管理 Agent ↗"),
                    );
                dock = dock.child(
                    gpui::deferred(
                        div()
                            .absolute()
                            .bottom(px(42.0))
                            .left(px(0.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(menu),
                    )
                    .with_priority(7),
                );
            }
            if a.model_menu_open {
                dock = dock.child(
                    gpui::deferred(
                        div()
                            .absolute()
                            .bottom(px(42.0))
                            .left(px(0.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(self.render_model_popover(cx)),
                    )
                    .with_priority(7),
                );
            }
            if a.perm_menu_open {
                dock = dock.child(
                    gpui::deferred(
                        div()
                            .absolute()
                            .bottom(px(42.0))
                            .right(px(0.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(self.render_permission_popover(cx)),
                    )
                    .with_priority(7),
                );
            }

            if a.settings.skills(&a.agent).next().is_some() {
                let mut options = line().gap(px(4.0));
                for skill in a.settings.skills(&a.agent) {
                    let name = field(skill, "name").to_owned();
                    options = options.child(button(
                        format!("skill-{name}"),
                        format!("✦ {name}"),
                        a.skill == name,
                        cx,
                        move |s, _| {
                            s.agent.skill = if s.agent.skill == name {
                                String::new()
                            } else {
                                name.clone()
                            };
                        },
                    ));
                }
                dock = dock.child(
                    div()
                        .id("skills-list")
                        .max_h(px(64.))
                        .overflow_y_scroll()
                        .child(options),
                );
            }

            // Active tool chips row inside unified input box (icon + bold command name)
            if !a.active_tools.is_empty() {
                let mut chips_row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(4.0))
                    .pt(px(1.0));
                for (ti, chip) in a.active_tools.iter().enumerate() {
                    let chip_grp = SharedString::from(format!("tool-chip-grp-{ti}"));
                    let is_platform = chip.is_platform();
                    let rm_idx = ti;
                    chips_row = chips_row.child(
                        div()
                            .group(chip_grp.clone())
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(if is_platform {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_panel_header()
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if is_platform {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(chip.icon()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if is_platform {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .child(SharedString::from(chip.label())),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("tool-chip-rm-{ti}")))
                                    .invisible()
                                    .group_hover(chip_grp, |s| s.visible())
                                    .px(px(2.0))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| s.text_color(Theme::text_primary()))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        if rm_idx < s.agent.active_tools.len() {
                                            let removed = s.agent.active_tools.remove(rm_idx);
                                            if matches!(removed, ToolChip::SpecCreate)
                                                && s.agent.scope["profile"] == "spec-plan"
                                            {
                                                s.agent.scope = json!({"scope":"workspace"});
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child("×"),
                            ),
                    );
                }
                dock = dock.child(chips_row);
            }

            // Composer stays editable even while generating!
            dock = dock.child(self.composer.clone());

            // Composer bottom action bar inside the unified input box:
            // [/] [Agent ▾] [Model ▾]    [🛡 Perm ▾] [● ↑ / ■]
            let transparent = gpui::rgba(0x00000000);
            let mut right_actions = div().flex().items_center().gap(px(6.0)).flex_none();
            right_actions = right_actions.child(
                div()
                    .id("perm-popover-btn")
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(99.0))
                    .bg(if a.perm_menu_open {
                        Theme::bg_hover()
                    } else {
                        transparent
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .text_size(px(11.5))
                    .text_color(if a.perm_menu_open {
                        Theme::text_primary()
                    } else {
                        Theme::text_secondary()
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.agent.perm_menu_open = !s.agent.perm_menu_open;
                        s.agent.model_menu_open = false;
                        s.agent.agent_menu_open = false;
                        s.agent.history_open = false;
                        s.agent.slash_menu_open = false;
                        cx.notify();
                    }))
                    .child(perm_icon)
                    .child(perm_label)
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(Theme::text_muted())
                            .child("▾"),
                    ),
            );
            if a.busy && has_draft {
                // While generating AND user typed a follow-up: offer both compact stop + circular queue-send
                right_actions = right_actions
                    .child(
                        div()
                            .id("stop-circle-secondary")
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(99.0))
                            .bg(Theme::accent_red())
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.cancel_current_turn();
                                cx.notify();
                            }))
                            .child(icon_stop_square),
                    )
                    .child(
                        div()
                            .id("send-circle-btn")
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(99.0))
                            .bg(Theme::accent_blue())
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.submit_agent(cx);
                                cx.notify();
                            }))
                            .child(icon_arrow_up),
                    );
            } else if a.busy {
                // Generating with empty draft: circular button shows square stop icon
                right_actions = right_actions.child(
                    div()
                        .id("stop-circle-btn")
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(99.0))
                        .bg(Theme::accent_red())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.cancel_current_turn();
                            cx.notify();
                        }))
                        .child(icon_stop_square),
                );
            } else {
                // Idle: circular button shows upward arrow icon
                right_actions = right_actions.child(
                    div()
                        .id("send-circle-btn")
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(99.0))
                        .bg(if has_draft {
                            Theme::accent_blue()
                        } else {
                            Theme::border_strong()
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(has_draft, |d| d.cursor_pointer())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.submit_agent(cx);
                            cx.notify();
                        }))
                        .child(icon_arrow_up),
                );
            }

            let bottom_bar = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .pt(px(2.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .id("slash-popover-btn")
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded(px(99.0))
                                .bg(if slash_open {
                                    Theme::bg_hover()
                                } else {
                                    transparent
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .tooltip(crate::ui::tree_pane::tooltip(if slash_total > 0 {
                                    format!("Agent 原生命令 ({slash_total})，输入 / 也可呼出")
                                } else {
                                    "Agent 原生命令（输入 / 呼出）".into()
                                }))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|s, _, _, cx| {
                                    let next = !s.agent.slash_menu_open;
                                    s.agent.close_popovers();
                                    s.agent.slash_menu_open = next;
                                    s.agent.slash_index = 0;
                                    if next {
                                        s.agent.slash_dismissed_text = None;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if slash_open {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_secondary()
                                        })
                                        .child("/"),
                                ),
                        )
                        .child(
                            div()
                                .id("agent-picker-btn")
                                .flex_none()
                                .max_w(px(112.0))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(99.0))
                                .bg(if a.agent_menu_open {
                                    Theme::bg_hover()
                                } else {
                                    transparent
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.agent.agent_menu_open = !s.agent.agent_menu_open;
                                    s.agent.history_open = false;
                                    s.agent.model_menu_open = false;
                                    s.agent.perm_menu_open = false;
                                    s.agent.slash_menu_open = false;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(current_agent_name.to_owned())),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(9.5))
                                        .text_color(Theme::text_muted())
                                        .child("▾"),
                                ),
                        )
                        .child(
                            div()
                                .id("model-popover-btn")
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(99.0))
                                .bg(if a.model_menu_open {
                                    Theme::bg_hover()
                                } else {
                                    transparent
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.agent.model_menu_open = !s.agent.model_menu_open;
                                    s.agent.active_model_hover = None;
                                    s.agent.perm_menu_open = false;
                                    s.agent.agent_menu_open = false;
                                    s.agent.history_open = false;
                                    s.agent.slash_menu_open = false;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(model_pill_text)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(9.5))
                                        .text_color(Theme::text_muted())
                                        .child("▾"),
                                ),
                        ),
                )
                .child(right_actions);

            dock = dock.child(bottom_bar);
            root = root.child(dock);
        }

        if a.model_menu_open || a.perm_menu_open || a.agent_menu_open {
            root = root.child(
                gpui::deferred(
                    div()
                        .id("agent-popover-dismiss-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.agent.close_popovers();
                                cx.notify();
                            }),
                        ),
                )
                .with_priority(6),
            );
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reply_and_permission_lifecycle() {
        let mut a = Agent {
            busy: true,
            ..Default::default()
        };
        for text in ["这是", "回复"] {
            a.event(json!({"type":"message","text":text}));
        }
        assert_eq!(a.messages.len(), 1);
        assert_eq!(a.messages[0].1, "这是回复");
        a.event(json!({"type":"permission_request","requestId":"1"}));
        a.event(json!({"type":"permission_request","requestId":"2"}));
        a.response(Request::Permission, Value::Null);
        assert_eq!(a.pending[0]["requestId"], "2");
        a.event(json!({"type":"done","stopReason":"cancelled"}));
        assert!(!a.busy && a.pending.is_empty());
    }

    #[test]
    fn changing_disabled_agent_clears_old_session() {
        let mut a = Agent {
            agent: "old".into(),
            session: json!({"sessionId":"abc"}),
            ..Default::default()
        };
        a.response(
            Request::Agents,
            json!({"agents":[{"id":"old","enabled":false},{"id":"new"}]}),
        );
        assert_eq!(a.agent, "new");
        assert!(a.sid().is_none());
    }

    #[test]
    fn spec_plan_is_isolated_from_the_previous_tab() {
        let mut a = Agent {
            prefs_loaded: true,
            permission_mode: Some("turbo".into()),
            scope: json!({"scope":"workspace"}),
            ..Default::default()
        };
        a.ensure_tabs_initialized();
        let previous = a.active_tab_id;
        a.open_new_tab_inner(
            "原对话".into(), "Spec 规划".into(),
            json!({"scope":"workspace","profile":"spec-plan"}), None,
        );
        a.catalog = json!({"permissionMode":"turbo"});
        assert_eq!(a.effective_permission_mode(), "review");
        assert!(a.available_commands().is_empty());
        assert_eq!(a.switch_tab_inner(previous, String::new()).as_deref(), Some("原对话"));
        assert_eq!(a.effective_permission_mode(), "turbo");
    }

    #[test]
    fn tabs_cache_agent_model_permission_and_bindings_independently() {
        let mut a = Agent {
            prefs_loaded: true,
            agent: "codex".into(),
            ..Default::default()
        };
        a.ensure_tabs_initialized();
        let tab1 = a.active_tab_id;
        a.session_configs.insert("model".into(), "gpt-5".into());
        a.permission_mode = Some("review".into());
        a.binding_key = Some("plan:ws".into());
        a.event(json!({"type":"accepted","chatId":"chat-1"}));
        assert_eq!(
            a.session_store.bindings.get("plan:ws").map(String::as_str),
            Some("chat-1")
        );

        let tab2 = a.open_new_tab_inner(
            "draft-1".into(),
            "日常讨论".into(),
            json!({"scope":"workspace"}),
            None,
        );
        a.agent = "claude".into();
        a.session_configs.insert("model".into(), "sonnet".into());
        a.permission_mode = Some("turbo".into());
        a.event(json!({"type":"accepted","chatId":"chat-2"}));

        // Switching back to tab1 restores its independent agent, model, permission, and draft.
        let restored_draft = a.switch_tab_inner(tab1, "draft-2".into());
        assert_eq!(restored_draft.as_deref(), Some("draft-1"));
        assert_eq!(a.agent, "codex");
        assert_eq!(a.session_configs.get("model").map(String::as_str), Some("gpt-5"));
        assert_eq!(a.effective_permission_mode(), "review");

        // Switching to tab2 restores its independent settings and draft.
        let restored_draft_2 = a.switch_tab_inner(tab2, "draft-1b".into());
        assert_eq!(restored_draft_2.as_deref(), Some("draft-2"));
        assert_eq!(a.agent, "claude");
        assert_eq!(a.session_configs.get("model").map(String::as_str), Some("sonnet"));
        assert_eq!(a.effective_permission_mode(), "turbo");
        assert_eq!(
            a.session_store.bindings.get("plan:ws").map(String::as_str),
            Some("chat-1")
        );
    }

    #[test]
    fn slash_command_query_and_filtering_work() {
        assert_eq!(slash_query("/"), Some(""));
        assert_eq!(slash_query("/com"), Some("com"));
        assert_eq!(slash_query("/compact arg"), None);
        assert_eq!(slash_query("hello /compact"), None);

        let cmds = vec![
            SlashCommand {
                name: "review".into(),
                description: "Review changes".into(),
                input_hint: Some("<branch>".into()),
            },
            SlashCommand {
                name: "compact".into(),
                description: "Compact conversation context".into(),
                input_hint: None,
            },
            SlashCommand {
                name: "clear".into(),
                description: "Clear history".into(),
                input_hint: None,
            },
        ];
        let matched = filter_slash_commands(&cmds, "com");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].name, "compact");

        let by_desc = filter_slash_commands(&cmds, "history");
        assert_eq!(by_desc.len(), 1);
        assert_eq!(by_desc[0].name, "clear");
    }
}

impl Agent {
    pub(super) fn available_for_spec(&self) -> Vec<(String, String)> {
        rows(&self.catalog, "agents")
            .iter()
            .filter(|a| a["enabled"] != false)
            .map(|a| (field(a, "id").to_owned(), field(a, "name").to_owned()))
            .collect()
    }
    pub(super) fn hydrate_link(&mut self, record: &Value) {
        self.reset_chat();
        self.messages = rows(record, "messages")
            .iter()
            .map(|m| (field(m, "role").to_owned(), field(m, "text").to_owned()))
            .collect();
        self.scroll.scroll_to_bottom();
    }
    pub(super) fn push_link(&mut self, event: Value) {
        self.event(event)
    }
    pub(super) fn begin_link(&mut self, text: String) {
        self.messages.push(("user".into(), text));
        self.notice = "正在连接…".into();
        self.busy = true;
        self.scroll.scroll_to_bottom();
    }
    pub(super) fn link_scroll(&self) -> &ScrollHandle {
        &self.scroll
    }
    pub(super) fn link_notice(&self) -> String {
        self.notice.clone()
    }
    pub(super) fn clear_bound_chat(&mut self, id: &str) {
        if self.chat_id.as_deref() == Some(id) && !self.busy {
            self.reset_chat();
            self.notice = "此会话已绑定 Spec，请在「选择 Spec」中继续。".into();
        }
    }
    pub(super) fn available_chat(&self) -> Option<String> {
        if self.busy || self.external_busy || self.messages.is_empty() {
            None
        } else {
            self.chat_id.clone()
        }
    }
}
