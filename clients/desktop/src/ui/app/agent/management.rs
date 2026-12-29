use crate::ui::components::{Icon, icon, labeled, UiAction, ButtonContent};
use super::*;
use crate::api::encode_path_segment as encode;

#[derive(Default)]
pub(super) struct Management {
    data: Value,
    selected: Option<String>,
    by_agent: bool,
    expanded: String,
    focus: String,
    native: BTreeMap<String, Value>,
    pending: Option<(String, String)>,
    seq: u64,
    pub(super) loading: bool,
    mutating: bool,
    notice: String,
    edit: bool,
    confirm: bool,
    memory: bool,
    logs: bool,
}

fn number(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or_default()
}
fn ago(v: &Value) -> String {
    let Some(ts) = v.as_u64() else {
        return "时间未知".into();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let mins = now.saturating_sub(ts) / 60000;
    match mins {
        0 => "刚刚".into(),
        1..=59 => format!("{mins} 分钟前"),
        60..=1439 => format!("{} 小时前", mins / 60),
        _ => format!("{} 天前", mins / 1440),
    }
}
fn progress(chat: &Value, c: &Value) -> String {
    let total = number(chat, "messageCount");
    let pos = number(c, "synced");
    let label = match field(c, "status") {
        "synced" => "已同步".into(),
        "syncing" => "同步中".into(),
        "failed" => "同步失败".into(),
        "rebuild" => "待重建".into(),
        _ => format!("待同步 {} 条", total.saturating_sub(pos)),
    };
    format!("{label}   {pos} / {total}")
}
fn card() -> gpui::Div {
    column()
        .flex_none()
        .p(px(10.))
        .rounded(px(7.))
        .border_1()
        .border_color(Theme::border())
        .bg(Theme::bg_card())
}
fn copy(id: String, text: String, cx: &mut Context<CodialApp>) -> impl IntoElement {
    button(id, UiAction::CopyId, false, cx, move |s, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        s.agent.management.notice = "已复制会话 ID".into();
    })
}
impl Management {
    fn chat(&self) -> Option<&Value> {
        rows(&self.data, "chats")
            .iter()
            .find(|v| v["id"].as_str() == self.selected.as_deref())
    }
    fn agent(&self, id: &str) -> Option<&Value> {
        rows(&self.data, "agents").iter().find(|v| v["id"] == id)
    }
    fn name(&self, id: &str) -> String {
        self.agent(id)
            .map(|a| field(a, "name"))
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned()
    }
    fn linked(&self, agent: &str, native: &str) -> bool {
        rows(&self.data, "chats").iter().any(|chat| {
            rows(chat, "children")
                .iter()
                .any(|c| c["agentId"] == agent && c["nativeId"] == native)
        })
    }
    fn presence(&self, c: &Value) -> &'static str {
        let Some(v) = self.native.get(field(c, "agentId")) else {
            return "未探测";
        };
        if v["supported"] == false {
            return "不支持探测";
        }
        if rows(v, "sessions")
            .iter()
            .any(|r| r["sessionId"] == c["nativeId"])
        {
            "已确认存在"
        } else {
            "列表中未确认"
        }
    }
}

impl Agent {
    pub(super) fn apply_managed_choice(&mut self) {
        if let Some((id, agent)) = self.management.pending.take()
            && self.chat_id.as_deref() == Some(id.as_str())
            && !self.busy
            && !self.external_busy
            && self.agent != agent
        {
            self.switch_child(agent);
            self.remember_agent();
            self.persist_active_session_pref();
        }
    }
}

