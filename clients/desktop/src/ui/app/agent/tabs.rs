use super::*;
#[derive(Default)]
struct Effects {
    scroll: bool,
    persist: bool,
    options: Option<Vec<Value>>,
    commands: Option<Value>,
    next: Option<QueuedTurn>,
}
#[derive(Clone, Default)]
pub(in super::super) struct TabState {
    pub(super) id: u64,
    pub(super) title: String,
    pub(super) agent: String,
    pub(super) scope: Value,
    pub(super) chat_id: Option<String>,
    pub(super) binding_key: Option<String>,
    pub(super) session: Value,
    pub(super) messages: Vec<(String, String)>,
    pub(super) pending: VecDeque<Value>,
    pub(super) notice: String,
    pub(in super::super) busy: bool,
    pub(super) accepted: bool,
    pub(super) queued_messages: VecDeque<QueuedTurn>,
    pub(super) active_tools: Vec<ToolChip>,
    pub(super) interrupting: bool,
    pub(super) pending_cancel: bool,
    pub(super) user_stopped: bool,
    pub(super) expanded_tool_groups: HashSet<usize>,
    pub(super) expanded_user_messages: HashSet<usize>,
    pub(super) question_answers: HashMap<usize, questions::QuestionDraft>,
    pub(super) external_busy: bool,
    pub(super) skill: String,
    pub(super) draft: String,
    pub(super) session_configs: BTreeMap<String, String>,
    pub(super) permission_mode: Option<String>,
}

impl TabState {
    fn reduce(&mut self, v: Value) -> Effects {
        let mut effects = Effects::default();
        match field(&v, "type") {
            "accepted" => {
                self.accepted = true;
                if let Some(id) = v["chatId"].as_str() {
                    self.chat_id = Some(id.into());
                    effects.persist = true;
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
                effects.scroll = true;
            }
            "tool_call" => {
                let tag = format!("tool:{}", field(&v, "toolCallId"));
                let status = format!("{} · {}", field(&v, "title"), field(&v, "status"));
                if let Some((_, s)) = self.messages.iter_mut().find(|(id, _)| id == &tag) {
                    *s = status
                } else {
                    self.messages.push((tag, status));
                }
                effects.scroll = true;
            }
            "update" => {
                if v["update"]["sessionUpdate"] == "codial_sync" {
                    self.notice = if v["update"]["status"] == "syncing" {
                        "正在同步会话历史…".into()
                    } else {
                        String::new()
                    };
                }
                let opts = &v["update"]["configOptions"];
                if opts.is_array() {
                    self.session["capabilities"]["session"]["configOptions"] = opts.clone();
                    let list = opts.as_array().cloned().unwrap_or_default();
                    effects.options = Some(list);
                }
                if v["update"]["sessionUpdate"].as_str() == Some("available_commands_update")
                    && v["update"]["availableCommands"].is_array()
                {
                    let cmds = v["update"]["availableCommands"].clone();
                    self.session["availableCommands"] = cmds.clone();
                    if !self.agent.is_empty() {
                        effects.commands = Some(cmds);
                    }
                }
            }
            "permission_request" => {
                self.pending.push_back(v);
                self.notice = "需要确认操作".into();
            }
            "done" | "error" => {
                self.interrupting = false;
                self.pending_cancel = false;
                let stopped = std::mem::take(&mut self.user_stopped);
                if v["type"] == "done" && !stopped {
                    effects.next = self.queued_messages.pop_front();
                }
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
        effects
    }
}
impl Agent {
    pub(super) fn reduce_stream(&mut self, tid: u64, v: Value) -> Option<QueuedTurn> {
        let tab = self.tabs.iter_mut().find(|t| t.id == tid)?;
        let fx = tab.reduce(v);
        if let Some(cmds) = fx.commands {
            self.catalog["agentCapabilities"][&tab.agent]["availableCommands"] = cmds;
        }
        if fx.scroll && self.active_tab_id == tid {
            self.scroll.scroll_to_bottom();
        }
        if fx.persist {
            self.persist_tab(tid);
        }
        if let Some(opts) = fx.options {
            self.record_tab_options(tid, &opts);
        }
        fx.next
    }
    pub(super) fn event(&mut self, v: Value) {
        self.reduce_stream(self.active_tab_id, v);
    }
    pub(super) fn persist_tab(&mut self, tid: u64) {
        if !self.prefs_loaded {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == tid) else {
            return;
        };
        let mut dirty = false;
        if let Some(cid) = tab.chat_id.clone().filter(|s| !s.is_empty()) {
            let pref = SessionPref {
                agent: tab.agent.clone(),
                selected: self
                    .prefs
                    .get(&tab.agent)
                    .map(|p| p.merged_for(&tab.session_configs))
                    .unwrap_or_else(|| tab.session_configs.clone()),
                permission_mode: Some(
                    tab.permission_mode
                        .as_deref()
                        .or(tab.session["permissionMode"].as_str())
                        .or(self.catalog["permissionMode"].as_str())
                        .unwrap_or("auto")
                        .to_owned(),
                ),
            };
            self.session_store.sessions.insert(cid.to_owned(), pref);
            dirty = true;
            if let Some(bkey) = tab.binding_key.as_deref().filter(|s| !s.is_empty()) {
                self.session_store
                    .bindings
                    .insert(bkey.to_owned(), cid.to_owned());
            }
        }
        if dirty {
            save_session_store(&self.session_store);
        }
    }
    pub(super) fn record_tab_options(&mut self, tid: u64, opts: &[Value]) {
        if opts.is_empty() {
            return;
        }
        self.ensure_prefs_loaded();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tid) else {
            return;
        };
        if tab.agent.is_empty() {
            return;
        }
        let corrected = tab
            .session
            .get_mut("correctedConfigs")
            .map(Value::take)
            .unwrap_or_default();
        let rejected = corrected.as_array().map(Vec::as_slice).unwrap_or_default();
        reconcile_options(opts, rejected, &mut tab.session_configs);
        if !rejected.is_empty() {
            tab.notice = format!(
                "{} 已改用当前模型的有效配置",
                rejected
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("、")
            );
        }
        let entry = self.prefs.entry(tab.agent.clone()).or_default();
        entry.reconcile(opts, rejected);
        entry.config_options = opts.to_vec();
        for opt in opts {
            let id = field(opt, "id");
            let cur = field(opt, "currentValue");
            if !id.is_empty() && !cur.is_empty() {
                tab.session_configs
                    .entry(id.to_owned())
                    .or_insert_with(|| cur.to_owned());
            }
        }
        save_agent_prefs(&self.prefs);
        self.persist_tab(tid);
    }
}

#[test]
fn background_turn_does_not_take_focus_or_touch_other_drafts() {
    let mut a = Agent::default();
    let active = a.active_tab_id;
    a.tabs.push(TabState {
        id: 99,
        busy: true,
        draft: "keep".into(),
        ..Default::default()
    });
    a.reduce_stream(99, json!({"type":"message","text":"reply"}));
    a.reduce_stream(99, json!({"type":"done"}));
    assert_eq!(a.active_tab_id, active);
    assert!(a.messages.is_empty());
    assert_eq!(a.tabs[1].draft, "keep");
    assert_eq!(a.tabs[1].messages[0].1, "reply");
    assert!(!a.tabs[1].busy);
}
