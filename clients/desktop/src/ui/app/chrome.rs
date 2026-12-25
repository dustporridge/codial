//! Window chrome: top bar, status bar, left explorer sidebar shell, and bottom Spec panel shell.
use super::*;

impl CodialApp {
    pub(super) fn render_topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dot_color = if self.connected {
            Theme::accent_green()
        } else {
            Theme::accent_red()
        };

        let in_spec = self.canvas_side_pane == Some(CanvasSidePane::Spec);
        let in_design = self.canvas_side_pane == Some(CanvasSidePane::Design);
        let spec_menu_open = self.mode_picker_menu == Some(ModePickerMenu::Spec);
        let design_menu_open = self.mode_picker_menu == Some(ModePickerMenu::Design);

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
                    .when(self.connected && self.has_workspace(), |row| {
                        row.child(
                            div()
                                .id("topbar-mode-spec")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .border_1()
                                .border_color(if in_spec || spec_menu_open {
                                    Theme::accent_blue()
                                } else {
                                    Theme::border()
                                })
                                .bg(if in_spec || spec_menu_open {
                                    Theme::bg_selected()
                                } else {
                                    Theme::bg_card()
                                })
                                .text_size(px(11.5))
                                .font_weight(if in_spec {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if in_spec || spec_menu_open {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_primary()
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_mode_picker(ModePickerMenu::Spec);
                                    cx.notify();
                                }))
                                .child("📐 Spec ▾"),
                        )
                        .child(
                            div()
                                .id("topbar-mode-design")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .border_1()
                                .border_color(if in_design || design_menu_open {
                                    Theme::accent_purple()
                                } else {
                                    Theme::border()
                                })
                                .bg(if in_design || design_menu_open {
                                    Theme::accent_purple_dim()
                                } else {
                                    Theme::bg_card()
                                })
                                .text_size(px(11.5))
                                .font_weight(if in_design {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if in_design || design_menu_open {
                                    Theme::accent_purple()
                                } else {
                                    Theme::text_primary()
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_mode_picker(ModePickerMenu::Design);
                                    cx.notify();
                                }))
                                .child("✦ UI 设计 ▾"),
                        )
                        .child(div().w(px(1.0)).h(px(16.0)).bg(Theme::border()))
                    })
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