impl CodialApp {
    fn management_request(
        &mut self,
        action: &str,
        method: &'static str,
        path: String,
        body: Value,
    ) {
        let state = &mut self.agent.management;
        if state.mutating {
            return;
        }
        state.mutating = method != "GET";
        state.seq += 1;
        state.loading = true;
        state.notice.clear();
        let (seq, action, client, tx, epoch) = (
            state.seq,
            action.to_owned(),
            self.client.clone(),
            self.tx.clone(),
            self.agent_epoch,
        );
        std::thread::spawn(move || {
            let res = client.acp(method, &path, body).map_err(|e| e.to_string());
            let _ = tx.send(AsyncMsg::Agent(epoch, Update::Management(seq, action, res)));
        });
    }
    pub(in crate::ui::app) fn refresh_management(&mut self) {
        let path = self
            .agent
            .management
            .selected
            .as_ref()
            .map(|id| format!("chat-management?chat={}", encode(id)))
            .unwrap_or_else(|| "chat-management".into());
        self.management_request("list", "GET", path, Value::Null);
    }
    pub(super) fn select_relation(&mut self, id: Option<String>, focus: String) {
        let m = &mut self.agent.management;
        if m.mutating {
            return;
        }
        m.selected = id;
        m.focus = focus;
        m.edit = false;
        m.confirm = false;
        m.logs = false;
        m.memory = false;
        self.refresh_management();
    }
    fn probe_children(&mut self, id: String, more: bool) {
        let mut path = format!("native-sessions?agentId={}", encode(&id));
        if more && let Some(v) = self.agent.management.native.get(&id) {
            path.push_str(&format!("&cursor={}", encode(field(v, "nextCursor"))));
        } else {
            self.agent.management.native.remove(&id);
        }
        self.management_request(&format!("probe:{id}"), "GET", path, Value::Null);
    }
    pub(super) fn management_result(
        &mut self,
        seq: u64,
        action: String,
        result: Result<Value, String>,
        cx: &mut Context<Self>,
    ) {
        let m = &mut self.agent.management;
        if m.seq != seq {
            return;
        }
        m.loading = false;
        m.mutating = false;
        let mut v = match result {
            Ok(v) => v,
            Err(e) => {
                m.notice = e;
                return;
            }
        };
        if let Some(agent) = action.strip_prefix("probe:") {
            if let Some(old) = m.native.get(agent) {
                let mut all = rows(old, "sessions").to_vec();
                for row in rows(&v, "sessions") {
                    if !all.iter().any(|s| s["sessionId"] == row["sessionId"]) {
                        all.push(row.clone());
                    }
                }
                v["sessions"] = all.into();
            }
            m.native.insert(agent.into(), v);
        } else if action == "list" {
            m.data = v;
        } else if action == "cli" {
            m.notice = "已请求打开原生终端，请核对会话 ID".into();
        } else if let Some(id) = action.strip_prefix("delete:") {
            m.selected = None;
            m.confirm = false;
            self.forget_local_chat(id.into(), cx);
            self.refresh_management();
        } else if action == "rename" {
            m.edit = false;
            let title = field(&v["summary"], "title");
            let id = field(&v["summary"], "id");
            for t in &mut self.agent.tabs {
                if t.chat_id.as_deref() == Some(id) {
                    t.title = title.into();
                }
            }
            if self.agent.chat_id.as_deref() == Some(id) {
                self.agent.title = title.into();
            }
            for h in &mut self.agent.history {
                if h["id"] == id {
                    h["title"] = title.into();
                }
            }
            self.refresh_management();
        }
    }
    fn continue_chat(&mut self, choice: Option<String>, cx: &mut Context<Self>) {
        if self.agent.loading {
            self.agent.management.notice = "请等待当前请求完成".into();
            return;
        }
        let Some(chat) = self.agent.management.chat().cloned() else {
            return;
        };
        let id = field(&chat, "id").to_owned();
        if let Some(spec) = chat["specId"].as_str() {
            let record = self
                .specs
                .entries()
                .iter()
                .find(|v| field(v, "id") == spec)
                .cloned();
            if let Some(record) = record
                && self.health.as_ref().is_some_and(|h| !h.read_only)
            {
                self.open_link(self.specs.workspace(), record, Some(("resume", id)), cx);
            } else {
                self.agent.management.notice = "未找到可用的 Spec，请检查工作区及只读状态".into();
            }
            return;
        }
        let open = self.agent.chat_id.as_ref() == Some(&id)
            || self
                .agent
                .tabs
                .iter()
                .any(|t| t.chat_id.as_ref() == Some(&id));
        self.agent.management.pending = choice.map(|a| (id.clone(), a));
        self.layout.show_agent();
        self.agent.page = Page::Chat;
        self.agent.close_popovers();
        self.open_history_chat_in_tab(
            id,
            field(&chat, "title").into(),
            None,
            json!({"scope":"workspace"}),
            cx,
        );
        if open {
            self.agent.apply_managed_choice();
        }
    }

