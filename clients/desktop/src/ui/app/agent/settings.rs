use crate::foundation::theme::{radius, space, text_size};
use crate::ui::components::{ButtonContent, Icon, icon, labeled};
use super::*;
use gpui::Entity;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Section {
    #[default]
    Acp,
    Mcp,
    Skills,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Agent,
    Server,
    Skill,
}
#[derive(Clone)]
pub(super) struct LoginModal {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) reusable_auth: bool,
    pub(super) auth_mode: String,
    pub(super) submitting: bool,
}

#[derive(Default)]
pub(super) struct Settings {
    section: Section,
    pub(super) caps: Value,
    pub(super) discovery: Value,
    pub(super) tools: Value,
    probe: String,
    filter: usize,
    search: Option<Entity<Composer>>,
    form: Option<Form>,
    draft: Value,
    inputs: HashMap<&'static str, Entity<Composer>>,
    confirm: Option<(String, String, String)>,
    confirm_clear_data: bool,
    pub(super) login_modal: Option<LoginModal>,
    export: bool,
    locked: bool,
    launch: usize,
    pub(super) notice: String,
}
impl Settings {
    pub(super) fn show_registry(&mut self) {
        if self.form.is_none() {
            self.section = Section::Acp;
            self.confirm = None;
        }
    }
    pub(super) fn load(&mut self, v: &Value) {
        self.discovery = v["discover"].clone();
        if self.form.is_none() {
            self.caps = v["capabilities"].clone();
        }
    }
    pub(super) fn close(&mut self) {
        self.inputs.clear();
        self.draft = Value::Null;
        self.form = None;
        self.confirm = None;
    }
    pub(super) fn skills<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Value> {
        rows(&self.caps, "skills").iter().filter(move |m| {
            m["enabled"] == true
                && (rows(m, "agents").is_empty() || rows(m, "agents").iter().any(|a| a == id))
        })
    }
}
fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn stage_label(stage: &str) -> &'static str {
    match stage {
        "detect" => "检测环境",
        "download" => "下载中",
        "install" => "安装依赖",
        "verify" => "校验落盘",
        "uninstall" => "卸载中",
        "upgrade" => "升级中",
        "initialize" => "初始化",
        "authenticate" => "等待授权",
        "validate" => "验证会话",
        _ => "处理中",
    }
}

fn task_percent(task: &Value) -> u8 {
    if let Some(p) = task["percent"].as_u64() {
        return p.min(100) as u8;
    }
    let bytes = task["bytes"].as_u64().unwrap_or(0);
    if let Some(total) = task["total"].as_u64().filter(|&v| v > 0) {
        return (((bytes as f64 / total as f64) * 100.0).round() as u64).min(100) as u8;
    }
    match field(task, "stage") {
        "detect" => 8,
        "download" | "install" => 35,
        "verify" => 90,
        "uninstall" => 50,
        "uninstalled" | "installed" => 100,
        _ => 15,
    }
}

fn elapsed_label(task: &Value) -> Option<String> {
    let started = task["startedAt"].as_u64()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    let secs = now.saturating_sub(started) / 1000;
    if secs >= 60 {
        Some(format!("{}m{}s", secs / 60, secs % 60))
    } else {
        Some(format!("{secs}s"))
    }
}

