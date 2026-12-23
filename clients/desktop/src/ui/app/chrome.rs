//! Window chrome: top bar, status bar, left explorer sidebar shell, and bottom Spec panel shell.
use super::*;

impl CodialApp {
    pub(super) fn render_topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dot_color = if self.connected {
            Theme::accent_green()
        } else {
            Theme::accent_red()
        };

        let bar = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .h(px(36.0))
            .px(px(10.0))
            .bg(Theme::bg_topbar())
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .size(px(8.0))
                            .rounded(px(99.0))
                            .bg(Theme::accent_blue()),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(Theme::text_primary())
                            .child("Codial"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .child(div().size(px(7.0)).rounded(px(99.0)).bg(dot_color))
                            .child(if self.connected {
                                "已连接"
                            } else {
                                "未连接"
                            }),
                    )
                    .when(!self.connected, |row| {
                        row.child(
                            div()
                                .id("launch-server-btn")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .bg(Theme::accent_blue())
                                .text_size(px(11.0))
                                .text_color(Theme::primary_fg())
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.trigger_launch_server();
                                    cx.notify();
                                }))
                                .child("启动本机服务端"),
                        )
                    })
                    .when(
                        self.connected && !self.health.as_ref().is_some_and(|h| h.read_only),
                        |r| {
                            r.child(
                                div()
                                    .id("scan")
                                    .px(px(9.))
                                    .py(px(4.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(Theme::bg_selected())
                                    .text_color(Theme::accent_blue())
                                    .text_size(px(12.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.scanning || this.loading {
                                            return;
                                        }
                                        this.scanning = true;
                                        this.status_message = "正在扫描当前工作区…".into();
                                        let client = this.client.clone();
                                        let tx = this.tx.clone();
                                        std::thread::spawn(move || {
                                            let _ = tx.send(AsyncMsg::Scanned(
                                                client
                                                    .scan()
                                                    .map(|_| ())
                                                    .map_err(|e| e.to_string()),
                                            ));
                                        });
                                        cx.notify();
                                    }))
                                    .child(if self.scanning {
                                        "扫描中…"
                                    } else {
                                        "重新扫描"
                                    }),
                            )
                        },
                    )
                    .child(agent::button(
                        "theme",
                        if Theme::dark() {
                            "☀ 日间"
                        } else {
                            "☾ 夜间"
                        },
                        false,
                        cx,
                        |_, _| Theme::toggle(),
                    ))
                    .child(
                        div()
                            .id("devtools-btn")
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.text_color(Theme::accent_blue()))
                            .child("调试")
                            .on_click(cx.listener(|_, _, window, cx| {
                                crate::ui::devtools::toggle(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("refresh-btn")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(Theme::border())
                            .text_size(px(11.0))
                            .text_color(Theme::text_primary())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_refresh();
                                cx.notify();
                            }))
                            .child(if self.loading {
                                "同步中…"
                            } else {
                                "刷新"
                            }),
                    ),
            );

        bar
    }

    pub(super) fn render_statusbar(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(24.0))
            .px(px(10.0))
            .bg(Theme::bg_topbar())
            .border_t_1()
            .border_color(Theme::border())
            .text_size(px(11.0))
            .text_color(Theme::text_muted())
            .child(SharedString::from(self.status_message.clone()))
            .child(SharedString::from(
                self.selected_node_id
                    .clone()
                    .unwrap_or_else(|| "拖拽画布平移 · 点击节点切换中心".into()),
            ))
    }
    /// Unified sidebar collapse/expand icon for both left explorer and right tool pane.
    /// Expanded state shows a solid filled accent-blue sidebar bar; collapsed state shows a muted outline.
    pub(super) fn sidebar_toggle_icon(is_left: bool, expanded: bool) -> gpui::Div {
        let color = if expanded {
            Theme::accent_blue()
        } else {
            Theme::text_muted()
        };
        let mut bar = div().absolute().top(px(0.0)).bottom(px(0.0)).bg(color);
        if expanded {
            bar = bar.w(px(4.0));
            bar = if is_left {
                bar.left(px(0.0))
            } else {
                bar.right(px(0.0))
            };
        } else {
            bar = bar.w(px(1.0));
            bar = if is_left {
                bar.left(px(3.5))
            } else {
                bar.right(px(3.5))
            };
        }
        div()
            .relative()
            .w(px(13.0))
            .h(px(11.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(color)
            .child(bar)
    }

    pub(super) fn render_left_sidebar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let icon_collapse_left = Self::sidebar_toggle_icon(true, true);

        let mut sidebar_header = div()
            .relative()
            .h(px(28.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .px(px(8.0))
            .bg(Theme::bg_panel_header())
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("tree-ws-dropdownbtn")
                            .tooltip(tree::tooltip(self.workspace.as_ref().map(|w| w.root.clone())
                                .filter(|r| !r.is_empty()).unwrap_or_else(|| "新建或打开工作区".into())))
                            .flex_1()
                            .min_w_0()
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .px(px(6.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(if self.workspace_menu_open {
                                Theme::border_active()
                            } else {
                                Theme::border()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                this.project_context_menu = None;
                                cx.notify();
                            }))
                            .child(div().flex_none().text_size(px(10.5)).text_color(Theme::text_muted()).child("工作区"))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .flex_1().min_w_0().truncate()
                                    .child(self.current_workspace_name()),
                            )
                            .child(tree::chevron(self.workspace_menu_open, Theme::text_muted())),
                    )
                    .when(self.can_add_project(), |row| row.child(
                        div().id("ws-add-project-btn").flex_none().w(px(20.)).h(px(20.))
                            .flex().items_center().justify_center().rounded(px(4.))
                            .cursor_pointer().text_size(px(15.)).text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::accent_blue()))
                            .tooltip(tree::tooltip("导入或新建工程"))
                            .on_click(cx.listener(|s, _, _, cx| s.open_directory_form(DirectoryMode::Import, cx)))
                            .child("＋"),
                    ))
                    .child(
                        div()
                            .id("collapse-left-sidebar-btn")
                            .w(px(20.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.left_sidebar_collapsed = true;
                                this.workspace_menu_open = false;
                                this.project_context_menu = None;
                                cx.notify();
                            }))
                            .child(icon_collapse_left),
                    ),
            );

        if self.workspace_menu_open {
            sidebar_header = sidebar_header.child(
                gpui::deferred(
                    self.render_workspace_dropdown_menu(cx)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .with_priority(5),
            );
        }

        div()
            .relative()
            .w(px(self.left_sidebar_width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .bg(Theme::bg_panel())
            .child(sidebar_header)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_project_tree_tab(cx)),
            )
            .when(self.workspace_menu_open, |d| {
                d.child(
                    gpui::deferred(
                        div()
                            .id("tree-menu-dismiss-backdrop")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.workspace_menu_open = false;
                                    cx.notify();
                                }),
                            ),
                    )
                    .with_priority(4),
                )
            })
    }

    pub(super) fn open_bottom_panel(&mut self, tab: BottomPanelTab) {
        self.bottom_panel_open = true;
        self.bottom_panel_tab = tab;
    }

    pub(super) fn render_center_with_bottom_panel(
        &self,
        center_node: &PaneNode,
        center_path: Vec<bool>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mut col = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();

        if !(self.bottom_panel_open && self.bottom_panel_maximized) {
            col = col.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_pane_node(center_node, center_path, cx)),
            );
        }

        if self.bottom_panel_open && !self.bottom_panel_maximized {
            let init_h = self.bottom_panel_height;
            col = col.child(
                div()
                    .id("bottom-panel-divider")
                    .h(px(4.0))
                    .w_full()
                    .flex_none()
                    .cursor_row_resize()
                    .bg(Theme::border())
                    .hover(|s| s.bg(Theme::accent_blue()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.bottom_resizing = Some((ev.position.y.into(), init_h));
                        }),
                    ),
            );
        }

        col.child(self.render_bottom_panel(cx)).into_any_element()
    }

    pub(super) fn render_bottom_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let spec_summary = self.bottom_panel_spec_summary();
        if !self.bottom_panel_open {
            return div()
                .id("bottom-panel-collapsed")
                .h(px(26.0))
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .px(px(10.0))
                .bg(Theme::bg_panel_header())
                .border_t_1()
                .border_color(Theme::border())
                .text_size(px(11.5))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(
                            div()
                                .id("bottom-bar-open-spec")
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_bottom_panel(BottomPanelTab::Spec);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_muted())
                                        .child("▴"),
                                )
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child("Spec"),
                                )
                                .when(!spec_summary.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_muted())
                                            .child(spec_summary.clone()),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .id("bottom-bar-expand-hint")
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bottom_panel_open = true;
                            cx.notify();
                        }))
                        .child("展开"),
                )
                .into_any_element();
        }

        let is_spec = self.bottom_panel_tab == BottomPanelTab::Spec;
        let maximized = self.bottom_panel_maximized;

        let tab_btn = |id: &'static str,
                       label: &'static str,
                       badge: Option<String>,
                       active: bool,
                       tab: BottomPanelTab,
                       cx: &mut Context<Self>| {
            div()
                .id(id)
                .h_full()
                .flex()
                .items_center()
                .gap(px(5.0))
                .px(px(8.0))
                .cursor_pointer()
                .border_b_2()
                .border_color(if active {
                    Theme::accent_blue()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_size(px(11.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    Theme::text_primary()
                } else {
                    Theme::text_secondary()
                })
                .hover(|s| s.text_color(Theme::text_primary()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.bottom_panel_tab = tab;
                    cx.notify();
                }))
                .child(label)
                .when_some(badge, |d, text| {
                    d.child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(Theme::text_muted())
                            .child(text),
                    )
                })
        };

        let header = div()
            .h(px(30.0))
            .w_full()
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
                    .min_w_0()
                    .child(tab_btn(
                        "bottom-tab-spec",
                        "Spec",
                        (!spec_summary.is_empty()).then_some(spec_summary),
                        is_spec,
                        BottomPanelTab::Spec,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("bottom-panel-maximize")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom_panel_maximized = !this.bottom_panel_maximized;
                                cx.notify();
                            }))
                            .child(if maximized { "还原" } else { "最大化" }),
                    )
                    .child(
                        div()
                            .id("bottom-panel-close")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom_panel_open = false;
                                this.bottom_panel_maximized = false;
                                cx.notify();
                            }))
                            .child("收起"),
                    ),
            );

        let body = match self.bottom_panel_tab {
            BottomPanelTab::Spec => self.render_spec_bottom_panel(cx),
        };

        let mut panel = div()
            .id("center-bottom-panel")
            .w_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(Theme::bg_panel())
            .overflow_hidden();

        if maximized {
            panel = panel.flex_1();
        } else {
            panel = panel.flex_none().h(px(self.bottom_panel_height));
        }

        panel
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }
}
