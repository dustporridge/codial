use super::*;
use crate::api::encode_path_segment as encode;
use crate::foundation::theme::{radius, space, text_size};
use crate::ui::components::{ButtonContent, Icon, icon, labeled};
use gpui::{Bounds, PathBuilder, canvas, fill, point, size};

#[derive(Default)]
pub(super) struct Management {
    data: Value,
    selected: Option<String>,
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

fn with_alpha(mut c: gpui::Rgba, a: f32) -> gpui::Rgba {
    c.a = a;
    c
}

/// Evaluate a cubic Bezier curve at `t` in [0, 1].
fn cubic_point(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    (
        uuu * p0.0 + 3.0 * uu * t * p1.0 + 3.0 * u * tt * p2.0 + ttt * p3.0,
        uuu * p0.1 + 3.0 * uu * t * p1.1 + 3.0 * u * tt * p2.1 + ttt * p3.1,
    )
}

/// Append a smooth S-curve from `(x0, y0)` to `(x1, y1)` with vertical tangents at both ends.
fn push_s_curve(
    pts: &mut Vec<(f32, f32)>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    steps: usize,
) {
    let mid_y = (y0 + y1) * 0.5;
    let p0 = (x0, y0);
    let p1 = (x0, mid_y);
    let p2 = (x1, mid_y);
    let p3 = (x1, y1);
    for s in 1..=steps {
        let t = s as f32 / steps as f32;
        pts.push(cubic_point(p0, p1, p2, p3, t));
    }
}

/// Build the full bottom-to-top branch polyline for one stage:
/// forks smoothly out from `trunk_x` at `y_bottom`, runs vertically along `lane_x`,
/// and merges smoothly back into `trunk_x` at `y_top`.
fn build_branch_arc(
    trunk_x: f32,
    lane_x: f32,
    y_top: f32,
    y_bottom: f32,
) -> Vec<(f32, f32)> {
    let span = (y_bottom - y_top).max(4.0);
    let curve_h = (span * 0.32).clamp(3.0, 8.0);
    let y_bot_bend = y_bottom - curve_h;
    let y_top_bend = y_top + curve_h;

    let mut pts = Vec::with_capacity(24);
    pts.push((trunk_x, y_bottom));
    push_s_curve(&mut pts, trunk_x, y_bottom, lane_x, y_bot_bend, 8);
    if y_bot_bend > y_top_bend + 0.5 {
        pts.push((lane_x, y_top_bend));
    }
    push_s_curve(&mut pts, lane_x, y_top_bend, trunk_x, y_top, 8);
    pts
}

/// Allocate normalized vertical fractions summing to 1.0.
/// Preserves exact `count_i / sum` ratios for normal stages while guaranteeing
/// tiny stages (e.g. 2 vs 169) remain visibly clickable at `min_frac`.
fn allocate_fractions(counts: &[u64], min_frac: f32) -> Vec<f32> {
    let n = counts.len();
    if n == 0 {
        return vec![];
    }
    let total: u64 = counts.iter().sum();
    if total == 0 {
        return vec![1.0 / n as f32; n];
    }
    let floor = min_frac.min(1.0 / n as f32);
    let mut pinned = vec![false; n];
    let mut out = vec![0.0_f32; n];

    loop {
        let pinned_count = pinned.iter().filter(|&&p| p).count();
        let rem_frac = (1.0 - pinned_count as f32 * floor).max(0.0);
        let rem_total: u64 = counts
            .iter()
            .enumerate()
            .filter(|&(i, _)| !pinned[i])
            .map(|(_, &c)| c)
            .sum();
        if rem_total == 0 {
            for i in 0..n {
                out[i] = if pinned[i] { floor } else { 0.0 };
            }
            break;
        }
        let mut newly_pinned = false;
        for i in 0..n {
            if pinned[i] {
                out[i] = floor;
            } else {
                let f = rem_frac * (counts[i] as f32 / rem_total as f32);
                if f < floor {
                    pinned[i] = true;
                    out[i] = floor;
                    newly_pinned = true;
                } else {
                    out[i] = f;
                }
            }
        }
        if !newly_pinned {
            break;
        }
    }
    out
}

#[derive(Clone)]
struct StageNode {
    tooltip_text: String,
    lane_idx: usize,
    color: gpui::Rgba,
    frac_top: f32,
    frac_bottom: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrawerBtnKind {
    Primary,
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

    pub(super) fn select_relation(&mut self, id: Option<String>, _focus: String) {
        let m = &mut self.agent.management;
        if m.mutating {
            return;
        }
        m.selected = id;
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
        } else if let Some(id) = action.strip_prefix("delete:") {
            if m.selected.as_deref() == Some(id) {
                m.selected = None;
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

    /// Two-column History Drawer:
    /// Left: searchable session history list (with inline rename & delete confirm).
    /// Right: pure bottom-up GPU Bezier Git branch tree for the selected session.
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
                        // Keep drawer open; switch active chat tab & refresh branch tree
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

        if show_graph {
            drawer = drawer.child(self.render_branch_column(cx));
        }

        drawer
    }

    fn render_branch_column(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let m = &self.agent.management;

        let Some(chat) = m.chat() else {
            return div()
                .id("agent-history-branch-col")
                .w(px(64.0))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .flex_none()
                .bg(Theme::bg_panel())
                .border_l_1()
                .border_color(Theme::border())
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child(if m.loading { "…" } else { "—" }),
                );
        };

        let total = number(chat, "messageCount");
        let children = rows(chat, "children");
        let segments = rows(chat, "segments");

        // Build stable branch lane order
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

        let trunk_x = 14.0_f32;
        let lane_step = 13.0_f32;
        let max_lanes = branch_agents.len().max(1);
        let col_w = (trunk_x + (max_lanes as f32) * lane_step + 18.0).clamp(56.0, 96.0);

        // Build bottom-up stage nodes (top = newest, bottom = earliest) with normalized [0..1] fractions
        // so the entire tree always fits cleanly inside the visible panel height without overflowing.
        const MIN_STAGE_FRAC: f32 = 0.055;
        let mut nodes: Vec<StageNode> = Vec::new();
        let mut cursor_f = 0.0_f32;

        if !segments.is_empty() {
            let rev_segs: Vec<&Value> = segments.iter().rev().collect();
            let counts: Vec<u64> = rev_segs
                .iter()
                .map(|s| number(s, "to").saturating_sub(number(s, "from")) + 1)
                .collect();
            let fracs = allocate_fractions(&counts, MIN_STAGE_FRAC);
            for ((seg, &count), frac) in rev_segs.iter().zip(&counts).zip(fracs) {
                let aid = field(seg, "agentId");
                let lane_idx = branch_agents.iter().position(|a| a == aid).unwrap_or(0);
                let from = number(seg, "from");
                let to = number(seg, "to");
                nodes.push(StageNode {
                    tooltip_text: format!("{} · {from}–{to} ({count} 条)", m.name(aid)),
                    lane_idx,
                    color: lane_color(lane_idx),
                    frac_top: cursor_f,
                    frac_bottom: (cursor_f + frac).min(1.0),
                });
                cursor_f += frac;
            }
        } else if !children.is_empty() {
            let rev_children: Vec<&Value> = children.iter().rev().collect();
            let counts: Vec<u64> = rev_children
                .iter()
                .map(|c| number(c, "synced").max(1))
                .collect();
            let fracs = allocate_fractions(&counts, MIN_STAGE_FRAC);
            for (c, frac) in rev_children.iter().zip(fracs) {
                let aid = field(c, "agentId");
                let lane_idx = branch_agents.iter().position(|a| a == aid).unwrap_or(0);
                let synced = number(c, "synced").min(total);
                nodes.push(StageNode {
                    tooltip_text: format!("{} · {synced}/{total} 条", m.name(aid)),
                    lane_idx,
                    color: lane_color(lane_idx),
                    frac_top: cursor_f,
                    frac_bottom: (cursor_f + frac).min(1.0),
                });
                cursor_f += frac;
            }
        }

        let col = div()
            .id("agent-history-branch-col")
            .w(px(col_w))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .bg(Theme::bg_panel())
            .border_l_1()
            .border_color(Theme::border())
            .child(
                div()
                    .flex_none()
                    .px(px(space::XS))
                    .py(px(space::SM))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("branch-col-total")
                            .min_w_0()
                            .truncate()
                            .pl(px(4.))
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .line_height(px(16.))
                            .text_color(Theme::text_muted())
                            .tooltip(tree::tooltip(format!("主会话 · 共 {total} 条消息")))
                            .child(format!("{total}")),
                    )
                    .child(
                        div()
                            .id("branch-col-refresh")
                            .flex_none()
                            .w(px(18.0))
                            .h(px(18.0))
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

        if nodes.is_empty() {
            return col.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .child("—"),
            );
        }

        // Continuation spans (in normalized [0..1] coordinates) for lanes appearing in multiple stages
        let mut lane_spans: Vec<Option<(f32, f32)>> = vec![None; max_lanes];
        for node in &nodes {
            let mid_f = (node.frac_top + node.frac_bottom) * 0.5;
            lane_spans[node.lane_idx] = Some(match lane_spans[node.lane_idx] {
                Some((min_f, _)) => (min_f, mid_f),
                None => (mid_f, mid_f),
            });
        }

        // Thin, crisp GPU vector canvas dynamically fitted to the actual container height
        let paint_nodes = nodes.clone();
        let paint_spans = lane_spans.clone();
        let panel_bg = Theme::bg_panel();
        let trunk_color = with_alpha(Theme::text_muted(), 0.42);
        let trunk_dot = with_alpha(Theme::text_secondary(), 0.8);

        let vector_layer = canvas(
            move |_, _, _| (),
            move |bounds, _, window, _| {
                let avail_h = f32::from(bounds.size.height).max(24.0);
                let pos = |x: f32, y: f32| {
                    point(bounds.origin.x + px(x), bounds.origin.y + px(y))
                };
                let paint_circle = |cx: f32, cy: f32, r: f32, color: gpui::Rgba, w: &mut gpui::Window| {
                    w.paint_quad(
                        fill(
                            Bounds::new(
                                point(bounds.origin.x + px(cx - r), bounds.origin.y + px(cy - r)),
                                size(px(r * 2.0), px(r * 2.0)),
                            ),
                            color,
                        )
                        .corner_radii(px(r)),
                    );
                };

                let y_first = paint_nodes
                    .first()
                    .map(|n| n.frac_top * avail_h)
                    .unwrap_or(0.0);
                let y_last = paint_nodes
                    .last()
                    .map(|n| n.frac_bottom * avail_h)
                    .unwrap_or(avail_h);

                // 1. Thin main trunk line
                let mut trunk_path = PathBuilder::stroke(px(1.2));
                trunk_path.move_to(pos(trunk_x, y_first));
                trunk_path.line_to(pos(trunk_x, y_last));
                if let Ok(shape) = trunk_path.build() {
                    window.paint_path(shape, trunk_color);
                }

                // 2. Subtle continuation lines for recurring branches
                for (lane_idx, span) in paint_spans.iter().enumerate() {
                    let Some((min_f, max_f)) = *span else {
                        continue;
                    };
                    if max_f - min_f < 1e-4 {
                        continue;
                    }
                    let lx = trunk_x + (1 + lane_idx) as f32 * lane_step;
                    let mut cont = PathBuilder::stroke(px(1.0));
                    cont.move_to(pos(lx, min_f * avail_h));
                    cont.line_to(pos(lx, max_f * avail_h));
                    if let Ok(shape) = cont.build() {
                        window.paint_path(shape, with_alpha(lane_color(lane_idx), 0.18));
                    }
                }

                // 3. Crisp thin S-curve branch arcs
                for node in &paint_nodes {
                    let lx = trunk_x + (1 + node.lane_idx) as f32 * lane_step;
                    let y_top = node.frac_top * avail_h;
                    let y_bottom = node.frac_bottom * avail_h;
                    let pts = build_branch_arc(trunk_x, lx, y_top, y_bottom);
                    if pts.len() < 2 {
                        continue;
                    }
                    let mut curve = PathBuilder::stroke(px(1.5));
                    curve.move_to(pos(pts[0].0, pts[0].1));
                    for &(x, y) in &pts[1..] {
                        curve.line_to(pos(x, y));
                    }
                    if let Ok(shape) = curve.build() {
                        window.paint_path(shape, node.color);
                    }
                }

                // 4. Minimal trunk junction dots
                paint_circle(trunk_x, y_first, 2.0, trunk_dot, window);
                for node in &paint_nodes {
                    paint_circle(trunk_x, node.frac_bottom * avail_h, 1.8, trunk_dot, window);
                }

                // 5. Minimal hollow-ring nodes on each branch
                for node in &paint_nodes {
                    let lx = trunk_x + (1 + node.lane_idx) as f32 * lane_step;
                    let mid_y = (node.frac_top + node.frac_bottom) * 0.5 * avail_h;
                    paint_circle(lx, mid_y, 3.2, node.color, window);
                    paint_circle(lx, mid_y, 1.5, panel_bg, window);
                }
            },
        )
        .size_full();

        // Hover hit zones strictly aligned to the same [0..1] vertical fractions
        let mut hit_overlay = div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col();
        for (idx, node) in nodes.iter().enumerate() {
            let frac = (node.frac_bottom - node.frac_top).max(0.0);
            hit_overlay = hit_overlay.child(
                div()
                    .id(("branch-hit", idx))
                    .w_full()
                    .h(gpui::relative(frac))
                    .rounded(px(radius::SM))
                    .hover(|s| s.bg(Theme::bg_hover()).opacity(0.35))
                    .tooltip(tree::tooltip(node.tooltip_text.clone())),
            );
        }

        let tree_body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .py(px(space::MD))
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(vector_layer)
                    .child(hit_overlay),
            );

        col.child(tree_body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_arc_starts_and_ends_on_trunk_and_reaches_lane() {
        let pts = build_branch_arc(14.0, 27.0, 20.0, 100.0);
        assert!(pts.len() >= 16);
        let first = pts.first().unwrap();
        let last = pts.last().unwrap();
        assert!((first.0 - 14.0).abs() < 1e-4 && (first.1 - 100.0).abs() < 1e-4);
        assert!((last.0 - 14.0).abs() < 1e-4 && (last.1 - 20.0).abs() < 1e-4);
        let max_x = pts.iter().map(|p| p.0).fold(0.0_f32, f32::max);
        assert!((max_x - 27.0).abs() < 1e-3);
    }

    #[test]
    fn fractions_preserve_exact_ratios_and_keep_tiny_stages_visible() {
        // Normal ratios: 50 : 100 : 50 -> exact 1 : 2 : 1
        let balanced = allocate_fractions(&[50, 100, 50], 0.055);
        assert!((balanced[1] / balanced[0] - 2.0).abs() < 1e-4);
        assert!((balanced.iter().sum::<f32>() - 1.0).abs() < 1e-4);

        // Extreme ratios: 2 vs 169 -> tiny stage pinned at min_frac, total still exactly 1.0
        let skewed = allocate_fractions(&[2, 169], 0.055);
        assert!((skewed[0] - 0.055).abs() < 1e-4);
        assert!((skewed[1] - 0.945).abs() < 1e-4);
        assert!((skewed.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }
}