fn compact_task_summary(task: &Value) -> String {
    let msg = field(task, "message");
    let bytes = task["bytes"].as_u64().unwrap_or(0);
    let total = task["total"].as_u64().filter(|&v| v > 0);
    if bytes > 0 || total.is_some() {
        let size_str = match total {
            Some(t) => format!("{} / {}", format_bytes(bytes), format_bytes(t)),
            None => format!("已下载 {}", format_bytes(bytes)),
        };
        if msg.is_empty() {
            size_str
        } else {
            format!("{msg} · {size_str}")
        }
    } else if msg.is_empty() {
        "正在执行…".to_string()
    } else {
        msg.to_string()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    /// Unique primary CTA per focal area (solid accent).
    Primary,
    /// Soft accent for repeated list-item actions & selected filters.
    Soft,
    /// Secondary action on panel background (`on_card = false`) or inside a card (`on_card = true`).
    Secondary { on_card: bool },
    /// Destructive action (uninstall / delete / logout): muted at rest, red on hover.
    GhostDanger,
}

fn card() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .p(px(space::MD))
        .gap(px(space::MD))
        .rounded(px(radius::LG))
        .bg(Theme::bg_card())
        .when(!Theme::dark(), |d| d.shadow_sm())
        .flex_none()
}
fn heading(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(text_size::TITLE))
        .line_height(px(18.))
        .text_color(Theme::text_primary())
        .truncate()
        .child(label.into())
}
fn muted_text(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(text_size::BODY))
        .line_height(px(18.))
        .text_color(Theme::text_muted())
        .child(label.into())
}
fn action_line() -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(space::SM))
        .flex_none()
}
fn settings_btn(
    id: impl Into<SharedString>,
    label: impl Into<ButtonContent>,
    kind: BtnKind,
    disabled: bool,
    cx: &mut Context<CodialApp>,
    action: impl Fn(&mut CodialApp, &mut Context<CodialApp>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (bg, fg, weight) = match kind {
        BtnKind::Primary => (Theme::accent_blue(), Theme::primary_fg(), FontWeight::MEDIUM),
        BtnKind::Soft => (Theme::bg_selected(), Theme::accent_blue(), FontWeight::MEDIUM),
        BtnKind::Secondary { on_card } => (
            if on_card {
                Theme::bg_panel()
            } else {
                Theme::bg_card()
            },
            Theme::text_secondary(),
            FontWeight::NORMAL,
        ),
        BtnKind::GhostDanger => (
            gpui::rgba(0x00000000),
            Theme::text_muted(),
            FontWeight::NORMAL,
        ),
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
        .line_height(px(18.))
        .font_weight(weight)
        .text_color(fg)
        .bg(bg)
        .when(disabled, |d| d.opacity(0.45).cursor_default())
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(move |s| match kind {
                    BtnKind::Primary => s.opacity(0.88),
                    BtnKind::Soft => s.bg(Theme::bg_hover()).text_color(Theme::accent_blue()),
                    BtnKind::Secondary { .. } => {
                        s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                    }
                    BtnKind::GhostDanger => {
                        s.bg(Theme::bg_hover()).text_color(Theme::accent_red())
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
fn skeleton_card() -> gpui::Div {
    div()
        .p(px(space::MD))
        .rounded(px(radius::LG))
        .bg(Theme::bg_card())
        .when(!Theme::dark(), |d| d.shadow_sm())
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    div()
                        .w(px(108.))
                        .h(px(14.))
                        .rounded(px(radius::SM))
                        .bg(Theme::bg_panel()),
                )
                .child(
                    div()
                        .w(px(48.))
                        .h(px(22.))
                        .rounded(px(radius::MD))
                        .bg(Theme::bg_panel()),
                ),
        )
        .child(
            div()
                .w(gpui::relative(0.72))
                .h(px(12.))
                .rounded(px(radius::SM))
                .bg(Theme::bg_panel()),
        )
}
fn inline_alert(
    text_msg: impl Into<SharedString>,
    color: gpui::Rgba,
    action_el: Option<gpui::AnyElement>,
) -> gpui::Div {
    div()
        .p(px(space::MD))
        .rounded(px(radius::LG))
        .bg(Theme::bg_card())
        .when(!Theme::dark(), |d| d.shadow_sm())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::MD))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(text_size::BODY))
                .line_height(px(18.))
                .text_color(color)
                .child(text_msg.into()),
        )
        .when_some(action_el, |d, el| d.child(el))
}
fn empty_state(
    message: impl Into<SharedString>,
    cta: Option<gpui::AnyElement>,
) -> gpui::Div {
    div()
        .w_full()
        .px(px(space::LG))
        .py(px(space::XXL))
        .rounded(px(radius::LG))
        .bg(Theme::bg_card())
        .when(!Theme::dark(), |d| d.shadow_sm())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::MD))
        .child(muted_text(message))
        .when_some(cta, |d, el| d.child(el))
}
fn export_config(root: Option<&str>, name: &str, launch: usize) -> String {
    let mut key = "codial".to_owned();
    let cmd = ["npx", "npx.cmd", "codial"][launch];
    let mut args = if launch == 2 {
        vec!["mcp".to_string()]
    } else {
        vec!["-y".into(), "@dustporridge/codial".into(), "mcp".into()]
    };
    if let Some(root) = root {
        let slug = name
            .to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let slug = slug.trim_matches('-');
        if !slug.is_empty() {
            key.push('-');
            key.push_str(slug);
        }
        args.extend(["--root".into(), root.replace('\\', "/")]);
    }
    serde_json::to_string_pretty(&json!({"mcpServers":{(key):{"command":cmd,"args":args}}}))
        .unwrap()
        + "\n"
}
impl CodialApp {
    pub(in crate::ui::app) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = false;
        self.layout.show_settings();
        if self.agent.settings.search.is_none() {
            let input = cx.new(|cx| Composer::field(String::new(), "搜索 Agent…", 38., cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            self.agent.settings.search = Some(input);
        }
        if self.connected && self.agent.settings.form.is_none() {
            self.agent_request(Request::Discover, "POST", "updates".into(), json!({"force":false}));
        }
    }
    pub(in crate::ui::app) fn render_settings(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let st = &a.settings;
        let readonly = self.health.as_ref().is_none_or(|h| h.read_only) || !self.connected;
        // Concentric segmented tabs: inner radius 6 + padding 4 = outer radius 10
        let mut seg = div()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .p(px(space::XS))
            .rounded(px(radius::XL))
            .bg(Theme::bg_panel_header())
            .w_full();
        for (title, section) in [
            ("ACP 接入", Section::Acp),
            ("MCP", Section::Mcp),
            ("Skills", Section::Skills),
        ] {
            let active = st.section == section;
            seg = seg.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "settings-tab-{title}"
                    ))))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(space::SM))
                    .py(px(space::XS))
                    .rounded(px(radius::MD))
                    .bg(if active {
                        Theme::bg_card()
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .when(active && !Theme::dark(), |d| d.shadow_sm())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    .active(|s| s.opacity(0.75))
                    .text_size(px(text_size::BODY))
                    .line_height(px(18.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        Theme::text_primary()
                    } else {
                        Theme::text_muted()
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.agent.loading && s.agent.settings.section != section {
                            if s.agent.settings.form.is_some() {
                                s.agent.settings.notice = "请先保存或取消当前编辑".into();
                                return;
                            }
                            s.agent.settings.confirm = None;
                            s.agent.settings.section = section;
                            s.agent.settings.notice.clear();
                            cx.notify();
                        }
                    }))
                    .child(title),
            );
        }
        let tabs = div()
            .flex_none()
            .w_full()
            .max_w(px(640.0))
            .mx_auto()
            .px(px(space::MD))
            .pt(px(space::MD))
            .pb(px(space::SM))
            .child(seg);
        let mut body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .w_full()
            .max_w(px(640.0))
            .mx_auto()
            .px(px(space::MD))
            .pt(px(space::SM))
            .pb(px(space::XL))
            .gap(px(space::LG));
        if !self.connected {
            body = body.child(
                card()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::SM))
                            .child(heading("未连接服务端"))
                            .child(muted_text("请启动本机服务端后加载设置。")),
                    )
                    .child(
                        action_line().child(settings_btn(
                            "retry",
                            "重新连接",
                            BtnKind::Primary,
                            false,
                            cx,
                            |s, _| s.trigger_refresh(),
                        )),
                    ),
            );
        } else if readonly {
            body = body.child(inline_alert(
                "只读服务 · 当前仅可查看设置",
                Theme::text_secondary(),
                None,
            ));
        }
        if !st.notice.is_empty() {
            body = body.child(inline_alert(
                st.notice.clone(),
                Theme::accent_amber(),
                Some(
                    div()
                        .id("settings-notice-close")
                        .p(px(space::XS))
                        .rounded(px(radius::SM))
                        .cursor_pointer()
                        .text_color(Theme::text_muted())
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .active(|s| s.opacity(0.75))
                        .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.agent.settings.notice.clear();
                            cx.notify();
                        }))
                        .child(icon(Icon::Close))
                        .into_any_element(),
                ),
            ));
        }
        if st.form.is_some() {
            body = body.child(self.edit_form(readonly, cx));
        } else if st.section == Section::Acp {
            body = body.child(self.registry(readonly, cx));
        } else {
            body = body.child(self.capabilities(readonly, cx));
        }
        column()
            .gap_0()
            .size_full()
            .bg(Theme::bg_panel())
            .text_size(px(text_size::BODY))
            .child(tabs)
            .child(
                div()
                    .id((
                        "settings-scroll",
                        st.section as usize + if st.form.is_some() { 10 } else { 0 },
                    ))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
    fn registry(&self, ro: bool, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let st = &a.settings;
        let mut body = div().flex().flex_col().min_w_0().gap(px(space::LG));
        let mut query = String::new();
        const SEARCH_H: f32 = 38.0;
        let mut search_row = div().flex().items_center().gap(px(space::XS));
        if let Some(input) = &st.search {
            query = input.read(cx).text.trim().to_lowercase();
            search_row = search_row.child(div().flex_1().min_w_0().child(input.clone()));
        }
        if !ro {
            search_row = search_row.child(
                div()
                    .id("custom-agent-icon")
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(SEARCH_H))
                    .h(px(SEARCH_H))
                    .rounded(px(radius::MD))
                    .bg(Theme::bg_card())
                    .when(a.loading, |d| d.opacity(0.45).cursor_default())
                    .when(!a.loading, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .active(|s| s.opacity(0.75))
                    })
                    .tooltip(crate::ui::tree_pane::tooltip("自定义 Agent"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        if !s.agent.loading {
                            s.edit(Form::Agent, json!({"enabled":true,"args":[]}), cx);
                            cx.notify();
                        }
                    }))
                    .child(icon(Icon::Add)),
            );
        }
        search_row = search_row.child(
            div()
                .id("refresh-all")
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .h(px(SEARCH_H))
                .when(a.loading, |d| d.px(px(space::SM)))
                .when(!a.loading, |d| d.w(px(SEARCH_H)))
                .rounded(px(radius::MD))
                .bg(Theme::bg_card())
                .text_size(px(text_size::BODY))
                .line_height(px(18.0))
                .text_color(Theme::text_secondary())
                .when(a.loading, |d| d.opacity(0.45).cursor_default())
                .when(!a.loading, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .active(|s| s.opacity(0.75))
                })
                .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-refresh")))
                .on_click(cx.listener(|s, _, _, cx| {
                    if s.agent.loading {
                        return;
                    }
                    s.agent_request(
                        Request::Discover,
                        "POST",
                        "updates".into(),
                        json!({"force":true}),
                    );
                    cx.notify();
                }))
                .child(if a.loading {
                    labeled(Icon::Loading, "刷新中…").into_any_element()
                } else {
                    icon(Icon::Refresh).into_any_element()
                }),
        );

        let mut ids = vec![];
        for item in rows(&a.catalog, "agents")
            .iter()
            .chain(rows(&st.discovery, "discovered"))
            .chain(rows(&a.catalog, "presets"))
        {
            let id = field(item, "id");
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let mut entries = vec![];
        for id in ids {
            let get = |data: &[Value]| {
                data.iter()
                    .find(|v| v["id"] == id)
                    .cloned()
                    .unwrap_or_default()
            };
            let cfg = get(rows(&a.catalog, "agents"));
            let info = get(rows(&st.discovery, "discovered"));
            let preset = get(rows(&a.catalog, "presets"));
            let name = [&cfg, &info, &preset]
                .iter()
                .find_map(|v| v["name"].as_str())
                .unwrap_or(id)
                .to_owned();
            let installed = !cfg.is_null() || info["status"] == "ready";
            if format!("{name} {id} {}", field(&info, "description"))
                .to_lowercase()
                .contains(&query)
            {
                entries.push((id.to_owned(), name, installed, cfg, info, preset));
            }
        }
        let total = entries.len();
        let count = entries.iter().filter(|e| e.2).count();
        let mut filters = div()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .flex_none();
        for (i, (title, n)) in [
            ("全部", total),
            ("已安装", count),
            ("未安装", total - count),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(settings_btn(
                title,
                format!("{title} {n}"),
                if st.filter == i {
                    BtnKind::Soft
                } else {
                    BtnKind::Secondary { on_card: false }
                },
                false,
                cx,
                move |s, _| s.agent.settings.filter = i,
            ));
        }
        let controls = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(space::SM))
            .child(search_row)
            .child(filters);
        body = body.child(controls);

        // Node.js runtime mode selector & managed runtime status card
        {
            let nr = &st.discovery["nodeRuntime"];
            let mode = field(nr, "mode");
            let is_managed = mode == "managed";
            let sys_avail = nr["systemAvailable"] == true;
            let sys_ver = field(nr, "systemVersion");
            let sys_ver_ok = nr["systemVersionOk"] == true;
            let sys_path = field(nr, "systemPath");
            let managed_installed = nr["managedInstalled"] == true;
            let managed_ver = {
                let v = field(nr, "managedVersion");
                if v.is_empty() { "v24.24.0" } else { v }
            };
            let managed_path = field(nr, "managedPath");
            let min_ver = {
                let v = field(nr, "minRecommendedVersion");
                if v.is_empty() { "v22.15.0" } else { v }
            };
            let node_task = a.tasks.get("__node__");
            let node_running = node_task.is_some_and(|t| {
                matches!(field(t, "status"), "running" | "saving" | "cancelling")
            });

            let mut node_card = div()
                .p(px(space::MD))
                .rounded(px(radius::LG))
                .bg(Theme::bg_card())
                .border_1()
                .border_color(Theme::border())
                .flex()
                .flex_col()
                .gap(px(space::SM));

            // Header row: title + mode switcher
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .text_size(px(text_size::BODY))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child("Node.js 运行环境"),
                        )
                        .child(muted_text("供 npm 类 Agent 与 UI-D 预览使用")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .child(settings_btn(
                            "node-mode-system",
                            "系统 Node",
                            if !is_managed {
                                BtnKind::Soft
                            } else {
                                BtnKind::Secondary { on_card: true }
                            },
                            ro || node_running,
                            cx,
                            |s, _| {
                                s.agent_request(
                                    Request::NodeMode,
                                    "PUT",
                                    "node-mode".into(),
                                    json!({"mode": "system"}),
                                );
                            },
                        ))
                        .child(settings_btn(
                            "node-mode-managed",
                            "Codial 自托管",
                            if is_managed {
                                BtnKind::Soft
                            } else {
                                BtnKind::Secondary { on_card: true }
                            },
                            ro || node_running,
                            cx,
                            |s, _| {
                                s.agent_request(
                                    Request::NodeMode,
                                    "PUT",
                                    "node-mode".into(),
                                    json!({"mode": "managed"}),
                                );
                            },
                        )),
                );
            node_card = node_card.child(header);

            // Detail / Action row
            if node_running {
                let t = node_task.unwrap();
                let pct = task_percent(t);
                let msg = field(t, "message");
                let seq = t["id"].as_u64();
                let mut row = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::SM))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(text_size::BODY))
                                    .text_color(Theme::text_secondary())
                                    .truncate()
                                    .child(format!("{msg} ({pct}%)")),
                            )
                            .child(
                                div()
                                    .h(px(4.0))
                                    .w_full()
                                    .rounded(px(2.0))
                                    .bg(Theme::bg_panel())
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative((pct as f32 / 100.0).clamp(0.03, 1.0)))
                                            .rounded(px(2.0))
                                            .bg(Theme::accent_blue()),
                                    ),
                            ),
                    );
                if let Some(seq) = seq {
                    row = row.child(settings_btn(
                        "cancel-node-task",
                        "取消",
                        BtnKind::Secondary { on_card: true },
                        false,
                        cx,
                        move |s, _| {
                            s.agent_request(
                                Request::StopTask,
                                "POST",
                                format!("tasks/{seq}/cancel"),
                                json!({}),
                            );
                        },
                    ));
                }
                node_card = node_card.child(row);
            } else if !is_managed {
                let (dot_color, status_text, show_switch) = if sys_avail && sys_ver_ok {
                    (
                        Theme::accent_green(),
                        format!(
                            "已检测到系统 Node.js {}{}",
                            sys_ver,
                            if sys_path.is_empty() {
                                String::new()
                            } else {
                                format!(" · {sys_path}")
                            }
                        ),
                        false,
                    )
                } else if sys_avail {
                    (
                        Theme::accent_amber(),
                        format!(
                            "系统 Node.js {} 版本偏低（建议 ≥ {}），部分 Agent 可能启动失败，建议升级或切换为「Codial 自托管」",
                            if sys_ver.is_empty() { "未知版本" } else { sys_ver },
                            min_ver
                        ),
                        true,
                    )
                } else {
                    (
                        Theme::accent_amber(),
                        format!(
                            "未检测到系统 Node.js，请自行安装（推荐 ≥ {min_ver}）后点刷新，或切换为「Codial 自托管」"
                        ),
                        true,
                    )
                };
                let mut row = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::SM))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(7.0)).h(px(7.0)).rounded(px(99.0)).bg(dot_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(text_size::BODY))
                                    .text_color(Theme::text_secondary())
                                    .child(status_text),
                            ),
                    );
                if show_switch && !ro {
                    row = row.child(settings_btn(
                        "quick-switch-managed-node",
                        "切换为自托管",
                        BtnKind::Soft,
                        false,
                        cx,
                        |s, _| {
                            s.agent_request(
                                Request::NodeMode,
                                "PUT",
                                "node-mode".into(),
                                json!({"mode": "managed"}),
                            );
                        },
                    ));
                }
                node_card = node_card.child(row);
            } else {
                let (dot_color, status_text) = if managed_installed {
                    (
                        Theme::accent_green(),
                        format!(
                            "托管 Node.js {} 已就绪{}",
                            managed_ver,
                            if managed_path.is_empty() {
                                String::new()
                            } else {
                                format!(" · {managed_path}")
                            }
                        ),
                    )
                } else {
                    (
                        Theme::accent_amber(),
                        format!(
                            "尚未下载托管 Node.js {managed_ver}（约 30 MB，仅存于 ~/.codial/runtime/，不修改系统环境）"
                        ),
                    )
                };
                let mut row = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::SM))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(7.0)).h(px(7.0)).rounded(px(99.0)).bg(dot_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(text_size::BODY))
                                    .text_color(Theme::text_secondary())
                                    .child(status_text),
                            ),
                    );
                if !ro {
                    if managed_installed {
                        let ver_owned = managed_ver.to_owned();
                        row = row.child(settings_btn(
                            "uninstall-managed-node",
                            "卸载",
                            BtnKind::Secondary { on_card: true },
                            false,
                            cx,
                            move |s, cx| {
                                s.agent.settings.confirm = Some((
                                    "node-uninstall".into(),
                                    "__node__".into(),
                                    ver_owned.clone(),
                                ));
                                cx.notify();
                            },
                        ));
                    } else {
                        row = row.child(settings_btn(
                            "download-managed-node",
                            (Icon::Download, format!("下载托管 Node ({managed_ver})")),
                            BtnKind::Soft,
                            false,
                            cx,
                            |s, _| {
                                s.start_task("__node__".into(), json!({"action": "install"}));
                            },
                        ));
                    }
                }
                node_card = node_card.child(row);
            }

            if let Some(t) = node_task {
                if field(t, "status") == "failed" && !field(t, "message").is_empty() {
                    node_card = node_card.child(
                        div()
                            .text_size(px(text_size::BODY))
                            .text_color(Theme::accent_red())
                            .child(format!("上次操作失败：{}", field(t, "message"))),
                    );
                }
            }

            body = body.child(node_card);
        }
        if let Some(err) = st.discovery["error"].as_str() {
            body = body.child(inline_alert(
                err.to_owned(),
                Theme::accent_red(),
                Some(
                    settings_btn(
                        "retry-discover",
                        "重试",
                        BtnKind::Secondary { on_card: true },
                        a.loading,
                        cx,
                        |s, _| {
                            s.agent_request(
                                Request::Discover,
                                "POST",
                                "updates".into(),
                                json!({"force":true}),
                            );
                        },
                    )
                    .into_any_element(),
                ),
            ));
        }

        // Loading skeleton state on initial fetch
        if a.loading && entries.is_empty() {
            let skeletons = div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(space::SM))
                .child(skeleton_card())
                .child(skeleton_card())
                .child(skeleton_card());
            return body.child(skeletons);
        }

        let mut cards = div().flex().flex_col().min_w_0().gap(px(space::SM));
        let mut shown = 0;
        for (id, name, installed, cfg, info, preset) in entries {
            if (st.filter == 1 && !installed) || (st.filter == 2 && installed) {
                continue;
            }
            shown += 1;
            let ver = info["activeVersion"]
                .as_str()
                .unwrap_or_else(|| if installed { "" } else { field(&info, "latestVersion") });
            let logged_in = installed
                && cfg["enabled"] != false
                && (cfg["authScope"] == "isolated" || info["authWarning"].is_null())
                && !cfg["lastVerified"].is_null();
            let has_auth_warning =
                installed && cfg["authScope"] != "isolated" && info["authWarning"].is_string();
            let status_label = if !installed {
                "未安装"
            } else if logged_in {
                "已登录"
            } else if has_auth_warning {
                "需重登"
            } else {
                "已安装"
            };

            let this_task = a.task_for(&id);
            let this_running = a.task_running_for(&id);

            // Row 1: Name (guaranteed visible) + status on left; compact actions on right
            let left_head = div()
                .flex_1()
                .min_w(px(72.0))
                .flex()
                .items_center()
                .gap(px(space::SM))
                .overflow_hidden()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(text_size::TITLE))
                        .line_height(px(18.))
                        .text_color(Theme::text_primary())
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(text_size::BODY))
                        .line_height(px(18.))
                        .whitespace_nowrap()
                        .text_color(if logged_in {
                            Theme::accent_green()
                        } else if has_auth_warning {
                            Theme::accent_amber()
                        } else {
                            Theme::text_muted()
                        })
                        .child(status_label),
                );

            let mut right_actions = div().flex_none().flex().items_center().gap(px(space::XS));
            if this_running && let Some(t) = this_task {
                let pct = task_percent(t);
                let stage = stage_label(field(t, "stage"));
                let mut badge = format!("{stage} {pct}%");
                if let Some(el) = elapsed_label(t) {
                    badge.push_str(&format!(" · {el}"));
                }
                right_actions = right_actions.child(
                    div()
                        .text_size(px(text_size::BODY))
                        .line_height(px(18.))
                        .font_family("Consolas")
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::accent_blue())
                        .whitespace_nowrap()
                        .child(SharedString::from(badge)),
                );
                if let Some(seq) = t["id"].as_u64() {
                    right_actions = right_actions.child(settings_btn(
                        format!("card-cancel-{id}-{seq}"),
                        "取消",
                        BtnKind::GhostDanger,
                        false,
                        cx,
                        move |s, _| {
                            s.agent_request(
                                Request::StopTask,
                                "POST",
                                format!("tasks/{seq}/cancel"),
                                json!({}),
                            );
                        },
                    ));
                }
            } else if !ro {
                if !installed && !preset.is_null() {
                    let key = id.clone();
                    let needs_node = info["source"] != "binary" && id != "antigravity";
                    right_actions = right_actions.child(settings_btn(
                        format!("install-{id}"),
                        (Icon::Download, "下载"),
                        BtnKind::Soft,
                        false,
                        cx,
                        move |s, cx| {
                            if s.agent.task_running_for(&key) {
                                return;
                            }
                            let nr = &s.agent.settings.discovery["nodeRuntime"];
                            if needs_node && nr["ready"] == false {
                                let mode = field(nr, "mode").to_owned();
                                s.agent.settings.confirm = Some((
                                    "node-missing".into(),
                                    key.clone(),
                                    if mode.is_empty() { "system".into() } else { mode },
                                ));
                                cx.notify();
                                return;
                            }
                            s.start_task(key.clone(), json!({"action":"install"}));
                        },
                    ));
                } else if installed {
                    if info["upgradeAvailable"] == true
                        && let Some(latest) =
                            info["latestVersion"].as_str().filter(|s| !s.is_empty())
                    {
                        let key = id.clone();
                        let legacy = info["managed"] != true;
                        right_actions = right_actions.child(settings_btn(
                            format!("upgrade-{id}"),
                            format!("更新至 v{}", latest.trim_start_matches('v')),
                            BtnKind::Secondary { on_card: true },
                            false,
                            cx,
                            move |s, _| {
                                if !s.agent.task_running_for(&key) {
                                    s.start_task(
                                        key.clone(),
                                        json!({"action":if legacy {"install"}else{"update"}}),
                                    );
                                }
                            },
                        ));
                    }
                    if logged_in {
                        let key = id.clone();
                        right_actions = right_actions.child(settings_btn(
                            format!("logout-{id}"),
                            "登出",
                            BtnKind::GhostDanger,
                            false,
                            cx,
                            move |s, _| {
                                if !s.agent.task_running_for(&key) {
                                    s.agent.settings.confirm_clear_data = false;
                                    s.agent.settings.confirm =
                                        Some(("logout".into(), key.clone(), String::new()));
                                }
                            },
                        ));
                    } else {
                        let key = id.clone();
                        let modal_name = name.clone();
                        let reusable = info["reusableAuthDetected"] == true;
                        let auth_mode = field(&info, "authMode").to_owned();
                        right_actions = right_actions.child(settings_btn(
                            format!("login-{id}"),
                            "登录",
                            BtnKind::Soft,
                            false,
                            cx,
                            move |s, cx| {
                                if !s.agent.task_running_for(&key) {
                                    s.agent.settings.login_modal = Some(LoginModal {
                                        id: key.clone(),
                                        name: modal_name.clone(),
                                        reusable_auth: reusable,
                                        auth_mode: auth_mode.clone(),
                                        submitting: false,
                                    });
                                    s.start_task(key.clone(), json!({"action":"list-auth-methods"}));
                                    cx.notify();
                                }
                            },
                        ));
                    }
                    let managed_ver = info["activeVersion"].as_str().map(str::to_owned);
                    if let Some(v) = managed_ver {
                        let key = id.clone();
                        right_actions = right_actions.child(settings_btn(
                            format!("uninstall-{id}"),
                            "卸载",
                            BtnKind::GhostDanger,
                            false,
                            cx,
                            move |s, _| {
                                if !s.agent.task_running_for(&key) {
                                    s.agent.settings.confirm_clear_data = false;
                                    s.agent.settings.confirm =
                                        Some(("uninstall".into(), key.clone(), v.clone()));
                                }
                            },
                        ));
                    } else if preset.is_null() && !cfg.is_null() {
                        let key = id.clone();
                        right_actions = right_actions.child(settings_btn(
                            format!("remove-{id}"),
                            "卸载",
                            BtnKind::GhostDanger,
                            false,
                            cx,
                            move |s, _| {
                                if !s.agent.task_running_for(&key) {
                                    s.agent.settings.confirm =
                                        Some(("remove".into(), key.clone(), String::new()));
                                }
                            },
                        ));
                    }
                }
            }

            let head = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(left_head)
                .child(right_actions);

            // Row 2: In-place progress bar + truncated detail during task, or version + truncated desc at rest
            let second_row = if this_running && let Some(t) = this_task {
                let pct = task_percent(t);
                let detail = compact_task_summary(t);
                let detail_tip = detail.clone();
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "agent-task-detail-{id}"
                    ))))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(space::XS))
                    .tooltip(crate::ui::tree_pane::tooltip(detail_tip))
                    .child(
                        div()
                            .w_full()
                            .h(px(4.0))
                            .rounded(px(radius::SM))
                            .bg(Theme::bg_panel())
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative((pct as f32 / 100.0).clamp(0.04, 1.0)))
                                    .bg(Theme::accent_blue()),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_size(px(text_size::BODY))
                            .line_height(px(16.0))
                            .text_color(Theme::text_secondary())
                            .child(SharedString::from(detail)),
                    )
            } else {
                let (line_text, line_color) = if let Some(t) = this_task
                    && field(t, "status") == "failed"
                    && !field(t, "message").is_empty()
                {
                    (
                        format!("上次操作失败：{}", field(t, "message")),
                        Theme::accent_red(),
                    )
                } else if has_auth_warning
                    && let Some(w) = info["authWarning"].as_str()
                {
                    (w.to_owned(), Theme::accent_amber())
                } else {
                    let desc = info["description"]
                        .as_str()
                        .or(cfg["command"].as_str())
                        .unwrap_or(field(&preset, "command"));
                    let full = if !ver.is_empty() {
                        let vtag = format!(
                            "{}v{}",
                            if installed { "" } else { "可安装 " },
                            ver.trim_start_matches('v')
                        );
                        if desc.is_empty() {
                            vtag
                        } else {
                            format!("{vtag} · {desc}")
                        }
                    } else {
                        desc.to_owned()
                    };
                    (full, Theme::text_muted())
                };
                let tip_text = line_text.clone();
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "agent-desc-{id}"
                    ))))
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .min_w_0()
                    .tooltip(crate::ui::tree_pane::tooltip(tip_text))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_size(px(text_size::BODY))
                            .line_height(px(18.0))
                            .text_color(line_color)
                            .child(SharedString::from(line_text)),
                    )
            };

            let row = div()
                .p(px(space::MD))
                .rounded(px(radius::LG))
                .bg(Theme::bg_card())
                .when(!Theme::dark(), |d| d.shadow_sm())
                .when(this_running, |d| {
                    d.border_1().border_color(Theme::border_active())
                })
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(head)
                .child(second_row);
            cards = cards.child(row);
        }
        if shown == 0 && !a.loading && self.connected {
            let has_filter = st.filter != 0 || !query.is_empty();
            body = body.child(empty_state(
                if has_filter {
                    "没有符合当前筛选条件的 Agent"
                } else {
                    "暂无可用 Agent"
                },
                has_filter.then(|| {
                    settings_btn(
                        "reset-agent-filter",
                        "重置筛选",
                        BtnKind::Primary,
                        false,
                        cx,
                        |s, cx| {
                            s.agent.settings.filter = 0;
                            if let Some(input) = &s.agent.settings.search {
                                input.update(cx, |v, cx| v.set(String::new(), cx));
                            }
                        },
                    )
                    .into_any_element()
                }),
            ));
        } else {
            body = body.child(cards);
        }
        body
    }

    pub(in crate::ui::app) fn render_settings_confirm_modal(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let (action, id, detail) = self.agent.settings.confirm.as_ref()?.clone();
        let readonly = self.health.as_ref().is_none_or(|h| h.read_only) || !self.connected;
        let is_logout = action == "logout";
        let is_uninstall = action == "uninstall";
        let is_node_missing = action == "node-missing";
        let clear_host = self.agent.settings.confirm_clear_data;

        let (title, desc, confirm_label) = match action.as_str() {
            "logout" => (
                format!("确认登出 {id}"),
                "登出将清除 Codial 中保存的认证状态，需重新登录后才可在对话中使用。".to_string(),
                "确认登出",
            ),
            "uninstall" => (
                format!("确认卸载 {id}"),
                format!("卸载托管版本 {detail}。默认保留登录、配置和会话。不会修改系统 CLI。"),
                "确认卸载",
            ),
            "remove" => (
                format!("确认移除 {id}"),
                "将从已配置 Agent 列表中移除此条目。".to_string(),
                "确认移除",
            ),
            "node-missing" if detail == "managed" => (
                "尚未下载 Codial 自托管 Node.js".to_string(),
                "当前已选择「Codial 自托管 Node」，请先下载托管 Node.js 运行环境（不修改系统环境），完成后即可下载安装该 Agent。".to_string(),
                "下载托管 Node",
            ),
            "node-missing" => (
                "未检测到系统 Node.js".to_string(),
                "下载该 Agent 需要 Node.js 运行环境。你可以切换为「Codial 自托管 Node」下载使用（不修改系统环境），或自行安装本机 Node.js（推荐 v22.15+）后点击刷新。".to_string(),
                "切换为自托管 Node",
            ),
            "node-uninstall" => (
                "确认卸载托管 Node.js".to_string(),
                format!("将删除 Codial 托管的 Node.js {detail}（~/.codial/runtime/node/），不影响本机系统环境。"),
                "确认卸载",
            ),
            _ => (
                format!("确认删除 {id}"),
                "删除后将无法恢复，请确认是否继续。".to_string(),
                "确认删除",
            ),
        };

        Some(
            div()
                .id("settings-confirm-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000066))
                .occlude()
                .on_click(cx.listener(|s, _, _, cx| {
                    s.agent.settings.confirm = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("settings-confirm-dialog")
                        .w(px(380.0))
                        .p(px(space::XL))
                        .rounded(px(radius::MODAL))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(space::LG))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(space::SM))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(text_size::TITLE))
                                        .line_height(px(18.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(title)),
                                )
                                .child(
                                    div()
                                        .id("confirm-close-x")
                                        .p(px(space::XS))
                                        .rounded(px(radius::SM))
                                        .cursor_pointer()
                                        .text_color(Theme::text_muted())
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .active(|s| s.opacity(0.75))
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.agent.settings.confirm = None;
                                            cx.notify();
                                        }))
                                        .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                                        .child(icon(Icon::Close)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(text_size::BODY))
                                .line_height(px(18.0))
                                .text_color(Theme::text_secondary())
                                .child(SharedString::from(desc)),
                        )
                        .when(is_logout || is_uninstall, |d| {
                            d.child(
                                div()
                                    .id("confirm-clear-host-cli")
                                    .flex()
                                    .items_center()
                                    .gap(px(space::SM))
                                    .px(px(space::MD))
                                    .py(px(space::SM))
                                    .rounded(px(radius::LG))
                                    .bg(Theme::bg_card())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .active(|s| s.opacity(0.75))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.agent.settings.confirm_clear_data =
                                            !s.agent.settings.confirm_clear_data;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(14.0))
                                            .h(px(14.0))
                                            .rounded(px(radius::SM))
                                            .border_1()
                                            .border_color(if clear_host {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::border_strong()
                                            })
                                            .bg(if clear_host {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::bg_panel()
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_color(Theme::primary_fg())
                                            .children(clear_host.then(|| icon(Icon::Check))),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(text_size::BODY))
                                            .line_height(px(18.0))
                                            .text_color(Theme::text_primary())
                                            .child(if is_uninstall {"清除该 Agent 的独立登录、配置及子会话绑定（保留主会话历史）"} else {"同时清理本机 CLI 登录（换号时勾选）"}),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(space::SM))
                                .pt(px(space::SM))
                                .child(
                                    div()
                                        .id("confirm-cancel-btn")
                                        .px(px(space::MD))
                                        .py(px(space::SM))
                                        .rounded(px(radius::MD))
                                        .bg(Theme::bg_card())
                                        .cursor_pointer()
                                        .text_size(px(text_size::BODY))
                                        .line_height(px(18.0))
                                        .text_color(Theme::text_secondary())
                                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                        .active(|s| s.opacity(0.75))
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.agent.settings.confirm = None;
                                            cx.notify();
                                        }))
                                        .child("取消"),
                                )
                                .when(!readonly, |d| {
                                    d.child(
                                        div()
                                            .id("confirm-ok-btn")
                                            .px(px(space::LG))
                                            .py(px(space::SM))
                                            .rounded(px(radius::MD))
                                            .bg(if is_node_missing {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::accent_red()
                                            })
                                            .cursor_pointer()
                                            .text_size(px(text_size::BODY))
                                            .line_height(px(18.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Theme::primary_fg())
                                            .hover(|s| s.opacity(0.88))
                                            .active(|s| s.opacity(0.75))
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                if s.agent.loading {
                                                    return;
                                                }
                                                let clear_data =
                                                    s.agent.settings.confirm_clear_data;
                                                s.agent.settings.confirm = None;
                                                s.agent.settings.confirm_clear_data = false;
                                                if action == "node-missing" {
                                                    if detail == "managed" {
                                                        s.start_task(
                                                            "__node__".into(),
                                                            json!({"action": "install"}),
                                                        );
                                                    } else {
                                                        s.agent_request(
                                                            Request::NodeMode,
                                                            "PUT",
                                                            "node-mode".into(),
                                                            json!({"mode": "managed"}),
                                                        );
                                                    }
                                                    cx.notify();
                                                    return;
                                                }
                                                if action == "node-uninstall" {
                                                    s.start_task(
                                                        "__node__".into(),
                                                        json!({"action": "uninstall"}),
                                                    );
                                                    cx.notify();
                                                    return;
                                                }
                                                // Clear stale task/session for this agent so re-login -> logout never stays stuck.
                                                s.agent.tasks.remove(&id);
                                                if s.agent.agent == id {
                                                    s.agent.session = Value::Null;
                                                }
                                                match action.as_str() {
                                                    "logout" => s.agent_request(
                                                        Request::Save,
                                                        "POST",
                                                        endpoint("agents", &id, "/logout"),
                                                        json!({"clearHostCli": clear_data}),
                                                    ),
                                                    "remove" => s.agent_request(
                                                        Request::Save,
                                                        "DELETE",
                                                        endpoint("agents", &id, ""),
                                                        Value::Null,
                                                    ),
                                                    "uninstall" => s.start_task(
                                                        id.clone(),
                                                        json!({"action":"uninstall","clearData":clear_data}),
                                                    ),
                                                    _ => s.save_entry(&action, &id, None),
                                                }
                                                cx.notify();
                                            }))
                                            .child(confirm_label),
                                    )
                                }),
                        ),
                ),
        )
    }

    pub(in crate::ui::app) fn render_agent_login_modal(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let modal = self.agent.settings.login_modal.as_ref()?;
        let a = &self.agent;
        let agent_id = modal.id.clone();
        let agent_name = modal.name.clone();
        let modal_task = a.task_for(&agent_id);
        let busy = a.task_running_for(&agent_id);
        let auth_mode = if modal.auth_mode.is_empty() {
            agent_name.clone()
        } else {
            modal.auth_mode.clone()
        };

        let methods: Vec<&Value> = modal_task
            .map(|t| {
                rows(&t["result"], "authMethods")
                    .iter()
                    .filter(|m| m["terminal"] != true || m["launchable"] == true)
                    .collect()
            })
            .unwrap_or_default();

        let describe_method = |mid: &str, fallback: &str, terminal: bool| -> (String, String) {
            if modal.id == "gemini" {
                match mid {
                    "oauth-personal" => {
                        return (
                            "使用 Google 账号登录".into(),
                            "打开浏览器完成 Google OAuth 授权并设为默认认证。".into(),
                        );
                    }
                    "gemini-api-key" => {
                        return (
                            "使用 Gemini API Key".into(),
                            "通过本机 GEMINI_API_KEY 环境变量认证。".into(),
                        );
                    }
                    "vertex-ai" => {
                        return (
                            "Vertex AI".into(),
                            "面向已开通 Google Cloud 项目与计费的企业账号。".into(),
                        );
                    }
                    _ => {}
                }
            }
            (
                fallback.to_string(),
                if terminal {
                    "将打开本机官方登录终端完成授权。".into()
                } else {
                    "通过该平台官方授权流程登录。".into()
                },
            )
        };

        let mut content = div().flex().flex_col().gap(px(space::MD));

        // 1. One-click reuse local same-platform account if detected
        if modal.reusable_auth {
            let verify_id = agent_id.clone();
            content = content.child(
                div()
                    .p(px(space::MD))
                    .rounded(px(radius::LG))
                    .bg(Theme::bg_selected())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::MD))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(space::XS))
                            .child(
                                div()
                                    .text_size(px(text_size::BODY))
                                    .line_height(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(format!("复用本机 {auth_mode} 账号")),
                            )
                            .child(
                                div()
                                    .text_size(px(text_size::BODY))
                                    .line_height(px(18.0))
                                    .text_color(Theme::text_secondary())
                                    .child("检测到本机同平台已登录凭证，可直接一键登录。"),
                            ),
                    )
                    .child(
                        div()
                            .id("modal-one-click-login")
                            .flex_none()
                            .px(px(space::MD))
                            .py(px(space::SM))
                            .rounded(px(radius::MD))
                            .bg(Theme::accent_blue())
                            .when(busy, |d| d.opacity(0.45).cursor_default())
                            .when(!busy, |d| {
                                d.cursor_pointer()
                                    .hover(|s| s.opacity(0.88))
                                    .active(|s| s.opacity(0.75))
                            })
                            .text_size(px(text_size::BODY))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::primary_fg())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if !s.agent.task_running_for(&verify_id) {
                                    if let Some(m) = &mut s.agent.settings.login_modal {
                                        m.submitting = true;
                                    }
                                    s.start_task(verify_id.clone(), json!({"action":"verify"}));
                                    cx.notify();
                                }
                            }))
                            .child(if busy && modal.submitting {
                                "登录中…"
                            } else {
                                "一键登录"
                            }),
                    ),
            );
        }

        // Live progress inside login modal while verifying or authenticating
        if busy && let Some(t) = modal_task {
            let msg = field(t, "message");
            content = content.child(
                div()
                    .px(px(space::MD))
                    .py(px(space::SM))
                    .rounded(px(radius::LG))
                    .bg(Theme::bg_card())
                    .text_size(px(text_size::BODY))
                    .line_height(px(18.0))
                    .text_color(Theme::accent_blue())
                    .child(SharedString::from(if msg.is_empty() {
                        format!("正在验证 {agent_name} 登录…")
                    } else {
                        msg.to_owned()
                    })),
            );
        }

        // 2. Direct login methods
        if !busy
            && let Some(t) = modal_task
            && t["result"]["error"].is_string()
        {
            content = content.child(
                div()
                    .px(px(space::MD))
                    .py(px(space::SM))
                    .rounded(px(radius::LG))
                    .bg(Theme::bg_card())
                    .text_size(px(text_size::BODY))
                    .line_height(px(18.0))
                    .text_color(Theme::accent_red())
                    .child(SharedString::from(
                        field(&t["result"], "error").to_owned(),
                    )),
            );
        }

        if !methods.is_empty() {
            let mut mlist = div().flex().flex_col().gap(px(space::SM)).child(
                div()
                    .text_size(px(text_size::BODY))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child("平台官方登录方式"),
            );
            for (mi, m) in methods.into_iter().enumerate() {
                let mid = field(m, "id").to_owned();
                let terminal = m["terminal"] == true;
                let (m_title, m_desc) = describe_method(&mid, field(m, "name"), terminal);
                let auth_id = agent_id.clone();
                mlist = mlist.child(
                    div()
                        .id(("login-method", mi))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::MD))
                        .p(px(space::MD))
                        .rounded(px(radius::LG))
                        .bg(Theme::bg_card())
                        .when(busy, |d| d.opacity(0.45).cursor_default())
                        .when(!busy, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .active(|s| s.opacity(0.75))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.agent.task_running_for(&auth_id) {
                                if let Some(m) = &mut s.agent.settings.login_modal {
                                    m.submitting = true;
                                }
                                s.start_task(
                                    auth_id.clone(),
                                    json!({"action":"authenticate","methodId":mid}),
                                );
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(space::XS))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(text_size::BODY))
                                        .line_height(px(18.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(m_title)),
                                )
                                .child(
                                    div()
                                        .text_size(px(text_size::BODY))
                                        .line_height(px(18.0))
                                        .text_color(Theme::text_muted())
                                        .child(SharedString::from(m_desc)),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(text_size::BODY))
                                .line_height(px(18.0))
                                .text_color(Theme::accent_blue())
                                .child(labeled(Icon::Forward, if terminal { "打开终端" } else { "登录" })),
                        ),
                );
            }
            content = content.child(mlist);
        } else if busy {
            content = content.child(
                div()
                    .p(px(space::MD))
                    .text_size(px(text_size::BODY))
                    .line_height(px(18.0))
                    .text_color(Theme::text_secondary())
                    .child(format!("正在连接 {agent_name} 并读取登录方式…")),
            );
        } else {
            content = content.child(
                div()
                    .p(px(space::SM))
                    .text_size(px(text_size::BODY))
                    .line_height(px(18.0))
                    .text_color(Theme::text_muted())
                    .child("暂未获取到直接登录方式，可点击下方「重新获取」。"),
            );
        }

        let refetch_id = agent_id.clone();
        let close_agent_id = agent_id.clone();
        let task_seq = modal_task.and_then(|t| t["id"].as_u64());

        Some(
            div()
                .id("agent-login-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000066))
                .occlude()
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !s.agent.task_running_for(&close_agent_id) {
                        s.agent.settings.login_modal = None;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("agent-login-dialog")
                        .w(px(430.0))
                        .p(px(space::XL))
                        .rounded(px(radius::MODAL))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(space::LG))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(space::SM))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(text_size::TITLE))
                                        .line_height(px(18.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(format!("登录 {agent_name}")),
                                )
                                .child(
                                    div()
                                        .id("agent-login-close")
                                        .p(px(space::XS))
                                        .rounded(px(radius::SM))
                                        .cursor_pointer()
                                        .text_color(Theme::text_muted())
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .active(|s| s.opacity(0.75))
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.agent.settings.login_modal = None;
                                            cx.notify();
                                        }))
                                        .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                                        .child(icon(Icon::Close)),
                                ),
                        )
                        .child(content)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pt(px(space::SM))
                                .child(
                                    div()
                                        .id("agent-login-refetch")
                                        .px(px(space::MD))
                                        .py(px(space::XS))
                                        .rounded(px(radius::MD))
                                        .bg(Theme::bg_card())
                                        .when(busy, |d| d.opacity(0.45).cursor_default())
                                        .when(!busy, |d| {
                                            d.cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(Theme::bg_hover())
                                                        .text_color(Theme::text_primary())
                                                })
                                                .active(|s| s.opacity(0.75))
                                        })
                                        .text_size(px(text_size::BODY))
                                        .line_height(px(18.0))
                                        .text_color(Theme::text_secondary())
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            if !s.agent.task_running_for(&refetch_id) {
                                                s.start_task(
                                                    refetch_id.clone(),
                                                    json!({"action":"list-auth-methods"}),
                                                );
                                                cx.notify();
                                            }
                                        }))
                                        .child(labeled(Icon::Refresh, "重新获取")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(space::SM))
                                        .when(busy && task_seq.is_some(), |d| {
                                            let seq = task_seq.unwrap_or_default();
                                            d.child(
                                                div()
                                                    .id("agent-login-cancel-task")
                                                    .px(px(space::MD))
                                                    .py(px(space::XS))
                                                    .rounded(px(radius::MD))
                                                    .cursor_pointer()
                                                    .text_size(px(text_size::BODY))
                                                    .line_height(px(18.0))
                                                    .text_color(Theme::text_muted())
                                                    .hover(|s| {
                                                        s.bg(Theme::bg_hover())
                                                            .text_color(Theme::accent_red())
                                                    })
                                                    .active(|s| s.opacity(0.75))
                                                    .on_click(cx.listener(move |s, _, _, cx| {
                                                        s.agent_request(
                                                            Request::StopTask,
                                                            "POST",
                                                            format!("tasks/{seq}/cancel"),
                                                            json!({}),
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child("取消"),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("agent-login-done")
                                                .px(px(space::MD))
                                                .py(px(space::XS))
                                                .rounded(px(radius::MD))
                                                .bg(Theme::bg_card())
                                                .cursor_pointer()
                                                .text_size(px(text_size::BODY))
                                                .line_height(px(18.0))
                                                .text_color(Theme::text_secondary())
                                                .hover(|s| {
                                                    s.bg(Theme::bg_hover())
                                                        .text_color(Theme::text_primary())
                                                })
                                                .active(|s| s.opacity(0.75))
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    s.agent.settings.login_modal = None;
                                                    cx.notify();
                                                }))
                                                .child("关闭"),
                                        ),
                                ),
                        ),
                ),
        )
    }

    fn capabilities(&self, ro: bool, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let st = &a.settings;
        let skill = st.section == Section::Skills;
        let key = if skill { "skills" } else { "servers" };
        let items = rows(&st.caps, key);
        let can_add = !ro && st.caps["revision"].is_number();
        let mut head = action_line().justify_between().child(heading(if skill {
            "公共 Skills"
        } else {
            "公共 MCP"
        }));
        if can_add && !items.is_empty() {
            head = head.child(settings_btn(
                "add",
                (Icon::Add, if skill { "新建技能" } else { "添加服务" }),
                BtnKind::Primary,
                a.loading,
                cx,
                move |s, cx| {
                    s.edit(
                        if skill { Form::Skill } else { Form::Server },
                        json!({"enabled":true,"agents":[],"transport":"stdio"}),
                        cx,
                    )
                },
            ));
        }
        let header_group = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(space::SM))
            .child(head)
            .child(muted_text(if skill {
                "导入 SKILL.md 或编写说明。对话中选择后随消息发送，不自动运行脚本。"
            } else {
                "全局配置，在新会话生效。测试和注入会启动本机程序或连接远端，请只添加可信服务。"
            }));
        let mut d = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(space::XL))
            .child(header_group);
        if let Some(err) = st.caps["error"].as_str() {
            d = d.child(inline_alert(
                err.to_owned(),
                Theme::accent_red(),
                Some(
                    settings_btn(
                        "retry-caps",
                        "重试",
                        BtnKind::Secondary { on_card: true },
                        a.loading,
                        cx,
                        |s, _| {
                            s.agent_request(
                                Request::Discover,
                                "POST",
                                "updates".into(),
                                json!({"force":true}),
                            );
                        },
                    )
                    .into_any_element(),
                ),
            ));
        }
        if items.is_empty() {
            d = d.child(empty_state(
                if skill {
                    "暂无公共技能"
                } else {
                    "暂无公共 MCP 服务"
                },
                can_add.then(|| {
                    settings_btn(
                        "empty-add",
                        (Icon::Add, if skill { "新建技能" } else { "添加服务" }),
                        BtnKind::Primary,
                        a.loading,
                        cx,
                        move |s, cx| {
                            s.edit(
                                if skill { Form::Skill } else { Form::Server },
                                json!({"enabled":true,"agents":[],"transport":"stdio"}),
                                cx,
                            )
                        },
                    )
                    .into_any_element()
                }),
            ));
        } else {
            let mut cards = div().flex().flex_col().min_w_0().gap(px(space::LG));
            for item in items {
                let name = field(item, "name").to_owned();
                let enabled = item["enabled"] == true;
                let ids = rows(item, "agents")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" · ");
                let title_group = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .min_w_0()
                            .child(heading(name.clone()))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(text_size::BODY))
                                    .line_height(px(18.0))
                                    .text_color(if enabled {
                                        Theme::accent_green()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(if enabled { "已启用" } else { "已停用" }),
                            ),
                    )
                    .child(muted_text(if ids.is_empty() {
                        "全部 Agent".into()
                    } else {
                        ids
                    }));
                let mut row = card().child(title_group);
                let mut actions = action_line();
                if !ro {
                    if !skill {
                        let n = name.clone();
                        actions = actions.child(settings_btn(
                            format!("probe-{n}"),
                            "测试工具",
                            BtnKind::Secondary { on_card: true },
                            a.loading,
                            cx,
                            move |s, _| {
                                s.agent.settings.probe = n.clone();
                                s.agent.settings.tools = Value::Null;
                                s.agent_request(
                                    Request::Probe,
                                    "POST",
                                    endpoint("mcp", &n, "/test"),
                                    json!({}),
                                );
                            },
                        ));
                    }
                    {
                        let data = item.clone();
                        let n = name.clone();
                        let mut toggle = item.clone();
                        toggle["enabled"] = json!(!enabled);
                        actions = actions
                            .child(settings_btn(
                                format!("edit-{n}"),
                                "编辑",
                                BtnKind::Secondary { on_card: true },
                                a.loading,
                                cx,
                                move |s, cx| {
                                    s.edit(
                                        if skill { Form::Skill } else { Form::Server },
                                        data.clone(),
                                        cx,
                                    )
                                },
                            ))
                            .child(settings_btn(
                                format!("toggle-{n}"),
                                if enabled { "停用" } else { "启用" },
                                BtnKind::Secondary { on_card: true },
                                a.loading,
                                cx,
                                move |s, _| s.save_entry(key, &n, Some(toggle.clone())),
                            ));
                        let n = name.clone();
                        actions = actions.child(settings_btn(
                            format!("del-{n}"),
                            "删除",
                            BtnKind::GhostDanger,
                            a.loading,
                            cx,
                            move |s, _| {
                                s.agent.settings.confirm = Some((key.into(), n.clone(), String::new()))
                            },
                        ));
                    }
                }
                row = row.child(actions);
                if st.probe == name && st.tools["tools"].is_array() {
                    let list = rows(&st.tools, "tools");
                    let summary = format!(
                        "已发现 {} 个工具 · {}",
                        list.len(),
                        list.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" · ")
                    );
                    let tip = summary.clone();
                    row = row.child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!(
                                "probe-tools-{name}"
                            ))))
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_size(px(text_size::BODY))
                            .line_height(px(18.0))
                            .text_color(Theme::text_muted())
                            .tooltip(crate::ui::tree_pane::tooltip(tip))
                            .child(SharedString::from(summary)),
                    );
                }
                cards = cards.child(row);
            }
            d = d.child(cards);
        }
        if !skill {
            let mut export_sec = div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(space::MD))
                .child(settings_btn(
                    "export",
                    (if st.export { Icon::Up } else { Icon::Down }, "外部客户端接入 Codial MCP"),
                    if st.export {
                        BtnKind::Soft
                    } else {
                        BtnKind::Secondary { on_card: false }
                    },
                    false,
                    cx,
                    |s, _| s.agent.settings.export ^= true,
                ));
            if st.export {
                let root = self
                    .workspace
                    .as_ref()
                    .map(|ws| ws.root.as_str())
                    .filter(|_| st.locked);
                let data = export_config(root, &self.current_workspace_name(), st.launch);
                let mut modes = action_line();
                for (i, label) in ["npx", "npx.cmd (Win)", "codial"].into_iter().enumerate() {
                    modes = modes.child(settings_btn(
                        label,
                        label,
                        if st.launch == i {
                            BtnKind::Soft
                        } else {
                            BtnKind::Secondary { on_card: true }
                        },
                        false,
                        cx,
                        move |s, _| s.agent.settings.launch = i,
                    ));
                }
                export_sec = export_sec.child(
                    card()
                        .child(
                            action_line()
                                .child(settings_btn(
                                    "global",
                                    "全局通用",
                                    if !st.locked {
                                        BtnKind::Soft
                                    } else {
                                        BtnKind::Secondary { on_card: true }
                                    },
                                    false,
                                    cx,
                                    |s, _| s.agent.settings.locked = false,
                                ))
                                .when(self.workspace.is_some(), |d| {
                                    d.child(settings_btn(
                                        "lock",
                                        "锁定当前工作区",
                                        if st.locked {
                                            BtnKind::Soft
                                        } else {
                                            BtnKind::Secondary { on_card: true }
                                        },
                                        false,
                                        cx,
                                        |s, _| s.agent.settings.locked = true,
                                    ))
                                }),
                        )
                        .child(modes)
                        .child(
                            div()
                                .p(px(space::MD))
                                .rounded(px(radius::MD))
                                .bg(Theme::bg_panel())
                                .font_family("Consolas")
                                .text_size(px(text_size::BODY))
                                .line_height(px(18.0))
                                .text_color(Theme::text_secondary())
                                .child(data.clone()),
                        )
                        .child(action_line().child(settings_btn(
                            "copy",
                            "一键复制 MCP 配置",
                            BtnKind::Primary,
                            false,
                            cx,
                            move |s, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    data.clone(),
                                ));
                                s.agent.settings.notice = "已复制 MCP 配置到剪贴板".into();
                            },
                        ))),
                );
            }
            d = d.child(export_sec);
        }
        d
    }
    pub(super) fn change_mode(&mut self, id: &str) {
        if self.agent.busy && self.agent.sid().is_none() {
            self.agent.notice = "正在建立会话，请稍后再切换权限".into();
        } else if let Some(sid) = self.agent.sid() {
            self.agent_request(Request::Mode, "POST", endpoint("sessions", sid, "/permission-mode"), json!({"mode":id}));
        } else {
            self.agent.set_tab_permission_mode(id);
        }
    }
    fn save_entry(&mut self, key: &str, old: &str, item: Option<Value>) {
        let mut caps = self.agent.settings.caps.clone();
        let Some(list) = caps[key].as_array_mut() else {
            return;
        };
        list.retain(|v| v["name"] != old);
        if let Some(item) = item {
            list.push(item);
        }
        self.agent_request(Request::CapSave, "PUT", "capabilities".into(), caps);
    }
    fn edit(&mut self, form: Form, data: Value, cx: &mut Context<Self>) {
        if self.agent.loading {
            return;
        }
        let st = &mut self.agent.settings;
        st.close();
        st.form = Some(form);
        st.notice.clear();
        let mut add = |key, hint, height| {
            let value = match key {
                "args" => rows(&data, key)
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                "env" => data[key]
                    .as_object()
                    .map(|map| map.keys().cloned().collect::<Vec<_>>().join(", "))
                    .unwrap_or_default(),
                _ => field(&data, key).to_owned(),
            };
            st.inputs
                .insert(key, cx.new(|cx| Composer::field(value, hint, height, cx)));
        };
        if form == Form::Agent {
            add("id", "Agent ID", 40.);
        }
        add("name", "名称", 40.);
        if form == Form::Skill {
            add("content", "技能说明或 Markdown 内容", 180.);
        } else {
            add("command", "填写命令或服务地址", 56.);
            add("args", "每行一个参数", 78.);
            if form == Form::Server {
                add("env", "变量名，逗号分隔", 40.);
            }
        }
        st.draft = data;
    }
    fn edit_form(&self, ro: bool, cx: &mut Context<Self>) -> gpui::Div {
        let st = &self.agent.settings;
        let busy = self.agent.loading;
        let form = st.form.unwrap();
        let input = |key: &str, label: &str| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(space::XS))
                .child(muted_text(label.to_string()))
                .child(st.inputs[key].clone())
        };
        let mut d = card().child(heading(match form {
            Form::Skill => "技能配置",
            Form::Agent => "Agent 启动配置",
            Form::Server => "MCP 服务",
        }));
        {
            if form == Form::Agent {
                d = d.child(input("id", "Agent ID · 创建后不可更改"));
            }
            d = d.child(input("name", "名称"));
            if form == Form::Skill {
                d = d
                    .child(action_line().child(settings_btn(
                        "import",
                        "导入 SKILL.md",
                        BtnKind::Secondary { on_card: true },
                        busy,
                        cx,
                        |s, cx| s.import_skill(cx),
                    )))
                    .child(input("content", "技能说明"));
            } else {
                let http = st.draft["transport"] == "http";
                if form == Form::Server {
                    let mut modes = action_line();
                    for (id, label) in [("stdio", "本机 stdio"), ("http", "Streamable HTTP")] {
                        modes = modes.child(settings_btn(
                            id,
                            label,
                            if st.draft["transport"] == id {
                                BtnKind::Soft
                            } else {
                                BtnKind::Secondary { on_card: true }
                            },
                            busy,
                            cx,
                            move |s, cx| {
                                let st = &mut s.agent.settings;
                                if st.draft["transport"] != id {
                                    st.draft["transport"] = json!(id);
                                    for key in ["command", "args", "env"] {
                                        st.inputs[key].update(cx, |v, cx| v.set(String::new(), cx));
                                    }
                                }
                            },
                        ));
                    }
                    d = d.child(modes);
                }
                d = d.child(input(
                    "command",
                    if http {
                        "服务 URL"
                    } else {
                        "启动程序（建议绝对路径）"
                    },
                ));
                if !http {
                    d = d.child(input("args", "启动参数 · 每行一个"));
                    if form == Form::Server {
                        d = d.child(input("env", "继承服务端环境变量 · 仅填变量名"));
                    }
                }
            }
            if form == Form::Agent {
                d = d
                    .child(muted_text("保留已有环境变量。请勿在启动参数里填写密钥。"))
                    .child(action_line().child(settings_btn(
                        "enabled",
                        if st.draft["enabled"] == true {
                            "已启用"
                        } else {
                            "已停用"
                        },
                        if st.draft["enabled"] == true {
                            BtnKind::Soft
                        } else {
                            BtnKind::Secondary { on_card: true }
                        },
                        busy,
                        cx,
                        |s, _| {
                            let v = &mut s.agent.settings.draft;
                            v["enabled"] = json!(v["enabled"] != true);
                        },
                    )));
            } else {
                let mut agents = action_line();
                for cfg in rows(&self.agent.catalog, "agents") {
                    let id = field(cfg, "id").to_owned();
                    let active = rows(&st.draft, "agents").iter().any(|v| v == &id);
                    agents = agents.child(settings_btn(
                        format!("cfg-{id}"),
                        field(cfg, "name").to_owned(),
                        if active {
                            BtnKind::Soft
                        } else {
                            BtnKind::Secondary { on_card: true }
                        },
                        busy,
                        cx,
                        move |s, _| {
                            let ids = s.agent.settings.draft["agents"].as_array_mut().unwrap();
                            if ids.iter().any(|v| v == &id) {
                                ids.retain(|v| v != &id);
                            } else {
                                ids.push(json!(id));
                            }
                        },
                    ));
                }
                d = d.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(space::SM))
                        .child(muted_text("适用 Agent · 留空表示全部"))
                        .child(agents),
                );
            }
        }
        d.child(
            action_line()
                .pt(px(space::SM))
                .when(!ro, |d| {
                    d.child(settings_btn(
                        "submit-form",
                        "保存",
                        BtnKind::Primary,
                        busy,
                        cx,
                        |s, cx| s.submit_form(cx),
                    ))
                })
                .child(settings_btn(
                    "cancel-form",
                    "取消",
                    BtnKind::Secondary { on_card: true },
                    busy,
                    cx,
                    |s, _| {
                        s.agent.settings.close();
                        s.agent.settings.notice.clear();
                    },
                )),
        )
    }
    fn submit_form(&mut self, cx: &mut Context<Self>) {
        if self.agent.loading {
            return;
        }
        let st = &self.agent.settings;
        let mut data = st.draft.clone();
        let get = |k: &str| st.inputs[k].read(cx).text.trim().to_owned();
        let form = st.form.unwrap();
        let name = get("name");
        if name.is_empty() {
            self.agent.settings.notice = "请输入名称".into();
            return;
        }
        data["name"] = json!(name);
        if form == Form::Skill {
            data.as_object_mut().unwrap().remove("transport");
            data["content"] = json!(st.inputs["content"].read(cx).text);
        } else {
            data["command"] = json!(get("command"));
            if field(&data, "command").is_empty() {
                self.agent.settings.notice = "请填写启动程序或 URL".into();
                return;
            }
            data["args"] = json!(st.inputs["args"].read(cx).text.lines().collect::<Vec<_>>());
            if form == Form::Server {
                let env = get("env");
                let mut map = json!({});
                for k in env.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    map[k] = st.draft["env"][k]
                        .clone()
                        .as_str()
                        .map_or_else(|| json!(k), |v| json!(v));
                }
                data["env"] = map;
            }
        }
        if form == Form::Agent {
            let id = get("id");
            let old = field(&st.draft, "id");
            if id.is_empty()
                || (!old.is_empty() && id != old)
                || (old.is_empty()
                    && rows(&self.agent.catalog, "agents")
                        .iter()
                        .any(|a| a["id"] == id))
            {
                self.agent.settings.notice = "请使用唯一 ID，已有 ID 不可修改".into();
                return;
            }
            data["id"] = json!(id);
            self.agent_request(Request::Save, "PUT", endpoint("agents", &id, ""), data);
        } else {
            let old = field(&st.draft, "name").to_string();
            self.save_entry(
                if form == Form::Skill {
                    "skills"
                } else {
                    "servers"
                },
                &old,
                Some(data),
            );
        }
    }
    fn import_skill(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("导入 SKILL.md".into()),
        });
        let editor = self.agent.settings.inputs["content"].clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    use std::io::Read;
                    anyhow::ensure!(
                        path.extension()
                            .is_some_and(|v| v.eq_ignore_ascii_case("md")),
                        "请选择 Markdown 文件"
                    );
                    let mut content = String::new();
                    std::fs::File::open(path)?
                        .take(131073)
                        .read_to_string(&mut content)?;
                    anyhow::ensure!(content.len() <= 131072, "文件超过 128 KiB");
                    Ok::<_, anyhow::Error>(content)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let st = &s.agent.settings;
                if st.inputs.get("content") != Some(&editor) {
                    return;
                }
                match result {
                    Ok(content) => {
                        if let Some(name) = content.lines().find_map(|l| l.strip_prefix("name:")) {
                            st.inputs["name"].update(cx, |v, cx| {
                                v.set(name.trim().trim_matches(['\'', '"']).into(), cx)
                            });
                        }
                        editor.update(cx, |v, cx| v.set(content, cx));
                    }
                    Err(e) => s.agent.settings.notice = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[test]
fn exported_mcp_config_matches_web() {
    let v: Value =
        serde_json::from_str(&export_config(Some(r"D:\codes\example"), "My Project", 1)).unwrap();
    assert_eq!(
        v["mcpServers"]["codial-my-project"],
        json!({"command":"npx.cmd","args":["-y","@dustporridge/codial","mcp","--root","D:/codes/example"]})
    );
}
