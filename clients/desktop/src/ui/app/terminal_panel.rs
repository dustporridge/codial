use crate::ui::components::{Icon, icon};
use super::*;
use crate::ui::terminal::{TerminalLabel, TerminalView};
use std::path::PathBuf;

impl CodialApp {
    pub(super) fn terminal_cwd_candidates(&self) -> Vec<(TerminalLabel, PathBuf)> {
        let mut out = Vec::new();
        if let Some(ws) = &self.workspace {
            if !ws.root.is_empty() {
                let ws_root = PathBuf::from(&ws.root);
                if let Some(cfg) = &ws.workspace {
                    for proj in &cfg.projects {
                        let p = PathBuf::from(&proj.path);
                        let abs = if p.is_absolute() { p } else { ws_root.join(p) };
                        let label = if proj.name.is_empty() {
                            proj.id.clone()
                        } else {
                            proj.name.clone()
                        };
                        out.push((TerminalLabel::Project(label), abs));
                    }
                }
                let ws_label = ws
                    .workspace
                    .as_ref()
                    .map(|c| c.name.clone())
                    .filter(|n| !n.is_empty());
                out.push((TerminalLabel::Workspace(ws_label), ws_root));
            }
        }
        if out.is_empty() {
            let fallback = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            out.push((TerminalLabel::Default, fallback));
        }
        out
    }

    fn default_terminal_cwd(&self) -> (TerminalLabel, PathBuf) {
        let candidates = self.terminal_cwd_candidates();
        if let Some(first) = candidates.into_iter().next() {
            return first;
        }
        (
            TerminalLabel::Default,
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        )
    }

    pub(super) fn has_running_terminal(&self, cx: &Context<Self>) -> bool {
        self.terminal_tabs
            .iter()
            .any(|tab| !tab.read(cx).is_exited())
    }

