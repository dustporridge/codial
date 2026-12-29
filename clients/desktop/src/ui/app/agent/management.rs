use super::*;
use crate::api::encode_path_segment as encode;
use crate::foundation::theme::{radius, space, text_size};
use crate::ui::components::{ButtonContent, Icon, icon, labeled};

#[derive(Default)]
pub(super) struct Management {
    data: Value,
    selected: Option<String>,
    focus: String,
    pending: Option<(String, String)>,
    seq: u64,
    pub(super) loading: bool,
    mutating: bool,
    notice: String,
    edit_id: Option<String>,
    confirm_delete_id: Option<String>,
}

fn number(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or_default()
}

fn lane_color(idx: usize) -> gpui::Rgba {
    match idx % 5 {
        0 => Theme::accent_blue(),
        1 => Theme::accent_green(),
        2 => Theme::accent_purple(),
        3 => Theme::accent_amber(),
        _ => Theme::accent_cyan(),
    }
}

fn child_status_brief(chat: &Value, c: &Value) -> (String, gpui::Rgba) {
    let total = number(chat, "messageCount");
    let synced = number(c, "synced").min(total);
    match field(c, "status") {
        "synced" => (format!("{synced}/{total}"), Theme::accent_green()),
        "syncing" => (format!("同步中 {synced}/{total}"), Theme::accent_blue()),
        "failed" => (format!("失败 {synced}/{total}"), Theme::accent_red()),
        "rebuild" => (format!("待重建 {synced}/{total}"), Theme::accent_amber()),
        _ => {
            let gap = total.saturating_sub(synced);
            if gap > 0 {
                (format!("{synced}/{total} · 缺{gap}"), Theme::text_muted())
            } else {
                (format!("{synced}/{total}"), Theme::accent_green())
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrawerBtnKind {
    Primary,
    Soft,
    Secondary,
    Danger,
}

fn drawer_btn(
    id: impl Into<SharedString>,
    label: impl Into<ButtonContent>,
    kind: DrawerBtnKind,
    disabled: bool,
    cx: &mut Context<CodialApp>,
    action: impl Fn(&mut CodialApp, &mut Context<CodialApp>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (bg, fg, weight) = match kind {
        DrawerBtnKind::Primary => (Theme::accent_blue(), Theme::primary_fg(), FontWeight::MEDIUM),
        DrawerBtnKind::Soft => (Theme::bg_selected(), Theme::accent_blue(), FontWeight::MEDIUM),
        DrawerBtnKind::Secondary => (Theme::bg_card(), Theme::text_secondary(), FontWeight::NORMAL),
        DrawerBtnKind::Danger => (Theme::accent_red(), Theme::primary_fg(), FontWeight::MEDIUM),
    };
    let btn = div()
        .id(ElementId::Name(id.into()))
        .flex()
        .items_center()
        .justify_center()
        .px(px(space::SM))
        .py(px(space::XS))
        .rounded(px(radius::MD))
        .text_size(px(text_size::BODY))
        .line_height(px(16.))
        .font_weight(weight)
        .text_color(fg)
        .bg(bg)
        .when(disabled, |d| d.opacity(0.45).cursor_default())
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |s| match kind {
                    DrawerBtnKind::Primary | DrawerBtnKind::Danger => s.opacity(0.88),
                    DrawerBtnKind::Soft => s.bg(Theme::bg_hover()).text_color(Theme::accent_blue()),
                    DrawerBtnKind::Secondary => {
                        s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                    }
                })
                .active(|s| s.opacity(0.75))
        });
    label
        .into()
        .render(btn)
        .on_click(cx.listener(move |this, _, _, cx| {
            if disabled {
                return;
            }
            action(this, cx);
            cx.notify();
        }))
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

    pub(super) fn refresh_management(&mut self) {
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
        m.edit_id = None;
        m.confirm_delete_id = None;
        self.refresh_management();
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
        let v = match result {
            Ok(v) => v,
            Err(e) => {
                m.notice = e;
                return;
            }
        };
        if action == "list" {
            m.data = v;
        } else if action == "cli" {
            m.notice = "已请求打开原生终端，请核对会话 ID".into();
        } else if let Some(id) = action.strip_prefix("delete:") {
            if m.selected.as_deref() == Some(id) {
                m.selected = None;
                m.focus.clear();
            }
            m.confirm_delete_id = None;
            self.forget_local_chat(id.into(), cx);
            self.refresh_management();
        } else if action == "rename" {
            m.edit_id = None;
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

    /// Two-column History Drawer:
    /// Left: searchable session history list (with inline rename & delete confirm).
    /// Right: bottom-up proportional Git branch graph for the currently selected session.
    pub(super) fn render_history_drawer(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let a = &self.agent;
        let m = &a.management;
        let active_chat_id = m.selected.as_deref().or(a.chat_id.as_deref());
        let show_graph = active_chat_id.is_some();

        // --- Left column: Session history list ---
        let mut left = div()
            .id("agent-history-list-col")
            .w(px(196.0))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .bg(Theme::bg_popover())
            .child(
                div()
                    .p(px(space::SM))
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .id("drawer-new-chat")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(space::XS))
                            .px(px(space::SM))
                            .py(px(6.0))
                            .rounded(px(radius::MD))
                            .bg(Theme::bg_selected())
                            .cursor_pointer()
                            .text_size(px(text_size::BODY))
                            .line_height(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::accent_blue())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .active(|s| s.opacity(0.75))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.agent.management.selected = None;
                                s.agent.management.focus.clear();
                                s.open_new_chat_tab(
                                    String::new(),
                                    json!({"scope":"workspace"}),
                                    None,
                                    cx,
                                );
                                cx.notify();
                            }))
                            .child(labeled(Icon::Add, crate::i18n::t("agent-add-session"))),
                    )
                    .child(div().w_full().min_w_0().child(self.session_filter.clone())),
            );

        // Inline notice banner
        if !m.notice.is_empty() {
            left = left.child(
                div()
                    .mx(px(space::SM))
                    .mb(px(space::XS))
                    .px(px(space::SM))
                    .py(px(space::XS))
                    .rounded(px(radius::MD))
                    .bg(Theme::bg_card())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(text_size::BODY))
                            .line_height(px(16.))
                            .text_color(Theme::accent_amber())
                            .child(m.notice.clone()),
                    )
                    .child(
                        div()
                            .id("drawer-notice-close")
                            .p(px(2.))
                            .rounded(px(radius::SM))
                            .cursor_pointer()
                            .text_color(Theme::text_muted())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.agent.management.notice.clear();
                                cx.notify();
                            }))
                            .child(icon(Icon::Close)),
                    ),
            );
        }

        // Inline rename bar
        if let Some(edit_id) = m.edit_id.clone() {
            let path = endpoint("chats", &edit_id, "");
            left = left.child(
                div()
                    .mx(px(space::SM))
                    .mb(px(space::XS))
                    .p(px(space::SM))
                    .rounded(px(radius::MD))
                    .bg(Theme::bg_card())
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .text_size(px(text_size::BODY))
                            .text_color(Theme::text_muted())
                            .child("重命名主会话"),
                    )
                    .child(self.session_title.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::XS))
                            .child(drawer_btn(
                                "drawer-save-title",
                                "保存",
                                DrawerBtnKind::Primary,
                                m.mutating,
                                cx,
                                move |s, cx| {
                                    let title = s.session_title.read(cx).text.trim().to_string();
                                    if !title.is_empty() {
                                        s.management_request(
                                            "rename",
                                            "PATCH",
                                            path.clone(),
                                            json!({"title": title}),
                                        );
                                    }
                                },
                            ))
                            .child(drawer_btn(
                                "drawer-cancel-title",
                                "取消",
                                DrawerBtnKind::Secondary,
                                m.mutating,
                                cx,
                                |s, _| s.agent.management.edit_id = None,
                            )),
                    ),
            );
        }

        // Inline delete confirmation bar
        if let Some(del_id) = m.confirm_delete_id.clone() {
            let path = endpoint("chats", &del_id, "");
            left = left.child(
                div()
                    .mx(px(space::SM))
                    .mb(px(space::XS))
                    .p(px(space::SM))
                    .rounded(px(radius::MD))
                    .bg(Theme::bg_card())
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .text_size(px(text_size::BODY))
                            .line_height(px(16.))
                            .text_color(Theme::accent_red())
                            .child("删除本地主会话及关联？不会删除 Agent 原生记录。"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::XS))
                            .child(drawer_btn(
                                "drawer-confirm-del",
                                "确认删除",
                                DrawerBtnKind::Danger,
                                m.mutating,
                                cx,
                                move |s, _| {
                                    s.management_request(
                                        &format!("delete:{del_id}"),
                                        "DELETE",
                                        path.clone(),
                                        Value::Null,
                                    );
                                },
                            ))
                            .child(drawer_btn(
                                "drawer-cancel-del",
                                "取消",
                                DrawerBtnKind::Secondary,
                                m.mutating,
                                cx,
                                |s, _| s.agent.management.confirm_delete_id = None,
                            )),
                    ),
            );
        }

        let q = self.session_filter.read(cx).text.trim().to_lowercase();
        let source: &[Value] = if !a.history.is_empty() {
            &a.history
        } else {
            rows(&m.data, "chats")
        };

        let mut list = div()
            .id("drawer-history-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(space::SM))
            .pb(px(space::SM))
            .flex()
            .flex_col()
            .gap(px(2.0));

        let mut shown = 0usize;
        for (hi, chat) in source.iter().enumerate() {
            let id = field(chat, "id").to_owned();
            let spec = chat["specId"].as_str().map(str::to_owned);
            let raw_title = field(chat, "title").to_owned();
            let mut chat_title = raw_title.clone();
            if spec.is_some() && !chat_title.starts_with("Spec · ") {
                chat_title = format!("Spec · {chat_title}");
            }
            let display_title = if chat_title.is_empty() {
                crate::i18n::t("agent-untitled-chat")
            } else {
                chat_title.clone()
            };
            if !q.is_empty()
                && !format!("{display_title} {id}").to_lowercase().contains(&q)
            {
                continue;
            }
            shown += 1;
            let tip_title = display_title.clone();
            let click_title = chat_title;
            let rename_id = id.clone();
            let rename_title = raw_title;
            let delete_id = id.clone();
            let selected = active_chat_id == Some(id.as_str());
            let is_spec = spec.is_some();

            list = list.child(
                div()
                    .id(("drawer-chat", hi))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(2.0))
                    .pl(px(space::SM))
                    .pr(px(space::XS))
                    .py(px(5.0))
                    .rounded(px(radius::MD))
                    .cursor_pointer()
                    .tooltip(tree::tooltip(tip_title))
                    .bg(if selected {
                        Theme::bg_selected()
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        // Keep drawer open; switch active chat tab & load its branch graph
                        s.select_relation(Some(id.clone()), String::new());
                        if let Some(sid) = &spec {
                            let record = s
                                .specs
                                .entries()
                                .iter()
                                .find(|v| field(v, "id") == sid)
                                .cloned();
                            if let Some(record) = record
                                && s.health.as_ref().is_some_and(|h| !h.read_only)
                            {
                                s.open_link(
                                    s.specs.workspace(),
                                    record,
                                    Some(("resume", id.clone())),
                                    cx,
                                );
                            } else {
                                s.agent.notice =
                                    "未找到可用的 Spec，请检查工作区及只读状态".into();
                            }
                            cx.notify();
                            return;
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
                            .text_size(px(text_size::BODY))
                            .line_height(px(18.))
                            .font_weight(if selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if selected {
                                Theme::text_primary()
                            } else {
                                Theme::text_secondary()
                            })
                            .child(SharedString::from(display_title)),
                    )
                    .when(!is_spec, |row| {
                        row.child(
                            div()
                                .id(("drawer-chat-rename", hi))
                                .flex_none()
                                .w(px(18.0))
                                .h(px(18.0))
                                .rounded(px(radius::SM))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(Theme::text_muted())
                                .hover(|s| {
                                    s.bg(Theme::bg_card()).text_color(Theme::text_primary())
                                })
                                .tooltip(tree::tooltip("重命名"))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.session_title.update(cx, |input, cx| {
                                        input.set(rename_title.clone(), cx);
                                    });
                                    s.agent.management.confirm_delete_id = None;
                                    s.agent.management.edit_id = Some(rename_id.clone());
                                    cx.notify();
                                }))
                                .child(icon(Icon::Edit)),
                        )
                    })
                    .child(
                        div()
                            .id(("drawer-chat-del", hi))
                            .flex_none()
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(radius::SM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(Theme::text_muted())
                            .hover(|s| {
                                s.bg(Theme::bg_card()).text_color(Theme::accent_red())
                            })
                            .tooltip(tree::tooltip(crate::tr!("icon-delete-chat")))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                s.agent.management.edit_id = None;
                                s.agent.management.confirm_delete_id = Some(delete_id.clone());
                                cx.notify();
                            }))
                            .child(icon(Icon::Delete)),
                    ),
            );
        }

        if shown == 0 {
            list = list.child(
                div()
                    .p(px(space::SM))
                    .text_size(px(text_size::BODY))
                    .text_color(Theme::text_muted())
                    .child(if q.is_empty() {
                        crate::i18n::t("agent-no-history")
                    } else {
                        "无匹配会话".into()
                    }),
            );
        }
        left = left.child(list);

        let mut drawer = div()
            .id("agent-history-drawer")
            .h_full()
            .max_w_full()
            .flex()
            .flex_row()
            .bg(Theme::bg_popover())
            .border_r_1()
            .border_color(Theme::border_strong())
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(left);

        // --- Right column: Bottom-up proportional Git branch graph for selected session ---
        if show_graph {
            drawer = drawer.child(self.render_branch_column(cx));
        }

        drawer
    }

    fn render_branch_column(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let m = &self.agent.management;
        let mut col = div()
            .id("agent-history-branch-col")
            .w(px(176.0))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .bg(Theme::bg_panel())
            .border_l_1()
            .border_color(Theme::border());

        let Some(chat) = m.chat() else {
            return col.child(
                div()
                    .p(px(space::MD))
                    .text_size(px(text_size::BODY))
                    .text_color(Theme::text_muted())
                    .child(if m.loading {
                        "加载分支…"
                    } else {
                        "暂无分支信息"
                    }),
            );
        };

        let id = field(chat, "id").to_string();
        let total = number(chat, "messageCount");
        let children = rows(chat, "children");
        let segments = rows(chat, "segments");
        let busy = children.iter().any(|c| c["running"] == "busy") || chat["syncing"].is_string();

        // Header: main trunk summary + refresh
        col = col.child(
            div()
                .flex_none()
                .px(px(space::SM))
                .py(px(space::SM))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::XS))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family("Consolas")
                        .text_size(px(text_size::BODY))
                        .line_height(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child(format!("main · {total}条")),
                )
                .child(
                    div()
                        .id("branch-col-refresh")
                        .flex_none()
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(radius::SM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(Theme::text_muted())
                        .when(m.loading, |d| d.opacity(0.45))
                        .when(!m.loading, |d| {
                            d.cursor_pointer()
                                .hover(|s| {
                                    s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                                })
                        })
                        .tooltip(tree::tooltip(crate::tr!("common-refresh")))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if !s.agent.management.loading {
                                s.refresh_management();
                                cx.notify();
                            }
                        }))
                        .child(icon(if m.loading {
                            Icon::Loading
                        } else {
                            Icon::Refresh
                        })),
                ),
        );

        // Stable lane order
        let mut branch_agents: Vec<String> = Vec::new();
        for seg in segments {
            let aid = field(seg, "agentId");
            if !aid.is_empty() && !branch_agents.iter().any(|a| a == aid) {
                branch_agents.push(aid.to_owned());
            }
        }
        for c in children {
            let aid = field(c, "agentId");
            if !aid.is_empty() && !branch_agents.iter().any(|a| a == aid) {
                branch_agents.push(aid.to_owned());
            }
        }

        const LANE_W: f32 = 12.0;
        let graph_w = LANE_W * (1 + branch_agents.len()) as f32;

        // Bottom-up Git branch graph (newest stage at top, earliest stage 1..k at bottom)
        let mut scroll_body = div()
            .id("branch-graph-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(space::XS))
            .pb(px(space::SM))
            .flex()
            .flex_col()
            .justify_end();

        if !segments.is_empty() {
            // Display order is reversed (top = newest, bottom = earliest)
            let rev_segs: Vec<&Value> = segments.iter().rev().collect();
            let seg_len = rev_segs.len();
            let mut lane_spans: Vec<Option<(usize, usize)>> = vec![None; branch_agents.len()];
            for (row_idx, seg) in rev_segs.iter().enumerate() {
                if let Some(lane_idx) = branch_agents
                    .iter()
                    .position(|a| a == field(seg, "agentId"))
                {
                    lane_spans[lane_idx] = Some(match lane_spans[lane_idx] {
                        Some((first, _)) => (first, row_idx),
                        None => (row_idx, row_idx),
                    });
                }
            }

            let mut rows_box = div().flex().flex_col().min_w_0();
            let total_f = total.max(1) as f32;
            for (row_idx, seg) in rev_segs.iter().enumerate() {
                let agent = field(seg, "agentId").to_owned();
                let lane_idx = branch_agents
                    .iter()
                    .position(|a| a == &agent)
                    .unwrap_or(0);
                let color = lane_color(lane_idx);
                let selected = m.focus == agent;
                let from = number(seg, "from");
                let to = number(seg, "to");
                let count = to.saturating_sub(from) + 1;
                let row_h = ((count as f32 / total_f) * 168.0).clamp(34.0, 108.0);
                let start_y = 5.0_f32;
                let end_y = (row_h - 5.0).max(start_y + 8.0);
                let mid_y = row_h * 0.5;

                let mut rails = div().relative().w(px(graph_w)).h(px(row_h)).flex_none();
                let trunk_center_x = LANE_W * 0.5;
                let active_center_x = LANE_W * (1 + lane_idx) as f32 + LANE_W * 0.5;

                // Main trunk vertical line
                let mut trunk = div()
                    .absolute()
                    .left(px(trunk_center_x - 1.0))
                    .w(px(2.))
                    .bg(Theme::text_muted())
                    .opacity(0.45);
                if seg_len == 1 {
                    trunk = trunk.top(px(start_y)).h(px(end_y - start_y));
                } else if row_idx == 0 {
                    trunk = trunk.top(px(start_y)).bottom_0();
                } else if row_idx + 1 == seg_len {
                    trunk = trunk.top_0().h(px(end_y));
                } else {
                    trunk = trunk.top_0().bottom_0();
                }
                rails = rails.child(trunk);

                // Continuity lines for other branches spanning across this row
                for (b_idx, span) in lane_spans.iter().enumerate() {
                    if b_idx == lane_idx {
                        continue;
                    }
                    let Some((first, last)) = *span else {
                        continue;
                    };
                    if row_idx <= first || row_idx >= last {
                        continue;
                    }
                    let bx = LANE_W * (1 + b_idx) as f32 + LANE_W * 0.5 - 1.0;
                    rails = rails.child(
                        div()
                            .absolute()
                            .left(px(bx))
                            .top_0()
                            .bottom_0()
                            .w(px(2.))
                            .bg(lane_color(b_idx))
                            .opacity(0.35),
                    );
                }

                // Active branch span bar + top/bottom connectors to main trunk
                rails = rails
                    .child(
                        div()
                            .absolute()
                            .left(px(trunk_center_x))
                            .top(px(start_y - 1.0))
                            .w(px(active_center_x - trunk_center_x))
                            .h(px(2.))
                            .bg(color)
                            .opacity(0.75),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(trunk_center_x))
                            .top(px(end_y - 1.0))
                            .w(px(active_center_x - trunk_center_x))
                            .h(px(2.))
                            .bg(color)
                            .opacity(0.75),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(active_center_x - 2.0))
                            .top(px(start_y))
                            .w(px(4.))
                            .h(px(end_y - start_y))
                            .rounded(px(2.))
                            .bg(color),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(active_center_x - 3.5))
                            .top(px(mid_y - 3.5))
                            .w(px(7.))
                            .h(px(7.))
                            .rounded(px(3.5))
                            .bg(color),
                    );

                let key = agent.clone();
                rows_box = rows_box.child(
                    div()
                        .id(("drawer-seg", row_idx))
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .h(px(row_h))
                        .min_w_0()
                        .pr(px(space::XS))
                        .rounded(px(radius::MD))
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            gpui::rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .active(|s| s.opacity(0.75))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.agent.management.focus =
                                if selected { String::new() } else { key.clone() };
                            cx.notify();
                        }))
                        .child(rails)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(text_size::BODY))
                                        .line_height(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(color)
                                        .child(m.name(&agent)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .truncate()
                                        .font_family("Consolas")
                                        .text_size(px(11.0))
                                        .line_height(px(15.))
                                        .text_color(Theme::text_muted())
                                        .child(format!("{from}–{to} ({count})")),
                                ),
                        ),
                );
            }
            scroll_body = scroll_body.child(rows_box);
        } else if children.is_empty() {
            scroll_body = scroll_body.child(
                div()
                    .p(px(space::SM))
                    .text_size(px(text_size::BODY))
                    .text_color(Theme::text_muted())
                    .child("暂无子会话分支"),
            );
        } else {
            // Fallback bottom-up list of bound children when segments are empty
            let mut rows_box = div().flex().flex_col().min_w_0();
            let rev_children: Vec<&Value> = children.iter().rev().collect();
            let c_len = rev_children.len();
            let node_y = 14.0_f32;
            for (i, c) in rev_children.iter().enumerate() {
                let agent = field(c, "agentId").to_owned();
                let lane_idx = branch_agents.iter().position(|a| a == &agent).unwrap_or(i);
                let color = lane_color(lane_idx);
                let selected = m.focus == agent;
                let synced = number(c, "synced").min(total);
                let mut rails = div().relative().w(px(graph_w)).h(px(28.)).flex_none();
                let trunk_center_x = LANE_W * 0.5;
                let active_center_x = LANE_W * (1 + lane_idx) as f32 + LANE_W * 0.5;
                if c_len > 1 {
                    let mut trunk = div()
                        .absolute()
                        .left(px(trunk_center_x - 1.0))
                        .w(px(2.))
                        .bg(Theme::text_muted())
                        .opacity(0.45);
                    if i == 0 {
                        trunk = trunk.top(px(node_y)).bottom_0();
                    } else if i + 1 == c_len {
                        trunk = trunk.top_0().h(px(node_y));
                    } else {
                        trunk = trunk.top_0().bottom_0();
                    }
                    rails = rails.child(trunk);
                }
                rails = rails
                    .child(
                        div()
                            .absolute()
                            .left(px(trunk_center_x))
                            .top(px(node_y - 1.0))
                            .w(px(active_center_x - trunk_center_x))
                            .h(px(2.))
                            .bg(color)
                            .opacity(0.75),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(active_center_x - 3.5))
                            .top(px(node_y - 3.5))
                            .w(px(7.))
                            .h(px(7.))
                            .rounded(px(3.5))
                            .bg(color),
                    );
                let key = agent.clone();
                rows_box = rows_box.child(
                    div()
                        .id(("drawer-child-fb", i))
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .h(px(28.))
                        .min_w_0()
                        .pr(px(space::XS))
                        .rounded(px(radius::MD))
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            gpui::rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.agent.management.focus =
                                if selected { String::new() } else { key.clone() };
                            cx.notify();
                        }))
                        .child(rails)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(text_size::BODY))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .child(m.name(&agent)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family("Consolas")
                                .text_size(px(11.0))
                                .text_color(Theme::text_muted())
                                .child(format!("{synced}/{total}")),
                        ),
                );
            }
            scroll_body = scroll_body.child(rows_box);
        }

        col = col.child(scroll_body);

        // Compact selected child session action footer
        if let Some(c) = children.iter().find(|c| field(c, "agentId") == m.focus) {
            let agent = field(c, "agentId").to_owned();
            let native = field(c, "nativeId").to_owned();
            let (brief, brief_color) = child_status_brief(chat, c);
            let mut actions = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::XS));

            if let Some(cfg) = m.agent(&agent).filter(|v| v["enabled"] == true) {
                if !busy && chat["specId"].is_null() {
                    let a = agent.clone();
                    actions = actions.child(drawer_btn(
                        "drawer-continue-child",
                        "切换继续",
                        DrawerBtnKind::Soft,
                        false,
                        cx,
                        move |s, cx| s.continue_chat(Some(a.clone()), cx),
                    ));
                    if cfg["cli"] == true
                        && c["rebuild"] != true
                        && self.health.as_ref().is_some_and(|h| !h.read_only)
                    {
                        let path = format!("chats/{}/cli/{}", encode(&id), encode(&agent));
                        actions = actions.child(drawer_btn(
                            "drawer-open-cli",
                            "CLI",
                            DrawerBtnKind::Secondary,
                            m.mutating,
                            cx,
                            move |s, _| {
                                s.management_request("cli", "POST", path.clone(), json!({}))
                            },
                        ));
                    }
                }
            }
            if !native.is_empty() {
                let text = native.clone();
                actions = actions.child(drawer_btn(
                    "drawer-copy-child",
                    "复制 ID",
                    DrawerBtnKind::Secondary,
                    false,
                    cx,
                    move |s, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                        s.agent.management.notice = "已复制原生会话 ID".into();
                    },
                ));
            }

            col = col.child(
                div()
                    .flex_none()
                    .p(px(space::SM))
                    .border_t_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_popover())
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(space::XS))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(text_size::BODY))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(m.name(&agent)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .font_family("Consolas")
                                    .text_size(px(11.0))
                                    .text_color(brief_color)
                                    .child(brief),
                            ),
                    )
                    .child(actions),
            );
        }

        col
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_navigation_never_switches_a_different_or_busy_tab() {
        let mut agent = Agent::default();
        agent.agent = "alpha".into();
        agent.chat_id = Some("chat".into());
        agent.management.pending = Some(("other".into(), "beta".into()));
        agent.apply_managed_choice();
        assert_eq!(agent.agent, "alpha");
        agent.busy = true;
        agent.management.pending = Some(("chat".into(), "beta".into()));
        agent.apply_managed_choice();
        assert_eq!(agent.agent, "alpha");
        agent.busy = false;
        agent.management.pending = Some(("chat".into(), "beta".into()));
        agent.apply_managed_choice();
        assert_eq!(agent.agent, "beta");
    }
}