    pub(in crate::ui::app) fn render_management(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.agent.management;
        let mut header = line();
        if m.selected.is_some() {
            header = header.child(button("rel-back", UiAction::Back, false, cx, |s, _| {
                s.select_relation(None, String::new())
            }));
        }
        header = header.child(div().flex_1().child("会话管理")).child(button(
            "rel-refresh",
            if m.loading { ButtonContent::from((Icon::Loading,"加载中…")) } else { UiAction::Refresh.into() },
            false,
            cx,
            |s, _| {
                if !s.agent.management.loading {
                    s.refresh_management();
                }
            },
        ));
        let mut base = column()
            .size_full()
            .p(px(10.))
            .bg(Theme::bg_panel())
            .text_color(Theme::text_primary())
            .text_size(px(13.))
            .child(header);
        if !m.notice.is_empty() {
            base = base.child(caption(m.notice.clone()));
        }
        let mut list = column()
            .id("relations-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if m.selected.is_some() {
            if let Some(chat) = m.chat() {
                list = list.child(self.relation_details(chat, cx));
            } else if !m.loading {
                list = list.child(caption("主会话不存在，请返回列表刷新"));
            }
        } else {
            let q = self.session_filter.read(cx).text.trim().to_lowercase();
            base = base
                .child(
                    line()
                        .child(button("rel-main", "主会话", !m.by_agent, cx, |s, _| {
                            s.agent.management.by_agent = false
                        }))
                        .child(button("rel-agent", "Agent", m.by_agent, cx, |s, _| {
                            s.agent.management.by_agent = true
                        })),
                )
                .child(self.session_filter.clone());
            if m.by_agent {
                list = list.child(self.agent_groups(&q, cx));
            } else {
                let mut count = 0;
                for chat in rows(&m.data, "chats") {
                    let children = rows(chat, "children");
                    let names = children
                        .iter()
                        .map(|c| m.name(field(c, "agentId")))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let title = field(chat, "title").to_owned();
                    let id = field(chat, "id").to_owned();
                    if !format!("{title} {id} {names} {}", chat["children"])
                        .to_lowercase()
                        .contains(&q)
                    {
                        continue;
                    }
                    count += 1;
                    let synced = children.iter().filter(|v| v["status"] == "synced").count();
                    let pending = children.iter().filter(|v| v["status"] == "pending").count();
                    let active = self.agent.chat_id.as_ref() == Some(&id);
                    list = list.child(
                        card()
                            .id(("relation", count as usize))
                            .cursor_pointer()
                            .hover(|d| d.bg(Theme::bg_hover()))
                            .child(div().truncate().child(if active {
                                format!("当前 · {title}")
                            } else {
                                title
                            }))
                            .child(caption(format!(
                                "{} 条消息 · {}  ·  {}",
                                number(chat, "messageCount"),
                                ago(&chat["updatedAt"]),
                                names
                            )))
                            .child(caption(format!(
                                "{synced} 已同步   {pending} 待同步   {} 其他",
                                children.len() - synced - pending
                            )))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.select_relation(Some(id.clone()), String::new());
                                cx.notify();
                            })),
                    );
                }
                if count == 0 && !m.loading {
                    list = list.child(caption("未找到会话"));
                }
            }
        }
        base.child(list)
    }

    fn agent_groups(&self, q: &str, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.agent.management;
        let mut groups = column();
        let mut ids = std::collections::BTreeSet::new();
        for a in rows(&m.data, "agents") {
            ids.insert(field(a, "id"));
        }
        for chat in rows(&m.data, "chats") {
            for c in rows(chat, "children") {
                ids.insert(field(c, "agentId"));
            }
        }
        if ids.is_empty() {
            groups = groups.child(caption("当前没有接入的 Agent"));
        }
        for id in ids {
            let name = m.name(id);
            let expanded = m.expanded == id;
            let enabled = m.agent(id).is_some_and(|a| a["enabled"] == true);
            let probe = m.native.get(id);
            let matches_agent = format!("{id} {name}").to_lowercase().contains(q);
            let bound: Vec<_> = rows(&m.data, "chats")
                .iter()
                .filter_map(|chat| {
                    let child = rows(chat, "children").iter().find(|c| c["agentId"] == id)?;
                    (matches_agent
                        || format!("{} {}", field(chat, "title"), field(child, "nativeId"))
                            .to_lowercase()
                            .contains(q))
                    .then_some((chat, child))
                })
                .collect();
            let free: Vec<_> = probe
                .into_iter()
                .flat_map(|v| rows(v, "sessions"))
                .filter(|row| {
                    !m.linked(id, field(row, "sessionId"))
                        && (matches_agent || row.to_string().to_lowercase().contains(q))
                })
                .collect();
            if !matches_agent && bound.is_empty() && free.is_empty() {
                continue;
            }
            let key = id.to_string();
            let label = format!(
                "{name}   ·   {} 个关联",
                bound.len()
            );
            groups = groups.child(button(
                format!("group-{id}"),
                (if expanded { Icon::Down } else { Icon::Right },label),
                expanded,
                cx,
                move |s, _| {
                    let m = &mut s.agent.management;
                    m.expanded = if expanded { String::new() } else { key.clone() };
                    if !expanded && enabled {
                        s.probe_children(key.clone(), false);
                    }
                },
            ));
            if !expanded {
                continue;
            }
            if enabled {
                let key = id.to_string();
                groups = groups.child(
                    line()
                        .child(button(
                            "probe-agent",
                            (Icon::Refresh,"刷新原生列表"),
                            false,
                            cx,
                            move |s, _| s.probe_children(key.clone(), false),
                        ))
                        .child(caption(if probe.is_some_and(|v| v["supported"] == false) {
                            "不支持探测"
                        } else {
                            "按原生 ID 匹配"
                        })),
                );
            } else {
                groups = groups.child(caption("Agent 未启用，显示本地绑定"));
            }
            for (i, (chat, c)) in bound.iter().enumerate() {
                let chat_id = field(chat, "id").to_owned();
                let key = id.to_string();
                groups = groups.child(
                    card()
                        .id(("bound-child", i))
                        .cursor_pointer()
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .child(div().truncate().child(field(chat, "title").to_owned()))
                        .child(caption(field(c, "nativeId").to_string()).truncate())
                        .child(caption(format!(
                            "{}   ·   {}",
                            progress(chat, c),
                            m.presence(c)
                        )))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.select_relation(Some(chat_id.clone()), key.clone());
                            cx.notify();
                        })),
                );
            }
            if !free.is_empty() {
                groups = groups.child(caption("未关联当前工作区的原生会话"));
            }
            for (i, row) in free.iter().enumerate() {
                let native = field(row, "sessionId").to_string();
                groups = groups.child(
                    card()
                        .child(div().truncate().child(field(row, "title").to_owned()))
                        .child(caption(native.clone()))
                        .child(caption(field(row, "cwd").to_owned()).truncate())
                        .child(line().child(copy(format!("copy-free-{i}"), native, cx))),
                );
            }
            if probe.is_some_and(|v| !field(v, "nextCursor").is_empty()) {
                let key = id.to_string();
                groups = groups.child(button(
                    "probe-more",
                    "加载更多",
                    false,
                    cx,
                    move |s, _| s.probe_children(key.clone(), true),
                ));
            }
        }
        groups
    }

    fn relation_details(&self, chat: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.agent.management;
        let id = field(chat, "id").to_string();
        let title = field(chat, "title").to_string();
        let total = number(chat, "messageCount");
        let children = rows(chat, "children");
        let busy = children.iter().any(|c| c["running"] == "busy") || chat["syncing"].is_string();
        let mut pane = column()
            .flex_none()
            .child(div().text_size(px(15.)).child(title.clone()))
            .child(caption(format!(
                "{} 条消息  ·  {} 个 Agent  ·  更新于{}",
                total,
                children.len(),
                ago(&chat["updatedAt"])
            )))
            .child(caption(id.clone()))
            .child(
                line()
                    .child(button(
                        "rel-continue",
                        "打开主会话",
                        true,
                        cx,
                        |s, cx| s.continue_chat(None, cx),
                    ))
                    .child(copy("copy-master".into(), id.clone(), cx)),
            )
            .child(
                div()
                    .mt(px(6.))
                    .child(labeled(Icon::Chat,format!("主会话   ·   {total} 条"))),
            );
        for (i, c) in children.iter().enumerate() {
            let agent = field(c, "agentId").to_owned();
            let selected = agent == m.focus;
            let current = self.agent.chat_id.as_ref() == Some(&id) && self.agent.agent == agent;
            let ratio = (number(c, "synced") as f32 / total.max(1) as f32).min(1.);
            let key = agent.clone();
            let head = column()
                .id(("child-row", i))
                .cursor_pointer()
                .child(
                    line()
                        .child(icon(if selected { Icon::Down } else { Icon::Right })).child(format!(
                            "{}{}",
                            m.name(&agent),
                            if current { "  · 当前使用" } else { "" }
                        ))
                        .child(caption(progress(chat, c))),
                )
                .child(
                    div().h(px(4.)).bg(Theme::border()).rounded(px(2.)).child(
                        div()
                            .h_full()
                            .w(gpui::relative(ratio))
                            .bg(Theme::accent_blue())
                            .rounded(px(2.)),
                    ),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.agent.management.focus = if selected { String::new() } else { key.clone() };
                    cx.notify();
                }));
            let mut child = card().ml(px(9.)).child(head);
            if selected {
                let native = field(c, "nativeId").to_owned();
                let running = match field(c, "running") {
                    "busy" => "执行中",
                    "connected" => "已连接",
                    _ => "已关闭",
                };
                child = child
                    .border_color(Theme::accent_blue())
                    .child(caption(format!(
                        "{running}   ·   原生会话{}",
                        m.presence(c)
                    )))
                    .child(caption(format!("原生 ID   {native}")))
                    .child(caption(field(c, "cwd").to_owned()).truncate());
                if let Some(last) = rows(chat, "records")
                    .iter()
                    .find(|r| r["agentId"] == agent && r["status"] == "success")
                {
                    child = child.child(caption(format!("上次同步   {}", ago(&last["finished"]))));
                }
                if !field(c, "liveId").is_empty() && c["liveId"] != c["nativeId"] {
                    child = child.child(caption(format!("重建中的 ID   {}", field(c, "liveId"))));
                }
                let mut actions = line().child(copy("copy-child".into(), native, cx));
                if let Some(cfg) = m.agent(&agent).filter(|v| v["enabled"] == true) {
                    let a = agent.clone();
                    actions =
                        actions.child(button("check-child", "探测", false, cx, move |s, _| {
                            s.probe_children(a.clone(), false)
                        }));
                    if !busy && chat["specId"].is_null() {
                        let a = agent.clone();
                        actions = actions.child(button(
                            "continue-child",
                            "使用此 Agent 继续",
                            true,
                            cx,
                            move |s, cx| s.continue_chat(Some(a.clone()), cx),
                        ));
                        if cfg["cli"] == true
                            && c["rebuild"] != true
                            && self.health.as_ref().is_some_and(|h| !h.read_only)
                        {
                            let path = format!("chats/{}/cli/{}", encode(&id), encode(&agent));
                            actions = actions.child(button(
                                "open-cli",
                                "打开原生 CLI",
                                false,
                                cx,
                                move |s, _| {
                                    s.management_request("cli", "POST", path.clone(), json!({}))
                                },
                            ));
                            child = child.child(caption("在终端新增的对话不会自动导入主会话。"));
                        }
                    }
                }
                child = child.child(actions);
            }
            pane = pane.child(child);
        }
        let mem = &chat["memory"];
        pane = pane.child(
            line()
                .child(button("rel-mem", "共享记忆", m.memory, cx, |s, _| {
                    s.agent.management.memory = !s.agent.management.memory
                }))
                .child(button("rel-logs", "同步记录", m.logs, cx, |s, _| {
                    s.agent.management.logs = !s.agent.management.logs
                })),
        );
        if m.memory {
            if mem.is_null() {
                pane = pane.child(caption("暂无已提交的共享记忆"));
            } else {
                let mut body = card().child(caption(format!(
                    "{} · 覆盖至 {} / {} · {}",
                    m.name(field(mem, "generatedBy")),
                    number(mem, "coveredThroughSeq"),
                    total,
                    ago(&mem["generatedAt"])
                )));
                for (key, label) in [
                    ("goals", "用户目标"),
                    ("constraints", "约束"),
                    ("decisions", "决策"),
                    ("completed", "已完成"),
                    ("pending", "待处理"),
                    ("affectedFiles", "相关文件"),
                ] {
                    let items = rows(&mem["summary"], key);
                    if items.is_empty() {
                        continue;
                    }
                    body = body.child(caption(label));
                    for item in items {
                        body = body.child(
                            div().child(
                                item.as_str()
                                    .unwrap_or_else(|| field(item, "content"))
                                    .to_owned(),
                            ),
                        );
                    }
                }
                pane = pane.child(body);
            }
        }
        if m.logs {
            if rows(chat, "records").is_empty() {
                pane = pane.child(caption("暂无同步记录"));
            }
            for r in rows(chat, "records") {
                let kind = match field(r, "strategy") {
                    "initial" => "首次同步",
                    "incremental" => "增量同步",
                    _ => "重建",
                };
                let from = number(r, "from");
                let end = number(r, "through");
                let read = if end >= from {
                    format!("{from}–{end}")
                } else {
                    "无".into()
                };
                let reason = field(r, "reason");
                let status = if r["status"] == "success" {
                    "成功"
                } else {
                    "失败"
                };
                pane = pane.child(
                    card()
                        .child(format!(
                            "{}  ·  {kind}  ·  {status}",
                            m.name(field(r, "agentId"))
                        ))
                        .child(caption(format!(
                            "起点 {}   目标 {}   读取 {read}   记忆覆盖 {}",
                            number(r, "before"),
                            number(r, "target"),
                            number(r, "covered")
                        )))
                        .child(caption(format!(
                            "{}  ·  {} ms   {reason}",
                            ago(&r["finished"]),
                            number(r, "finished").saturating_sub(number(r, "started"))
                        ))),
                );
            }
        }
        if !busy && !m.loading && chat["specId"].is_null() {
            let path = endpoint("chats", &id, "");
            if m.edit {
                pane = pane.child(self.session_title.clone()).child(
                    line()
                        .child(button("save-title", "保存", true, cx, move |s, cx| {
                            let title = s.session_title.read(cx).text.trim().to_string();
                            if !title.is_empty() {
                                s.management_request(
                                    "rename",
                                    "PATCH",
                                    path.clone(),
                                    json!({"title":title}),
                                );
                            }
                        }))
                        .child(button("cancel-title", "取消", false, cx, |s, _| {
                            s.agent.management.edit = false
                        })),
                );
            } else if m.confirm {
                pane = pane
                    .child(caption(
                        "删除本地主会话、共享记忆及全部关联？不会删除 Agent 原生记录。",
                    ))
                    .child(
                        line()
                            .child(button(
                                "confirm-delete",
                                "确认删除",
                                false,
                                cx,
                                move |s, _| {
                                    s.management_request(
                                        &format!("delete:{id}"),
                                        "DELETE",
                                        path.clone(),
                                        Value::Null,
                                    )
                                },
                            ))
                            .child(button("cancel-delete", "取消", false, cx, |s, _| {
                                s.agent.management.confirm = false
                            })),
                    );
            } else {
                pane = pane.child(
                    line()
                        .mt(px(8.))
                        .child(button(
                            "rel-rename",
                            UiAction::Rename,
                            false,
                            cx,
                            move |s, cx| {
                                s.session_title
                                    .update(cx, |input, cx| input.set(title.clone(), cx));
                                s.agent.management.edit = true;
                            },
                        ))
                        .child(button(
                            "rel-delete",
                            "删除主会话",
                            false,
                            cx,
                            |s, _| s.agent.management.confirm = true,
                        )),
                );
            }
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_ids_are_scoped_to_the_agent_and_missing_pages_are_not_loss() {
        let mut m = Management {
            selected: Some("chat".into()),
            data: json!({"chats":[{"id":"chat","messageCount":5,"children":[{"agentId":"alpha","nativeId":"same","synced":3,"status":"pending"}]}]}),
            ..Default::default()
        };
        let chat = m.chat().unwrap().clone();
        let c = &chat["children"][0];
        assert!(m.linked("alpha", "same"));
        assert!(!m.linked("beta", "same"));
        assert_eq!(progress(&chat, c), "待同步 2 条   3 / 5");
        assert_eq!(m.presence(c), "未探测");
        m.native.insert("alpha".into(), json!({"supported":false}));
        assert_eq!(m.presence(c), "不支持探测");
        m.native.insert(
            "alpha".into(),
            json!({"supported":true,"sessions":[],"nextCursor":"page2"}),
        );
        assert_eq!(m.presence(c), "列表中未确认");
        m.native.insert(
            "alpha".into(),
            json!({"supported":true,"sessions":[{"sessionId":"same"}]}),
        );
        assert_eq!(m.presence(c), "已确认存在");
    }

    #[test]
    fn child_navigation_never_switches_a_different_or_busy_tab() {
        let mut a = Agent::default();
        a.agent = "alpha".into();
        a.chat_id = Some("a".into());
        a.management.pending = Some(("b".into(), "beta".into()));
        a.apply_managed_choice();
        assert_eq!(a.agent, "alpha");
        a.busy = true;
        a.management.pending = Some(("a".into(), "beta".into()));
        a.apply_managed_choice();
        assert_eq!(a.agent, "alpha");
        assert!(a.management.pending.is_none());
    }
}