    pub(super) fn render_center_with_bottom_panel(
        &self,
        center_node: &PaneNode,
        center_path: Vec<bool>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let center_w_rc = self.canvas_center_width.clone();
        match self.canvas_side_pane {
            None => div()
                .size_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(self.render_pane_node(center_node, center_path, cx))
                .into_any_element(),
            Some(CanvasSidePane::Inspector) => {
                let main_canvas = div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_pane_node(center_node, center_path, cx));
                let init_w = self.canvas_inspector_width;
                let max_w = (self.canvas_center_width.get() - 220.0)
                    .max(260.0)
                    .min(640.0);
                let w = init_w.clamp(240.0, max_w);
                div()
                    .relative()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(
                        canvas(
                            move |b, _, _| center_w_rc.set(b.size.width.into()),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(main_canvas)
                    .child(
                        div()
                            .id("canvas-side-divider")
                            .w(px(4.0))
                            .h_full()
                            .flex_none()
                            .cursor_col_resize()
                            .bg(Theme::border())
                            .hover(|s| s.bg(Theme::accent_blue()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.canvas_side_resizing =
                                        Some((ev.position.x.into(), w, false));
                                }),
                            ),
                    )
                    .child(
                        div()
                            .w(px(w))
                            .h_full()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .bg(Theme::bg_panel())
                            .child(
                                div()
                                    .flex_none()
                                    .h(px(34.0))
                                    .px(px(10.0))
                                    .border_b_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_panel_header())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("节点详情"),
                                    )
                                    .child(
                                        div()
                                            .id("canvas-inspector-close-btn")
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0))
                                            .text_color(Theme::text_muted())
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(Theme::bg_hover())
                                                    .text_color(Theme::text_primary())
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.close_canvas_side_pane();
                                                cx.notify();
                                            }))
                                            .child("×"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(self.render_inspector_panel(0, cx)),
                            ),
                    )
                    .into_any_element()
            }
            Some(CanvasSidePane::Design) => {
                let ratio = self.canvas_design_ratio.clamp(0.40, 0.84);
                let left_flex = (1.0 - ratio).max(0.16);
                div()
                    .relative()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(
                        canvas(
                            move |b, _, _| center_w_rc.set(b.size.width.into()),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .flex_grow(left_flex)
                            .flex_shrink(1.0)
                            .flex_basis(px(0.0))
                            .min_w(px(200.0))
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.render_mode_project_directory(false, cx)),
                    )
                    .child(
                        div()
                            .id("canvas-design-divider")
                            .w(px(4.0))
                            .h_full()
                            .flex_none()
                            .cursor_col_resize()
                            .bg(Theme::border())
                            .hover(|s| s.bg(Theme::accent_blue()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.canvas_side_resizing =
                                        Some((ev.position.x.into(), ratio, true));
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex_grow(ratio)
                            .flex_shrink(1.0)
                            .flex_basis(px(0.0))
                            .min_w(px(320.0))
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.render_design_pane(cx)),
                    )
                    .into_any_element()
            }
            Some(CanvasSidePane::Spec) => {
                let ratio = self.canvas_spec_ratio.clamp(0.40, 0.84);
                let left_flex = (1.0 - ratio).max(0.16);
                let spec_summary = self.bottom_panel_spec_summary();
                div()
                    .relative()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(
                        canvas(
                            move |b, _, _| center_w_rc.set(b.size.width.into()),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .flex_grow(left_flex)
                            .flex_shrink(1.0)
                            .flex_basis(px(0.0))
                            .min_w(px(200.0))
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.render_mode_project_directory(true, cx)),
                    )
                    .child(
                        div()
                            .id("canvas-spec-divider")
                            .w(px(4.0))
                            .h_full()
                            .flex_none()
                            .cursor_col_resize()
                            .bg(Theme::border())
                            .hover(|s| s.bg(Theme::accent_blue()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.canvas_side_resizing =
                                        Some((ev.position.x.into(), ratio, true));
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex_grow(ratio)
                            .flex_shrink(1.0)
                            .flex_basis(px(0.0))
                            .min_w(px(360.0))
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .bg(Theme::bg_panel())
                            .child(
                                div()
                                    .flex_none()
                                    .h(px(36.0))
                                    .px(px(12.0))
                                    .border_b_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_panel_header())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(2.0))
                                                    .rounded(px(4.0))
                                                    .bg(Theme::bg_selected())
                                                    .text_color(Theme::accent_blue())
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child("📐 Spec 模式"),
                                            )
                                            .when(!spec_summary.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_secondary())
                                                        .truncate()
                                                        .child(spec_summary),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("spec-pane-exit-btn")
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(Theme::border())
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_secondary())
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(Theme::bg_hover())
                                                    .text_color(Theme::text_primary())
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.exit_spec_mode();
                                                cx.notify();
                                            }))
                                            .child("退出 Spec"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(self.render_spec_bottom_panel(cx)),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    /// Unified left project canvas directory for Spec / UI Design modes:
    /// Top bar holds the Exit Mode button + project scope selector;
    /// Below lists selected projects top-to-bottom with their module cards.
    fn render_mode_project_directory(
        &self,
        is_spec: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let selected_pids: Vec<String> = if is_spec {
            self.spec_mode
                .as_ref()
                .map(|sm| sm.project_ids.clone())
                .unwrap_or_default()
        } else {
            self.ui_design
                .design_mode
                .as_ref()
                .map(|dm| vec![dm.project_id.clone()])
                .unwrap_or_default()
        };

        let active_design_mod = self
            .ui_design
            .design_mode
            .as_ref()
            .and_then(|dm| dm.selected_module_id.as_deref());
        let selected_node = self.selected_node_id.as_deref();

        let top_exit_bar = div()
            .flex_none()
            .h(px(36.0))
            .px(px(10.0))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel_header())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .id("mode-dir-exit-btn")
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_card())
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_primary())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_spec {
                            this.exit_spec_mode();
                        } else {
                            this.exit_design_mode();
                        }
                        cx.notify();
                    }))
                    .child(if is_spec {
                        "← 退出 Spec"
                    } else {
                        "← 退出设计"
                    }),
            )
            .child(
                div()
                    .id("mode-dir-change-projects")
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .text_size(px(10.5))
                    .text_color(Theme::text_secondary())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::accent_blue()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_mode_picker(if is_spec {
                            ModePickerMenu::Spec
                        } else {
                            ModePickerMenu::Design
                        });
                        cx.notify();
                    }))
                    .child(format!("{} 工程 ▾", selected_pids.len())),
            );

        let mut list = div()
            .id("mode-project-dir-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(10.0));

        if selected_pids.is_empty() {
            list = list.child(
                div()
                    .p(px(12.0))
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child("尚未选择工程，请点击右上角选择工程。"),
            );
        } else {
            for pid in &selected_pids {
                let pname = self
                    .tree
                    .iter()
                    .find(|p| &p.project_id == pid)
                    .map(|p| p.project_name.clone())
                    .unwrap_or_else(|| pid.clone());
                let modules: Vec<_> = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .filter(|m| &m.project_id == pid)
                    .collect();
                let proj_selected =
                    is_spec && selected_node == Some(format!("project:{pid}").as_str());
                let pid_hdr = pid.clone();

                let mut proj_card = div()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if proj_selected {
                        Theme::accent_blue()
                    } else {
                        Theme::border()
                    })
                    .bg(Theme::bg_panel())
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .id(SharedString::from(format!("mode-dir-proj-{pid}")))
                            .px(px(10.0))
                            .py(px(7.0))
                            .border_b_1()
                            .border_color(Theme::border())
                            .bg(if proj_selected {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_panel_header()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if is_spec {
                                    this.selected_node_id = Some(format!("project:{pid_hdr}"));
                                    this.specs.pane_mode = "docs";
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if proj_selected {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(pname),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{} 模块", modules.len())),
                            ),
                    );

                let mut mods_col = div().p(px(6.0)).flex().flex_col().gap(px(5.0));
                if modules.is_empty() {
                    mods_col = mods_col.child(
                        div()
                            .px(px(6.0))
                            .py(px(4.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_muted())
                            .child("暂无模块"),
                    );
                } else {
                    for m in modules {
                        let mid = m.id.clone();
                        let mname = m.name.clone();
                        let badge_text = if is_spec {
                            format!("{} 链", m.chain_ids.len())
                        } else {
                            let c = self.ui_components_for_scope(pid, Some(&mid)).len();
                            format!("{c} 组件")
                        };
                        let is_sel = if is_spec {
                            selected_node == Some(format!("module:{mid}").as_str())
                        } else {
                            active_design_mod == Some(mid.as_str())
                        };
                        let pid_c = pid.clone();
                        let mid_c = mid.clone();
                        mods_col = mods_col.child(
                            div()
                                .id(SharedString::from(format!("mode-dir-mod-{pid}-{mid}")))
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(5.0))
                                .border_1()
                                .border_color(if is_sel {
                                    if is_spec {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::accent_purple()
                                    }
                                } else {
                                    Theme::border()
                                })
                                .bg(if is_sel {
                                    if is_spec {
                                        Theme::bg_selected()
                                    } else {
                                        Theme::accent_purple_dim()
                                    }
                                } else {
                                    Theme::bg_card()
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if is_spec {
                                        this.selected_node_id = Some(format!("module:{mid_c}"));
                                    } else {
                                        this.select_design_module(&pid_c, &mid_c);
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(if is_sel {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if is_sel {
                                            if is_spec {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::accent_purple()
                                            }
                                        } else {
                                            Theme::text_primary()
                                        })
                                        .truncate()
                                        .child(mname),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_muted())
                                        .child(badge_text),
                                ),
                        );
                    }
                }
                proj_card = proj_card.child(mods_col);
                list = list.child(proj_card);
            }
        }

        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(Theme::bg_canvas())
            .overflow_hidden()
            .child(top_exit_bar)
            .child(list)
            .into_any_element()
    }

    pub(super) fn render_mode_picker_popover(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let menu = self.mode_picker_menu?;
        let is_spec = menu == ModePickerMenu::Spec;
        let in_current_mode = match menu {
            ModePickerMenu::Spec => self.canvas_side_pane == Some(CanvasSidePane::Spec),
            ModePickerMenu::Design => self.canvas_side_pane == Some(CanvasSidePane::Design),
        };
        let all_projects: Vec<(String, String, usize)> = self
            .tree
            .iter()
            .map(|p| {
                let mcnt = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .filter(|m| m.project_id == p.project_id)
                    .count();
                (p.project_id.clone(), p.project_name.clone(), mcnt)
            })
            .collect();

        let mut rows = div()
            .id("mode-picker-proj-list")
            .max_h(px(260.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(3.0));

        if all_projects.is_empty() {
            rows = rows.child(
                div()
                    .px(px(8.0))
                    .py(px(10.0))
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child("当前工作区暂无工程，请先导入工程。"),
            );
        } else {
            for (pid, pname, mcnt) in &all_projects {
                let pid_c = pid.clone();
                let pname_c = pname.clone();
                if is_spec {
                    let checked = self.spec_picker_selection.contains(pid);
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("mode-pick-spec-{pid}")))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(5.0))
                            .bg(if checked {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_panel()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(pos) = this
                                    .spec_picker_selection
                                    .iter()
                                    .position(|x| x == &pid_c)
                                {
                                    this.spec_picker_selection.remove(pos);
                                } else {
                                    this.spec_picker_selection.push(pid_c.clone());
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(if checked {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .child(if checked { "☑" } else { "☐" }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child(pname.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{mcnt} 模块")),
                            ),
                    );
                } else {
                    let is_active = self
                        .ui_design
                        .design_mode
                        .as_ref()
                        .is_some_and(|dm| &dm.project_id == pid);
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("mode-pick-design-{pid}")))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(5.0))
                            .bg(if is_active {
                                Theme::accent_purple_dim()
                            } else {
                                Theme::bg_panel()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.enter_design_mode(pid_c.clone(), pname_c.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(if is_active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_active {
                                        Theme::accent_purple()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(pname.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{mcnt} 模块 →")),
                            ),
                    );
                }
            }
        }

        let sel_count = self.spec_picker_selection.len();
        let all_ids_btn: Vec<String> = all_projects.iter().map(|(id, _, _)| id.clone()).collect();

        let card = div()
            .id("mode-picker-card")
            .absolute()
            .top(px(40.0))
            .right(px(160.0))
            .w(px(290.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(if is_spec {
                                "📐 Spec 模式 · 选择工程"
                            } else {
                                "✦ UI 设计模式 · 选择工程"
                            }),
                    )
                    .when(is_spec && !all_projects.is_empty(), |d| {
                        d.child(
                            div()
                                .id("mode-pick-spec-all")
                                .text_size(px(10.5))
                                .text_color(Theme::accent_blue())
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.spec_picker_selection.len() == all_ids_btn.len() {
                                        this.spec_picker_selection.clear();
                                    } else {
                                        this.spec_picker_selection = all_ids_btn.clone();
                                    }
                                    cx.notify();
                                }))
                                .child(if sel_count == all_projects.len() {
                                    "清空"
                                } else {
                                    "全选"
                                }),
                        )
                    }),
            )
            .child(rows)
            .when(is_spec, |d| {
                d.child(
                    div()
                        .id("mode-pick-spec-enter")
                        .w_full()
                        .py(px(6.0))
                        .rounded(px(5.0))
                        .bg(Theme::accent_blue())
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::rgb(0xffffff))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            let ids = this.spec_picker_selection.clone();
                            this.enter_spec_mode(ids);
                            cx.notify();
                        }))
                        .child(if sel_count > 0 {
                            format!("进入 Spec 模式 ({sel_count} 个工程)")
                        } else {
                            "进入 Spec 模式 (全部工程)".to_string()
                        }),
                )
            })
            .when(in_current_mode, |d| {
                d.child(
                    div()
                        .id("mode-pick-exit-current")
                        .w_full()
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(Theme::border())
                        .text_size(px(11.0))
                        .text_color(Theme::text_secondary())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mode_picker_menu = None;
                            if is_spec {
                                this.exit_spec_mode();
                            } else {
                                this.exit_design_mode();
                            }
                            cx.notify();
                        }))
                        .child(if is_spec {
                            "退出 Spec 模式"
                        } else {
                            "退出 UI 设计模式"
                        }),
                )
            });

        Some(
            div()
                .id("mode-picker-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.mode_picker_menu = None;
                        cx.notify();
                    }),
                )
                .child(card)
                .into_any_element(),
        )
    }
}
