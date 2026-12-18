mod settings;
use super::*;
use crate::api::acp::endpoint;
use gpui::ScrollHandle;
use serde_json::{Value, json};
use std::collections::VecDeque;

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
    History,
    Scope,
    Models,
}

#[derive(Default)]
pub(super) struct Agent {
    page: Page,
    catalog: Value,
    agent: String,
    scope: Value,
    scope_filter: &'static str,
    history: Vec<Value>,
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
    Test,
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
    Session(Value),
    Task(Value),
    Stream(Value),
    Failure(String),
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
    fn reset_chat(&mut self) {
        self.skill.clear();
        self.external_busy = false;
        self.session = Value::Null;
        self.chat_id = None;
        self.messages.clear();
        self.pending.clear();
        self.notice.clear();
        self.page = Page::Chat;
    }
    fn event(&mut self, v: Value) {
        match field(&v, "type") {
            "accepted" => {
                self.accepted = true;
                if let Some(id) = v["chatId"].as_str() {
                    self.chat_id = Some(id.into())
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
                } else if v["stopReason"] == "cancelled" {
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
                    self.notice = "已保存".into();
                    self.settings.close();
                }
            }
            Request::CapSave => {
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
                self.session["permissionMode"] = v["permissionMode"].clone();
                self.notice = "已更新会话权限".into();
            }
            Request::History => self.history = rows(&v, "chats").to_vec(),
            Request::Chat => {
                let chat = &v["chat"];
                let summary = &chat["summary"];
                self.reset_chat();
                self.agent = field(summary, "agentId").into();
                self.chat_id = Some(field(summary, "id").into());
                self.scope = json!({"scope":summary["scope"],"projectId":summary["projectId"],"moduleId":summary["moduleId"]});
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
            Request::Test => {
                self.notice = if v["ok"] == true {
                    "连接测试成功".into()
                } else if v["authRequired"] == true {
                    "需要先完成登录".into()
                } else {
                    format!("测试失败 · {}", field(&v, "error"))
                }
            }
            Request::Prepare => self.session = v,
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
    pub(super) fn init_agent(&mut self) {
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
        }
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
                a.loading = false;
                match res {
                    Ok(v) => {
                        a.response(kind, v);
                    }
                    Err(e) => a.notice = e,
                }
            }
            Update::Task(task) => {
                let refresh = task["status"] == "completed" && !a.busy;
                a.task = task;
                if refresh {
                    self.agent_request(Request::Agents, "GET", "agents".into(), Value::Null);
                }
            }
            Update::Session(s) => a.session = s,
            Update::Stream(v) => a.event(v),
            Update::Failure(e) => {
                a.busy = false;
                a.pending.clear();
                a.notice = e;
                a.session = Value::Null;
                if !a.accepted
                    && let Some((_, last)) = a.messages.pop()
                {
                    self.composer.update(cx, |c, cx| c.set(last, cx));
                }
            }
        }
    }
    pub(super) fn submit_agent(&mut self, cx: &mut Context<Self>) {
        let a = &mut self.agent;
        if a.external_busy || a.busy || a.loading || a.page != Page::Chat {
            return;
        }
        let text = self.composer.read(cx).text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if a.agent.is_empty() {
            a.notice = "请先在设置中选择 Agent".into();
            return;
        }
        let (client, tx, epoch) = (self.client.clone(), self.tx.clone(), self.agent_epoch);
        let mut start = a.scope.clone();
        start["agentId"] = json!(a.agent);
        start["chatId"] = json!(a.chat_id);
        let mut prompt = a.scope.clone();
        prompt["content"] = json!(text);
        if !a.skill.is_empty() && a.settings.skills(&a.agent).any(|m| m["name"] == a.skill) {
            prompt["skill"] = json!(a.skill);
        }
        let sid = a.sid().map(str::to_owned);
        a.messages.push(("user".into(), text));
        a.busy = true;
        a.accepted = false;
        a.notice = "正在建立会话…".into();
        a.scroll.scroll_to_bottom();
        self.composer.update(cx, |c, cx| c.set(String::new(), cx));
        std::thread::spawn(move || {
            let push = |event| tx.send(AsyncMsg::Agent(epoch, event)).is_ok();
            let run = || -> anyhow::Result<()> {
                let sid = match sid {
                    Some(id) => id,
                    None => {
                        let session = client.acp("POST", "sessions", start)?;
                        let id = field(&session, "sessionId").to_owned();
                        anyhow::ensure!(!id.is_empty(), "服务端没有返回会话编号");
                        if !push(Update::Session(session)) {
                            return Ok(());
                        }
                        id
                    }
                };
                client.turn(&sid, prompt, |v| push(Update::Stream(v)))
            };
            if let Err(e) = run() {
                push(Update::Failure(format!("{e:#}")));
            }
        });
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
    fn task_status(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let mut body = column();
        let read_only = self.health.as_ref().is_none_or(|h| h.read_only);
        if !a.task.is_null() && !read_only {
            let id = field(&a.task, "agentId").to_owned();
            body = body.child(format!("{} · {}", id, field(&a.task, "message")));
            if a.task["status"] == "running"
                && let Some(seq) = a.task["id"].as_u64()
            {
                body = body.child(button(
                    "cancel-task",
                    "取消任务",
                    false,
                    cx,
                    move |s, _| {
                        s.agent_request(
                            Request::StopTask,
                            "POST",
                            format!("tasks/{seq}/cancel"),
                            json!({}),
                        )
                    },
                ));
            }
            if a.task["status"] == "waiting" {
                for m in rows(&a.task["result"], "authMethods") {
                    let id = id.clone();
                    let data = json!({"action":"authenticate","methodId":m["id"]});
                    body = body.child(button(
                        format!("auth-{}", m["id"]),
                        format!("登录 · {}", field(m, "name")),
                        true,
                        cx,
                        move |s, _| s.start_task(id.clone(), data.clone()),
                    ));
                }
            }
        }
        body
    }
    fn agent_scope(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = column().child(caption("选择上下文后开启新对话"));
        let mut option = |id: String, label: String, value: Value| {
            button(id, label, value == self.agent.scope, cx, move |s, _| {
                if !s.agent.busy && !s.agent.loading {
                    s.agent.reset_chat();
                    s.agent.scope = value.clone();
                }
            })
        };
        for p in &self.tree {
            if self.agent.scope_filter == "project" {
                body = body.child(option(
                    format!("project-{}", p.project_id),
                    format!("工程 · {}", p.project_name),
                    json!({"scope":"project","projectId":p.project_id}),
                ));
                continue;
            }
            body = body.child(caption(p.project_name.clone()));
            for m in self
                .facts
                .domains
                .domains
                .iter()
                .filter(|m| m.project_id == p.project_id)
            {
                body = body.child(div().ml(px(15.)).child(option(
                    format!("scope-{}", m.id),
                    m.name.clone(),
                    json!({"scope":"module","projectId":p.project_id,"moduleId":m.id}),
                )));
            }
        }
        body
    }

    fn model_options(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut d = column().child(caption("会话参数由当前 Agent 提供"));
        let Some(id) = self.agent.sid() else {
            if self.agent.agent.is_empty()
                || self.agent.external_busy
                || self.health.as_ref().is_none_or(|h| h.read_only)
            {
                return d.child("请先选择可用的 Agent 和对话");
            }
            let mut start = self.agent.scope.clone();
            start["agentId"] = json!(self.agent.agent);
            start["chatId"] = json!(self.agent.chat_id);
            return d.child(button(
                "prepare",
                "启动会话并读取参数",
                true,
                cx,
                move |s, _| {
                    s.agent_request(Request::Prepare, "POST", "sessions".into(), start.clone())
                },
            ));
        };
        let opts = rows(
            &self.agent.session["capabilities"]["session"],
            "configOptions",
        );
        let modes = &self.agent.session["capabilities"]["session"]["modes"];
        let available = rows(modes, "availableModes");
        if !available.is_empty() {
            d = d.child("会话模式");
            for mode in available {
                let path = endpoint("sessions", id, "/config");
                let req = json!({"key":"$mode","value":mode["id"]});
                d = d.child(button(
                    format!("mode-{}", mode["id"]),
                    field(mode, "name").to_owned(),
                    modes["currentModeId"] == mode["id"],
                    cx,
                    move |s, _| s.agent_request(Request::Config, "POST", path.clone(), req.clone()),
                ));
            }
        }
        if opts.is_empty() && available.is_empty() {
            return d.child("此 Agent 没有提供可切换的参数");
        }
        for opt in opts {
            let key = field(opt, "id");
            d = d.child(field(opt, "name").to_owned());
            let mut bar = line();
            let all = rows(opt, "options").iter().flat_map(|o| {
                if o["options"].is_array() {
                    rows(o, "options")
                } else {
                    std::slice::from_ref(o)
                }
            });
            for o in all {
                let req = json!({"key":key,"value":o["value"]});
                let path = endpoint("sessions", id, "/config");
                bar = bar.child(button(
                    format!("opt-{key}-{}", o["value"]),
                    field(o, "name").to_owned(),
                    opt["currentValue"] == o["value"],
                    cx,
                    move |s, _| {
                        s.agent_request(Request::Config, "POST", path.clone(), req.clone());
                    },
                ));
            }
            d = d.child(bar);
        }
        d
    }

    fn chat_log(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let mut log = column();
        if a.messages.is_empty() {
            log = log
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("围绕代码提问"),
                )
                .child(caption("选择建议后可编辑，再点击发送。"));
            let starters = match field(&a.scope, "scope") {
                "project" => vec![
                    (
                        "规划业务模块",
                        "请分页读取 codial_module_plan_context，按核心实现方法、直接入口和直接访问表归纳工程业务模块，必要时核对源码。跳过人工锁定和证据不足的链路。用 codial_module_plan_propose 提交增量提案并报告编号与变更，先不应用。",
                    ),
                    (
                        "规划并应用业务模块",
                        "请分页读取 codial_module_plan_context，按业务语义整理功能链路，保留人工和合理归属。用 codial_module_plan_propose 提交增量调整，仅用本次返回编号调用 codial_module_plan_apply 并核验结果。",
                    ),
                    (
                        "复核分类",
                        "调用 codial_classify_queue 和 codial_classify_explain 检查本工程的待复核项，说明依据。",
                    ),
                ],
                "module" => vec![(
                    "梳理功能链路",
                    "梳理当前模块的入口、核心实现、表和跨模块调用，说明每个功能的边界。",
                )],
                _ => vec![(
                    "梳理跨工程依赖",
                    "调用 codial_project_profile 和 codial_contract_matches 说明各工程的上下游关系。",
                )],
            };
            for (label, prompt) in starters {
                log = log.child(button(label, label, false, cx, move |s, cx| {
                    s.composer.update(cx, |c, cx| c.set(prompt.into(), cx));
                }));
            }
        }
        for (i, (role, text)) in a.messages.iter().enumerate() {
            if role.starts_with("tool:") {
                log = log.child(caption(format!("工具 · {text}")));
                continue;
            }
            let user = role == "user";
            let content = text.clone();
            log = log.child(
                column()
                    .flex_none()
                    .rounded(px(7.))
                    .p(px(9.))
                    .bg(if user {
                        Theme::bg_selected()
                    } else {
                        Theme::bg_card()
                    })
                    .child(
                        line()
                            .justify_between()
                            .child(caption(if user { "你" } else { "Agent" }))
                            .child(button(
                                format!("copy-{i}"),
                                "复制",
                                false,
                                cx,
                                move |_, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        content.clone(),
                                    ))
                                },
                            )),
                    )
                    .child(div().line_height(px(20.)).child(text.clone())),
            );
        }
        log
    }

    pub(super) fn render_agent(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let mut root = column()
            .size_full()
            .p(px(10.))
            .text_size(px(13.))
            .bg(Theme::bg_panel());
        if !self.connected && !a.busy {
            return root
                .child("Agent 暂不可用")
                .child(caption("请从顶栏启动本机服务端，或重试连接。"))
                .child(button("retry-agent", "重新连接", true, cx, |s, _| {
                    s.trigger_refresh()
                }));
        }
        let title = a
            .messages
            .iter()
            .find(|(role, _)| role == "user")
            .map(|(_, t)| t.lines().next().unwrap_or_default())
            .unwrap_or("新对话");
        let status = if a.busy {
            "回复中"
        } else if a.sid().is_some() {
            "已连接"
        } else {
            "就绪"
        };
        let mut nav = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .border_b_1()
            .border_color(Theme::border())
            .pb(px(8.))
            .flex_none();
        if !a.busy {
            nav = nav.child(button(
                "history",
                if a.page == Page::Chat {
                    "☰ 历史"
                } else {
                    "‹ 对话"
                },
                false,
                cx,
                |s, _| {
                    if s.agent.loading {
                        return;
                    }
                    if s.agent.page == Page::Chat {
                        s.agent.page = Page::History;
                        s.agent_request(Request::History, "GET", "chats".into(), Value::Null);
                    } else {
                        s.agent.page = Page::Chat;
                    }
                },
            ));
        }
        nav = nav
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(Theme::accent_green())
                    .child(format!("● {status}")),
            );
        if !a.busy {
            nav = nav.child(button("new-chat", "＋", false, cx, |s, _| {
                if !s.agent.loading {
                    s.agent.reset_chat();
                }
            }));
        }
        root = root.child(nav);
        let body = match a.page {
            Page::Chat => self.chat_log(cx),

            Page::Scope => self.agent_scope(cx),
            Page::Models => self.model_options(cx),
            Page::History => {
                let mut list =
                    column().child(caption(format!("本工作区 · {} 个对话", a.history.len())));
                for chat in &a.history {
                    let id = field(chat, "id").to_owned();
                    let path = endpoint("chats", &id, "");
                    list = list.child(button(
                        format!("history-{id}"),
                        field(chat, "title").to_owned(),
                        a.chat_id.as_ref() == Some(&id),
                        cx,
                        move |s, _| {
                            s.agent_request(Request::Chat, "GET", path.clone(), Value::Null)
                        },
                    ));
                }
                list
            }
        };
        root = root.child(
            div()
                .id(("agent-body", a.page as usize))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .when(a.page == Page::Chat, |d| d.track_scroll(&a.scroll))
                .child(body),
        );
        if !a.notice.is_empty() {
            root = root.child(
                div()
                    .text_color(Theme::accent_amber())
                    .text_size(px(12.))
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
                    .p(px(8.))
                    .bg(Theme::bg_card())
                    .child(field(req, "title").to_owned())
                    .child(controls),
            );
        }
        if a.page == Page::Chat {
            if a.external_busy {
                return root.child(caption("此对话正在运行，请稍后从历史重新打开"));
            }
            if a.busy {
                if let Some(id) = a.sid() {
                    let path = endpoint("sessions", id, "/cancel");
                    root = root.child(button(
                        "cancel-turn",
                        "停止生成",
                        false,
                        cx,
                        move |s, _| {
                            s.agent_request(Request::Cancel, "POST", path.clone(), Value::Null)
                        },
                    ));
                }
            } else {
                let name = rows(&a.catalog, "agents")
                    .iter()
                    .find(|agent| agent["id"] == a.agent)
                    .map(|v| field(v, "name"))
                    .unwrap_or("配置 Agent");
                let current = field(&a.scope, "scope");
                let mut scopes = line();
                for (key, label) in [
                    ("workspace", "@全工作区"),
                    ("project", "@工程"),
                    ("module", "@模块"),
                ] {
                    scopes = scopes.child(button(key, label, current == key, cx, move |s, _| {
                        if s.agent.loading {
                            return;
                        }
                        if key == "workspace" {
                            if s.agent.scope["scope"] != "workspace" {
                                s.agent.reset_chat();
                                s.agent.scope = json!({"scope":"workspace"});
                            }
                        } else {
                            s.agent.page = Page::Scope;
                            s.agent.scope_filter = key;
                        }
                    }));
                }
                let target = match current {
                    "module" => self
                        .facts
                        .domains
                        .domains
                        .iter()
                        .find(|m| a.scope["moduleId"] == m.id)
                        .map(|m| m.name.clone()),
                    "project" => self
                        .tree
                        .iter()
                        .find(|p| a.scope["projectId"] == p.project_id)
                        .map(|p| p.project_name.clone()),
                    _ => None,
                };
                let mut options = line();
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
                let mut dock = column()
                    .border_1()
                    .border_color(Theme::border())
                    .rounded(px(10.))
                    .p(px(8.))
                    .flex_none()
                    .child(scopes);
                if let Some(label) = target {
                    dock = dock.child(caption(format!("当前范围 · {label}")));
                }
                if a.settings.skills(&a.agent).next().is_some() {
                    dock = dock.child(
                        div()
                            .id("skills-list")
                            .max_h(px(72.))
                            .overflow_y_scroll()
                            .child(options),
                    );
                }
                root = root.child(
                    dock.child(self.composer.clone()).child(
                        line()
                            .child(button(
                                "choose-agent",
                                format!("{name} ▾"),
                                false,
                                cx,
                                |s, cx| {
                                    s.agent.settings.show_registry();
                                    s.open_settings(cx);
                                },
                            ))
                            .child(button("models", "模型 ▾", false, cx, |s, _| {
                                s.agent.page = Page::Models
                            }))
                            .child(button("permission", "权限", false, cx, |s, cx| {
                                s.agent.settings.show_tools();
                                s.open_settings(cx);
                            }))
                            .child(button("submit", "发送 ↑", true, cx, |s, cx| {
                                s.submit_agent(cx)
                            })),
                    ),
                );
            }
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
}