    pub(super) fn toggle_bottom_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bottom_panel_open {
            self.bottom_panel_open = false;
            self.terminal_cwd_menu_open = false;
            self.bottom_max_hint_started = None;
            cx.notify();
            return;
        }
        self.open_bottom_panel_tab(self.bottom_panel_tab, window, cx);
    }

    pub(super) fn toggle_bottom_panel_tab(
        &mut self,
        tab: BottomPanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bottom_panel_open && self.bottom_panel_tab == tab {
            self.bottom_panel_open = false;
            self.terminal_cwd_menu_open = false;
            self.bottom_max_hint_started = None;
            cx.notify();
        } else {
            self.open_bottom_panel_tab(tab, window, cx);
        }
    }

    pub(super) fn open_bottom_panel_tab(
        &mut self,
        tab: BottomPanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bottom_panel_open = true;
        self.bottom_panel_tab = tab;
        self.terminal_cwd_menu_open = false;
        if tab == BottomPanelTab::UiDesign {
            self.ensure_bottom_ui_design_ready();
            if !self.bottom_panel_maximized {
                self.bottom_max_hint_started = Some(std::time::Instant::now());
            } else {
                self.bottom_max_hint_started = None;
            }
        } else {
            self.bottom_max_hint_started = None;
        }
        if tab == BottomPanelTab::Node {
            self.ensure_node_panel_loaded();
        }
        if tab == BottomPanelTab::Terminal {
            if self.terminal_tabs.is_empty() {
                let (label, cwd) = self.default_terminal_cwd();
                self.spawn_terminal_tab(label, cwd, Some(window), cx);
                return;
            } else if let Some(active) = self.terminal_tabs.get(self.terminal_active_tab).cloned() {
                active.update(cx, |view, cx| view.focus(window, cx));
            }
        }
        cx.notify();
    }

    pub(super) fn spawn_terminal_tab(
        &mut self,
        label: TerminalLabel,
        cwd: PathBuf,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let id = self.terminal_next_id;
        self.terminal_next_id += 1;
        let entity = cx.new(|cx| TerminalView::new(id, label, cwd, cx));
        self.terminal_tabs.push(entity.clone());
        self.terminal_active_tab = self.terminal_tabs.len() - 1;
        self.bottom_panel_open = true;
        self.bottom_panel_tab = BottomPanelTab::Terminal;
        self.terminal_cwd_menu_open = false;
        if let Some(w) = window {
            entity.update(cx, |view, cx| view.focus(w, cx));
        }
        cx.notify();
    }

    pub(super) fn set_bottom_panel_maximized(&mut self, max: bool) {
        if max == self.bottom_panel_maximized {
            return;
        }
        self.bottom_panel_maximized = max;
        if max {
            self.left_sidebar_collapsed_before_max = Some(self.left_sidebar_collapsed);
            self.left_sidebar_collapsed = true;
            self.bottom_max_hint_started = None;
        } else {
            if let Some(prev) = self.left_sidebar_collapsed_before_max.take() {
                self.left_sidebar_collapsed = prev;
            }
            if self.bottom_panel_open && self.bottom_panel_tab == BottomPanelTab::UiDesign {
                self.bottom_max_hint_started = Some(std::time::Instant::now());
            } else {
                self.bottom_max_hint_started = None;
            }
        }
    }

    pub(super) fn close_terminal_tab(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.terminal_tabs.len() {
            return;
        }
        self.terminal_tabs.remove(idx);
        if self.terminal_tabs.is_empty() {
            self.terminal_active_tab = 0;
            if self.bottom_panel_tab == BottomPanelTab::Terminal {
                self.bottom_panel_open = false;
                self.set_bottom_panel_maximized(false);
            }
        } else if self.terminal_active_tab >= self.terminal_tabs.len() {
            self.terminal_active_tab = self.terminal_tabs.len() - 1;
        }
        self.terminal_cwd_menu_open = false;
        cx.notify();
    }

    pub(super) fn render_bottom_right_resize_handle(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let init_w = self.bottom_right_list_width;
        div()
            .id("bottom-right-list-resize-divider")
            .w(px(5.0))
            .h_full()
            .flex_none()
            .flex()
            .justify_center()
            .cursor_col_resize()
            .group("bottom-right-res-div")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.bottom_right_list_resizing = Some((ev.position.x.into(), init_w));
                }),
            )
            .child(
                div()
                    .w(px(1.0))
                    .h_full()
                    .bg(Theme::border())
                    .group_hover("bottom-right-res-div", |s| s.bg(Theme::accent_blue())),
            )
    }

    fn render_terminal_right_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let active_idx = self.terminal_active_tab;
        let mut list_col = div()
            .id("term-side-list")
            .w(px(self.bottom_right_list_width))
            .flex_none()
            .h_full()
            .bg(Theme::bg_panel())
            .py(px(4.0))
            .px(px(4.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll();

        for (idx, tab_entity) in self.terminal_tabs.iter().enumerate() {
            let tab = tab_entity.read(cx);
            let is_active = idx == active_idx;
            let exited = tab.is_exited();
            let label = tab.label.display();
            let cwd_tip = tab.cwd_display();
            let tab_id = tab.id;
            let dot_color = if exited {
                Theme::text_muted()
            } else {
                Theme::accent_green()
            };

            list_col = list_col.child(
                div()
                    .id(("term-list-item", tab_id))
                    .h(px(24.0))
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .bg(if is_active {
                        Theme::bg_selected()
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .tooltip(tree::tooltip(cwd_tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.terminal_active_tab = idx;
                        this.terminal_cwd_menu_open = false;
                        if let Some(t) = this.terminal_tabs.get(idx).cloned() {
                            t.update(cx, |v, cx| v.focus(window, cx));
                        }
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
                                    .flex_none()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(dot_color)
                                    .child(icon(Icon::Terminal)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(if is_active {
                                        Theme::text_primary()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .child(SharedString::from(label)),
                            ),
                    )
                    .child(
                        div()
                            .id(("term-list-close", tab_id))
                            .flex_none()
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(3.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .text_color(Theme::text_muted())
                            .hover(|s| {
                                s.bg(Theme::bg_selected()).text_color(Theme::accent_red())
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_terminal_tab(idx, cx);
                            }))
                            .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                            .child(icon(Icon::Close)),
                    ),
            );
        }

        list_col.into_any_element()
    }

    fn render_spec_right_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let entries = self.specs.entries();
        let active_id = specs::text(&self.specs.record["id"]);
        let filter = self.specs.list_filter;

        let make_filter_btn = |id: &'static str,
                               label: String,
                               target: specs::SpecListFilter,
                               cx: &mut Context<Self>| {
            let selected = filter == target;
            div()
                .id(id)
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(if selected {
                    Theme::bg_selected()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_size(px(10.5))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected {
                    Theme::accent_blue()
                } else {
                    Theme::text_muted()
                })
                .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                .on_click(cx.listener(move |a, _, _, cx| {
                    a.specs.list_filter = target;
                    cx.notify();
                }))
                .child(label)
        };

        let filter_bar = div()
            .flex_none()
            .h(px(28.0))
            .px(px(6.0))
            .bg(Theme::bg_panel_header())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.0))
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(make_filter_btn(
                        "spec-filter-all",
                        crate::i18n::t("panel-all"),
                        specs::SpecListFilter::All,
                        cx,
                    ))
                    .child(make_filter_btn(
                        "spec-filter-incomplete",
                        crate::i18n::t("panel-incomplete"),
                        specs::SpecListFilter::Incomplete,
                        cx,
                    ))
                    .child(make_filter_btn(
                        "spec-filter-done",
                        crate::i18n::t("panel-done"),
                        specs::SpecListFilter::Done,
                        cx,
                    )),
            )
            .child(
                div()
                    .id("bottom-spec-list-reload")
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(Theme::text_muted())
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    .tooltip(tree::tooltip(crate::i18n::t("panel-refresh-spec")))
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.spec_request("list", String::new(), serde_json::Value::Null);
                        cx.notify();
                    }))
                    .child(icon(Icon::Refresh)),
            );

        let filtered: Vec<&serde_json::Value> = entries
            .iter()
            .filter(|item| filter.matches(specs::text(&item["stage"])))
            .collect();

        let mut list_scroll = div()
            .id("spec-side-list")
            .flex_1()
            .min_h_0()
            .py(px(4.0))
            .px(px(4.0))
            .flex()
            .flex_col()
            .gap(px(1.0))
            .overflow_y_scroll();

        if filtered.is_empty() {
            let empty_msg = match filter {
                specs::SpecListFilter::All => crate::i18n::t("panel-empty"),
                specs::SpecListFilter::Incomplete => crate::i18n::t("panel-empty-open"),
                specs::SpecListFilter::Done => crate::i18n::t("panel-empty-done"),
            };
            list_scroll = list_scroll.child(
                div()
                    .px(px(8.0))
                    .py(px(8.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .child(empty_msg),
            );
        } else {
            for (idx, item) in filtered.into_iter().enumerate() {
                let id = specs::text(&item["id"]).to_owned();
                let rev = item["revision"].as_u64().unwrap_or(0);
                let title = {
                    let t = specs::text(&item["title"]);
                    if t.is_empty() {
                        id.clone()
                    } else {
                        t.to_owned()
                    }
                };
                let st_label = specs::stage(item);
                let st_raw = specs::text(&item["stage"]);
                let is_active = !active_id.is_empty() && active_id == id;
                let can_archive = st_raw != "archived";
                let dot_color = match st_raw {
                    "running" => Theme::accent_blue(),
                    "done" => Theme::accent_green(),
                    "draft" => Theme::accent_amber(),
                    _ => Theme::text_muted(),
                };
                let id_click = id.clone();
                let id_archive = id.clone();
                let id_delete = id.clone();
                let title_delete = title.clone();
                let row_group = SharedString::from(format!("spec-row-{idx}"));

                list_scroll = list_scroll.child(
                    div()
                        .id(SharedString::from(format!("bottom-spec-list-{id}")))
                        .group(row_group.clone())
                        .h(px(24.0))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .bg(if is_active {
                            Theme::bg_selected()
                        } else {
                            gpui::rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .tooltip(tree::tooltip(format!("{title} · {st_label}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_spec(&id_click, true);
                            this.specs.dropdown = "";
                            this.specs.pane_mode = "docs";
                            cx.notify();
                        }))
                        .child(div().flex_none().size(px(6.0)).rounded(px(99.0)).bg(dot_color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(if is_active {
                                    Theme::text_primary()
                                } else {
                                    Theme::text_secondary()
                                })
                                .child(SharedString::from(title)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(1.0))
                                .opacity(0.0)
                                .group_hover(row_group, |s| s.opacity(1.0))
                                .when(can_archive, |actions| {
                                    actions.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "bottom-spec-archive-{id}"
                                            )))
                                            .w(px(16.0))
                                            .h(px(16.0))
                                            .rounded(px(3.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.5))
                                            .text_color(Theme::text_muted())
                                            .hover(|s| {
                                                s.bg(Theme::bg_card())
                                                    .text_color(Theme::accent_amber())
                                            })
                                            .tooltip(tree::tooltip(crate::i18n::t("panel-archive")))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.archive_spec_entry(&id_archive, rev);
                                                cx.notify();
                                            }))
                                            .child(icon(Icon::Archive)),
                                    )
                                })
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "bottom-spec-delete-{id}"
                                        )))
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .rounded(px(3.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_muted())
                                        .hover(|s| {
                                            s.bg(Theme::bg_card())
                                                .text_color(Theme::accent_red())
                                        })
                                        .tooltip(tree::tooltip(crate::i18n::t("panel-delete")))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.specs.pending_delete =
                                                Some(specs::PendingSpecDelete {
                                                    id: id_delete.clone(),
                                                    title: title_delete.clone(),
                                                    revision: rev,
                                                });
                                            cx.notify();
                                        }))
                                        .child(icon(Icon::Delete)),
                                ),
                        ),
                );
            }
        }

        div()
            .w(px(self.bottom_right_list_width))
            .flex_none()
            .h_full()
            .bg(Theme::bg_panel())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(filter_bar)
            .child(list_scroll)
            .into_any_element()
    }

    pub(super) fn render_bottom_panel_drawer(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let init_h = self.bottom_panel_height;
        let maximized = self.bottom_panel_maximized;
        let active_tab = self.bottom_panel_tab;
        let term_running = self.has_running_terminal(cx);

        let candidates = self.terminal_cwd_candidates();
        let show_cwd_picker = candidates.len() > 1;
        let cwd_menu_open = self.terminal_cwd_menu_open && active_tab == BottomPanelTab::Terminal;

        let active_cwd = self
            .terminal_tabs
            .get(self.terminal_active_tab)
            .map(|t| t.read(cx).cwd_display())
            .unwrap_or_default();

        let make_tab_btn = |id: &'static str,
                            tab: BottomPanelTab,
                            label: String,
                            dot: Option<gpui::Rgba>,
                            cx: &mut Context<Self>| {
            let is_active = active_tab == tab;
            div()
                .id(id)
                .h_full()
                .px(px(8.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .border_b_2()
                .border_color(if is_active {
                    Theme::accent_blue()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_size(px(11.5))
                .font_weight(if is_active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if is_active {
                    Theme::text_primary()
                } else {
                    Theme::text_muted()
                })
                .cursor_pointer()
                .hover(|s| s.text_color(Theme::text_primary()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_bottom_panel_tab(tab, window, cx);
                }))
                .when_some(dot, |d, c| {
                    d.child(div().size(px(5.5)).rounded(px(99.0)).bg(c))
                })
                .child(icon(match tab {
                    BottomPanelTab::Terminal => Icon::Terminal,
                    BottomPanelTab::Spec => Icon::Spec,
                    BottomPanelTab::Node => Icon::Layers,
                    BottomPanelTab::UiDesign => Icon::Design,
                }))
                .child(label)
        };

        let header = div()
            .relative()
            .h(px(30.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .bg(Theme::bg_panel_header())
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(make_tab_btn(
                        "bottom-tab-terminal",
                        BottomPanelTab::Terminal,
                        crate::i18n::t("chrome-terminal"),
                        term_running.then(Theme::accent_green),
                        cx,
                    ))
                    .child(make_tab_btn(
                        "bottom-tab-spec",
                        BottomPanelTab::Spec,
                        "Spec".into(),
                        None,
                        cx,
                    ))
                    .child(make_tab_btn(
                        "bottom-tab-node",
                        BottomPanelTab::Node,
                        "Node".into(),
                        None,
                        cx,
                    ))
                    .child(make_tab_btn(
                        "bottom-tab-uid",
                        BottomPanelTab::UiDesign,
                        "UI-D".into(),
                        None,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .when(active_tab == BottomPanelTab::Terminal, |row| {
                        row.when(!active_cwd.is_empty(), |r| {
                            r.child(
                                div()
                                    .id("term-active-cwd")
                                    .max_w(px(220.0))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .mr(px(4.0))
                                    .tooltip(tree::tooltip(active_cwd.clone()))
                                    .child(SharedString::from(active_cwd.clone())),
                            )
                        })
                        .child(
                            div()
                                .id("term-new-tab-btn")
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .text_color(Theme::text_secondary())
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                                })
                                .tooltip(tree::tooltip(crate::i18n::t("panel-new-terminal")))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let (label, cwd) = this.default_terminal_cwd();
                                    this.spawn_terminal_tab(label, cwd, Some(window), cx);
                                }))
                                .child(icon(Icon::Add)),
                        )
                        .when(show_cwd_picker, |r| {
                            r.child(
                                div()
                                    .id("term-cwd-picker-btn")
                                    .h(px(20.0))
                                    .px(px(5.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(if cwd_menu_open {
                                        Theme::bg_selected()
                                    } else {
                                        gpui::rgba(0x00000000)
                                    })
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_secondary())
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                                    })
                                    .tooltip(tree::tooltip(crate::i18n::t("panel-choose-directory")))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.terminal_cwd_menu_open = !this.terminal_cwd_menu_open;
                                        cx.notify();
                                    }))
                                    .child(icon(Icon::Down)),
                            )
                        })
                        .child(
                            div()
                                .id("term-clear-btn")
                                .h(px(20.0))
                                .px(px(6.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .text_size(px(11.0))
                                .text_color(Theme::text_secondary())
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                                })
                                .tooltip(tree::tooltip(crate::i18n::t("panel-clear")))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(t) =
                                        this.terminal_tabs.get(this.terminal_active_tab).cloned()
                                    {
                                        t.update(cx, |v, cx| {
                                            v.clear();
                                            v.focus(window, cx);
                                        });
                                    }
                                }))
                                .child(icon(Icon::Clear)),
                        )
                        .child(div().w(px(1.0)).h(px(12.0)).bg(Theme::border()).mx(px(2.0)))
                    })
                    .child({
                        let hint_active = active_tab == BottomPanelTab::UiDesign && !maximized;
                        let pulse = if hint_active {
                            self.bottom_max_hint_started
                                .map(|t| (t.elapsed().as_secs_f32() * 4.8).sin() * 0.5 + 0.5)
                                .unwrap_or(0.5)
                        } else {
                            0.0
                        };
                        let accent = Theme::accent_blue();
                        let corner_color = gpui::Rgba {
                            r: accent.r,
                            g: accent.g,
                            b: accent.b,
                            a: 0.55 + 0.45 * pulse,
                        };
                        // Animate corner brackets pulsing inward/outward around the button
                        let inset = 1.5 - 2.5 * pulse;
                        let arm = px(5.0);
                        div()
                            .id("bottom-panel-max-btn")
                            .relative()
                            .w(px(22.0))
                            .h(px(20.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .when(maximized, |d| {
                                d.bg(Theme::bg_selected())
                                    .border_1()
                                    .border_color(accent)
                                    .text_color(accent)
                            })
                            .when(!maximized, |d| {
                                d.text_color(if hint_active {
                                    accent
                                } else {
                                    Theme::text_secondary()
                                })
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .tooltip(tree::tooltip(if maximized {
                                crate::i18n::t("panel-restore")
                            } else if hint_active {
                                format!("{}（展开更大区域预览 UI）", crate::i18n::t("panel-maximize"))
                            } else {
                                crate::i18n::t("panel-maximize")
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let next = !this.bottom_panel_maximized;
                                this.set_bottom_panel_maximized(next);
                                cx.notify();
                            }))
                            .child(icon(if maximized {
                                Icon::Minimize
                            } else {
                                Icon::Maximize
                            }))
                            .when(hint_active, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(inset))
                                        .left(px(inset))
                                        .w(arm)
                                        .h(arm)
                                        .border_t_1()
                                        .border_l_1()
                                        .border_color(corner_color),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(inset))
                                        .right(px(inset))
                                        .w(arm)
                                        .h(arm)
                                        .border_t_1()
                                        .border_r_1()
                                        .border_color(corner_color),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(inset))
                                        .left(px(inset))
                                        .w(arm)
                                        .h(arm)
                                        .border_b_1()
                                        .border_l_1()
                                        .border_color(corner_color),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(inset))
                                        .right(px(inset))
                                        .w(arm)
                                        .h(arm)
                                        .border_b_1()
                                        .border_r_1()
                                        .border_color(corner_color),
                                )
                            })
                    })
                    .child(
                        div()
                            .id("bottom-panel-hide-btn")
                            .w(px(22.0))
                            .h(px(20.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(Theme::text_secondary())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .tooltip(tree::tooltip(crate::i18n::t("panel-collapse")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom_panel_open = false;
                                this.set_bottom_panel_maximized(false);
                                this.terminal_cwd_menu_open = false;
                                this.bottom_max_hint_started = None;
                                cx.notify();
                            }))
                            .child(icon(Icon::Close)),
                    ),
            )
            .when(cwd_menu_open, |bar| {
                let mut menu = div()
                    .absolute()
                    .top(px(30.0))
                    .right(px(64.0))
                    .min_w(px(220.0))
                    .max_w(px(360.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(Theme::bg_popover())
                    .border_1()
                    .border_color(Theme::border_strong())
                    .shadow_md()
                    .flex()
                    .flex_col();

                for (idx, (label, path)) in candidates.into_iter().enumerate() {
                    let path_str = path.to_string_lossy().into_owned();
                    let label_clone = label.clone();
                    let label = label.display();
                    menu = menu.child(
                        div()
                            .id(("term-cwd-opt", idx))
                            .px(px(10.0))
                            .py(px(5.0))
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.spawn_terminal_tab(
                                    label_clone.clone(),
                                    path.clone(),
                                    Some(window),
                                    cx,
                                );
                            }))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_primary())
                                    .child(SharedString::from(label)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(SharedString::from(path_str)),
                            ),
                    );
                }

                bar.child(gpui::deferred(menu).with_priority(9))
            });

        let body: gpui::AnyElement = match active_tab {
            BottomPanelTab::Terminal => {
                let active_entity = self.terminal_tabs.get(self.terminal_active_tab).cloned();
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .bg(Theme::bg_panel())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .when_some(active_entity, |d, entity| d.child(entity)),
                    )
                    .child(self.render_bottom_right_resize_handle(cx))
                    .child(self.render_terminal_right_list(cx))
                    .into_any_element()
            }
            BottomPanelTab::Spec => div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .overflow_hidden()
                .bg(Theme::bg_panel())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.render_spec_bottom_panel(cx)),
                )
                .child(self.render_bottom_right_resize_handle(cx))
                .child(self.render_spec_right_list(cx))
                .into_any_element(),
            BottomPanelTab::Node => self.render_node_panel(cx),
            BottomPanelTab::UiDesign => self.render_bottom_ui_design_panel(cx),
        };

        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .when(maximized, |d| d.flex_1().min_h_0())
            .when(!maximized, |d| d.flex_none().h(px(self.bottom_panel_height)))
            .when(!maximized, |d| {
                d.child(
                    div()
                        .id("bottom-panel-resize-divider")
                        .h(px(5.0))
                        .w_full()
                        .flex_none()
                        .flex()
                        .items_center()
                        .cursor_row_resize()
                        .group("bottom-res-div")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.bottom_panel_resizing = Some((ev.position.y.into(), init_h));
                            }),
                        )
                        .child(
                            div()
                                .h(px(1.0))
                                .w_full()
                                .bg(Theme::border())
                                .group_hover("bottom-res-div", |s| s.bg(Theme::accent_blue())),
                        ),
                )
            })
            .child(header)
            .child(body)
            .into_any_element()
    }
}
