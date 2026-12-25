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
                            .child(if !self.connected {
                                crate::tr!("topbar-disconnected")
                            } else if self.loading {
                                crate::tr!("topbar-syncing")
                            } else {
                                crate::tr!("topbar-connected")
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
                                .child(crate::tr!("topbar-launch-server")),
                        )
                    })
                    .child(
                        div()
                            .id("locale-dropdown-btn")
                            .h(px(24.0))
                            .px(px(7.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .bg(if self.locale_menu_open {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_card()
                            })
                            .border_1()
                            .border_color(if self.locale_menu_open {
                                Theme::accent_blue()
                            } else {
                                Theme::border()
                            })
                            .text_size(px(11.0))
                            .text_color(if self.locale_menu_open {
                                Theme::accent_blue()
                            } else {
                                Theme::text_primary()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .tooltip(tree::tooltip(crate::tr!("topbar-locale-tooltip")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.locale_menu_open = !this.locale_menu_open;
                                cx.notify();
                            }))
                            .child(crate::i18n::topbar_badge()),
                    )
                    .child(
                        div()
                            .id("theme-toggle-btn")
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(Theme::border())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .tooltip(tree::tooltip(if Theme::dark() {
                                crate::tr!("topbar-theme-light")
                            } else {
                                crate::tr!("topbar-theme-dark")
                            }))
                            .on_click(cx.listener(|_, _, _, cx| {
                                Theme::toggle();
                                cx.notify();
                            }))
                            .child(Self::theme_toggle_icon(Theme::dark(), Theme::text_primary())),
                    ),
            );

        bar
    }

    /// Crisp 14x14 vector sun (shown in dark mode to switch to light) or crescent moon (shown in light mode).
    fn theme_toggle_icon(is_dark: bool, color: gpui::Rgba) -> gpui::Canvas<()> {
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let x = f32::from(bounds.origin.x);
                let y = f32::from(bounds.origin.y);
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let cx = x + w * 0.5;
                let cy = y + h * 0.5;
                let mut pb = gpui::PathBuilder::stroke(px(1.25));
                if is_dark {
                    // Sun: center circle (12-segment polygon) + 8 short rays.
                    let r = w * 0.21;
                    for i in 0..=12 {
                        let a = (i as f32) * std::f32::consts::TAU / 12.0;
                        let pt = gpui::point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                        if i == 0 {
                            pb.move_to(pt);
                        } else {
                            pb.line_to(pt);
                        }
                    }
                    let r_in = w * 0.33;
                    let r_out = w * 0.44;
                    for i in 0..8 {
                        let a = (i as f32) * std::f32::consts::TAU / 8.0;
                        pb.move_to(gpui::point(
                            px(cx + r_in * a.cos()),
                            px(cy + r_in * a.sin()),
                        ));
                        pb.line_to(gpui::point(
                            px(cx + r_out * a.cos()),
                            px(cy + r_out * a.sin()),
                        ));
                    }
                } else {
                    // Crescent moon: outer arc + inner cutout arc.
                    let r = w * 0.38;
                    let start = -0.35 * std::f32::consts::PI;
                    let end = 0.85 * std::f32::consts::PI;
                    let steps = 14;
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32;
                        let a = start + (end - start) * t;
                        let pt = gpui::point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                        if i == 0 {
                            pb.move_to(pt);
                        } else {
                            pb.line_to(pt);
                        }
                    }
                    let icx = cx + w * 0.16;
                    let icy = cy - h * 0.12;
                    let ir = w * 0.30;
                    let istart = 0.72 * std::f32::consts::PI;
                    let iend = -0.22 * std::f32::consts::PI;
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32;
                        let a = istart + (iend - istart) * t;
                        pb.line_to(gpui::point(px(icx + ir * a.cos()), px(icy + ir * a.sin())));
                    }
                    pb.close();
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .w(px(14.0))
        .h(px(14.0))
    }

    pub(super) fn append_locale_dropdown(
        &self,
        parent: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use crate::i18n::{ActiveLocale, LocalePref};
        let current = crate::i18n::pref();
        let sys_label = match crate::i18n::locale::detect_system_locale() {
            ActiveLocale::ZhCn => crate::tr!("locale-name-system-zh"),
            ActiveLocale::EnUs => crate::tr!("locale-name-system-en"),
        };
        let options = [
            ("locale-opt-sys", LocalePref::System, sys_label),
            ("locale-opt-zh", LocalePref::ZhCn, crate::tr!("locale-name-zh")),
            ("locale-opt-en", LocalePref::EnUs, crate::tr!("locale-name-en")),
        ];

        let mut menu = div()
            .id("locale-dropdown-menu")
            .occlude()
            .absolute()
            .top(px(38.0))
            .right(px(42.0))
            .min_w(px(164.0))
            .p(px(4.0))
            .rounded(px(6.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        for (id, pref_opt, label) in options {
            let selected = current == pref_opt;
            menu = menu.child(
                div()
                    .id(id)
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(if selected {
                        Theme::bg_selected()
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        crate::i18n::set_pref(pref_opt);
                        let chosen = crate::i18n::pref_display_name();
                        this.status_message =
                            crate::tr!("statusbar-locale-switched", label = chosen);
                        this.locale_menu_open = false;
                        window.set_window_title(&crate::tr!("app-title"));
                        this.sync_ui_design_locale();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if selected {
                                Theme::accent_blue()
                            } else {
                                Theme::text_primary()
                            })
                            .child(label),
                    )
                    .child(
                        div()
                            .w(px(12.0))
                            .text_size(px(11.0))
                            .text_color(Theme::accent_blue())
                            .child(if selected { "✓" } else { "" }),
                    ),
            );
        }

        parent
            .child(
                gpui::deferred(
                    div()
                        .id("locale-dropdown-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.locale_menu_open = false;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.locale_menu_open = false;
                                cx.notify();
                            }),
                        ),
                )
                .with_priority(8),
            )
            .child(gpui::deferred(menu).with_priority(9))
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
                    .unwrap_or_else(|| crate::tr!("statusbar-default-hint")),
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
        let tr_vals = self.mode_transition_values();
        let effective_pane = self
            .canvas_side_pane
            .or_else(|| tr_vals.and_then(|(_, _, ex)| ex));

        match effective_pane {
            None => div()
                .size_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(self.render_pane_node(center_node, center_path, cx))
                .into_any_element(),
            Some(CanvasSidePane::Design) => {
                let animating = tr_vals.is_some();
                let ratio = tr_vals
                    .map(|(_, sr, _)| sr.clamp(0.01, 0.84))
                    .unwrap_or_else(|| self.canvas_design_ratio.clamp(0.40, 0.84));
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
                            .when(!animating, |d| d.min_w(px(200.0)))
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.render_mode_project_directory(false, cx)),
                    )
                    .child(
                        div()
                            .id("canvas-design-divider")
                            .w(px(5.0))
                            .h_full()
                            .flex_none()
                            .flex()
                            .justify_center()
                            .cursor_col_resize()
                            .group("design-div")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.canvas_side_resizing =
                                        Some((ev.position.x.into(), ratio, true));
                                }),
                            )
                            .child(
                                div()
                                    .w(px(1.0))
                                    .h_full()
                                    .bg(Theme::border())
                                    .group_hover("design-div", |s| s.bg(Theme::accent_blue())),
                            ),
                    )
                    .child(
                        div()
                            .flex_grow(ratio)
                            .flex_shrink(1.0)
                            .flex_basis(px(0.0))
                            .when(!animating, |d| d.min_w(px(320.0)))
                            .min_h_0()
                            .overflow_hidden()
                            .child(if animating {
                                div()
                                    .size_full()
                                    .bg(Theme::bg_stage())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_muted())
                                    .child("✦ UI 设计模式")
                                    .into_any_element()
                            } else {
                                self.render_design_pane(cx)
                            }),
                    )
                    .into_any_element()
            }
            Some(CanvasSidePane::Spec) => {
                let animating = tr_vals.is_some();
                let ratio = tr_vals
                    .map(|(_, sr, _)| sr.clamp(0.01, 0.84))
                    .unwrap_or_else(|| self.canvas_spec_ratio.clamp(0.40, 0.84));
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
                            .when(!animating, |d| d.min_w(px(200.0)))
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.render_mode_project_directory(true, cx)),
                    )
                    .child(
                        div()
                            .id("canvas-spec-divider")
                            .w(px(5.0))
                            .h_full()
                            .flex_none()
                            .flex()
                            .justify_center()
                            .cursor_col_resize()
                            .group("spec-div")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.canvas_side_resizing =
                                        Some((ev.position.x.into(), ratio, true));
                                }),
                            )
                            .child(
                                div()
                                    .w(px(1.0))
                                    .h_full()
                                    .bg(Theme::border())
                                    .group_hover("spec-div", |s| s.bg(Theme::accent_blue())),
                            ),
                    )
                    .child(
                        div()
                            .flex_grow(ratio)
                            .flex_shrink(1.0)
                            .flex_basis(px(0.0))
                            .when(!animating, |d| d.min_w(px(360.0)))
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .bg(Theme::bg_stage())
                            .child(
                                div()
                                    .flex_none()
                                    .h(px(36.0))
                                    .px(px(12.0))
                                    .border_b_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_stage())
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
                .map(|dm| dm.project_ids.clone())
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
                let expanded = self.mode_dir_expanded_projects.contains(pid);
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
                            .when(expanded, |d| d.border_b_1().border_color(Theme::border()))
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
                                if !this.mode_dir_expanded_projects.remove(&pid_hdr) {
                                    this.mode_dir_expanded_projects.insert(pid_hdr.clone());
                                }
                                if is_spec {
                                    this.selected_node_id = Some(format!("project:{pid_hdr}"));
                                    this.specs.pane_mode = "docs";
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_muted())
                                            .child(if expanded { "▾" } else { "▸" }),
                                    )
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
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{} 模块", modules.len())),
                            ),
                    );

                if expanded {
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
                }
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

        let current_sel: &[String] = if is_spec {
            &self.spec_picker_selection
        } else {
            &self.design_picker_selection
        };
        let sel_count = current_sel.len();
        let accent = if is_spec {
            Theme::accent_blue()
        } else {
            Theme::accent_purple()
        };
        let accent_bg = if is_spec {
            Theme::bg_selected()
        } else {
            Theme::accent_purple_dim()
        };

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
                let checked = current_sel.contains(pid);
                rows = rows.child(
                    div()
                        .id(SharedString::from(format!("mode-pick-item-{pid}")))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(5.0))
                        .bg(if checked { accent_bg } else { Theme::bg_panel() })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let target = if is_spec {
                                &mut this.spec_picker_selection
                            } else {
                                &mut this.design_picker_selection
                            };
                            if let Some(pos) = target.iter().position(|x| x == &pid_c) {
                                target.remove(pos);
                            } else {
                                target.push(pid_c.clone());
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
                                            accent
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
            }
        }

        let all_ids_btn: Vec<String> = all_projects.iter().map(|(id, _, _)| id.clone()).collect();

        let card = div()
            .id("mode-picker-card")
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
                    .when(!all_projects.is_empty(), |d| {
                        d.child(
                            div()
                                .id("mode-pick-toggle-all")
                                .text_size(px(10.5))
                                .text_color(accent)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let target = if is_spec {
                                        &mut this.spec_picker_selection
                                    } else {
                                        &mut this.design_picker_selection
                                    };
                                    if target.len() == all_ids_btn.len() {
                                        target.clear();
                                    } else {
                                        *target = all_ids_btn.clone();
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
            .child(
                div()
                    .id("mode-pick-confirm-enter")
                    .w_full()
                    .py(px(6.0))
                    .rounded(px(5.0))
                    .bg(accent)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui::rgb(0xffffff))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_spec {
                            let ids = this.spec_picker_selection.clone();
                            this.enter_spec_mode(ids);
                        } else {
                            let ids = this.design_picker_selection.clone();
                            this.enter_design_mode_projects(ids);
                        }
                        cx.notify();
                    }))
                    .child(if is_spec {
                        if sel_count > 0 {
                            format!("确认进入 Spec 模式 ({sel_count} 个工程)")
                        } else {
                            "确认进入 Spec 模式 (全部工程)".to_string()
                        }
                    } else if sel_count > 0 {
                        format!("确认进入 UI 设计模式 ({sel_count} 个工程)")
                    } else {
                        "确认进入 UI 设计模式 (全部工程)".to_string()
                    }),
            )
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

        let left_offset = if self.left_sidebar_collapsed {
            40.0
        } else {
            self.left_sidebar_width + 16.0
        };
        Some(
            div()
                .id("mode-picker-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_start()
                .pt(px(110.0))
                .pl(px(left_offset))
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
