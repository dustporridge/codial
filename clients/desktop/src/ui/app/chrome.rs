//! Window chrome: top bar, status bar, left explorer sidebar shell, and bottom Spec panel shell.
use crate::ui::components::{Icon, glyph, icon};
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
                    )
                    .child(
                        div()
                            .id("topbar-build-version")
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(Theme::border())
                            .text_size(px(10.0))
                            .text_color(Theme::text_muted())
                            .tooltip(tree::tooltip(crate::tr!(
                                "topbar-version-tooltip",
                                version = env!("CARGO_PKG_VERSION"),
                                commit = env!("CODIAL_GIT_HASH")
                            )))
                            .child(env!("CODIAL_BUILD_LABEL")),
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
                            .id("status-docs-dropdown-btn")
                            .h(px(24.0))
                            .px(px(7.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .bg(if self.status_docs_menu_open {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_card()
                            })
                            .border_1()
                            .border_color(if self.status_docs_menu_open {
                                Theme::accent_blue()
                            } else {
                                Theme::border()
                            })
                            .text_size(px(11.0))
                            .text_color(if self.status_docs_menu_open {
                                Theme::accent_blue()
                            } else {
                                Theme::text_primary()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .tooltip(tree::tooltip(crate::tr!("topbar-doc-sync-tooltip")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.status_docs_menu_open = !this.status_docs_menu_open;
                                this.locale_menu_open = false;
                                cx.notify();
                            }))
                            .child(icon(Icon::Spec))
                            .child(crate::tr!("topbar-doc-sync"))
                            .child(icon(Icon::Down)),
                    )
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
                                this.status_docs_menu_open = false;
                                cx.notify();
                            }))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(icon(Icon::Language))
                            .child(crate::i18n::topbar_badge())
                            .child(icon(Icon::Down)),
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

    fn theme_toggle_icon(is_dark: bool, color: gpui::Rgba) -> gpui::Svg {
        glyph(if is_dark { Icon::Sun } else { Icon::Moon }, color)
    }

    pub(super) fn append_status_docs_dropdown(
        &self,
        parent: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let cfg = self.status_docs_auto;
        let editable = self.connected
            && self.has_workspace()
            && self.health.as_ref().is_some_and(|h| !h.read_only);
        let options = [
            (
                "status-doc-opt-ws",
                "workspace",
                crate::tr!("topbar-doc-sync-workspace"),
                crate::tr!("topbar-doc-sync-workspace-desc"),
                cfg.workspace,
            ),
            (
                "status-doc-opt-proj",
                "project",
                crate::tr!("topbar-doc-sync-project"),
                crate::tr!("topbar-doc-sync-project-desc"),
                cfg.project,
            ),
            (
                "status-doc-opt-mod",
                "module",
                crate::tr!("topbar-doc-sync-module"),
                crate::tr!("topbar-doc-sync-module-desc"),
                cfg.module,
            ),
        ];

        let mut menu = div()
            .id("status-docs-dropdown-menu")
            .occlude()
            .absolute()
            .top(px(38.0))
            .right(px(110.0))
            .w(px(248.0))
            .p(px(6.0))
            .rounded(px(6.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(6.0))
                    .py(px(3.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_muted())
                    .child(crate::tr!("topbar-doc-sync-header")),
            );

        for (id, field, title, desc, enabled) in options {
            menu = menu.child(
                div()
                    .id(id)
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .when(editable, |d| d.cursor_pointer().hover(|s| s.bg(Theme::bg_hover())))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if editable {
                            this.toggle_status_doc_auto(field);
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::text_primary())
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .child(desc),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(28.0))
                            .h(px(16.0))
                            .rounded(px(99.0))
                            .p(px(2.0))
                            .bg(if enabled {
                                Theme::accent_blue()
                            } else {
                                Theme::border_strong()
                            })
                            .flex()
                            .items_center()
                            .when(enabled, |d| d.justify_end())
                            .when(!enabled, |d| d.justify_start())
                            .child(
                                div()
                                    .size(px(12.0))
                                    .rounded(px(99.0))
                                    .bg(Theme::primary_fg()),
                            ),
                    ),
            );
        }

        parent
            .child(
                gpui::deferred(
                    div()
                        .id("status-docs-dropdown-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.status_docs_menu_open = false;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.status_docs_menu_open = false;
                                cx.notify();
                            }),
                        ),
                )
                .with_priority(7),
            )
            .child(gpui::deferred(menu).with_priority(8))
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
                            .children(selected.then(|| icon(Icon::Check))),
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

    pub(super) fn render_statusbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel_open = self.bottom_panel_open;
        let panel_tab = self.bottom_panel_tab;
        let term_running = self.has_running_terminal(cx);
        let status_tab_btn = |id: &'static str,
                              tab: BottomPanelTab,
                              label: String,
                              tip: String,
                              dot: Option<gpui::Rgba>,
                              cx: &mut Context<Self>| {
            let active = panel_open && panel_tab == tab;
            div()
                .id(id)
                .h(px(18.0))
                .px(px(6.0))
                .rounded(px(3.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .bg(if active {
                    Theme::bg_selected()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_color(if active {
                    Theme::accent_blue()
                } else {
                    Theme::text_secondary()
                })
                .cursor_pointer()
                .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                .tooltip(tree::tooltip(tip))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.toggle_bottom_panel_tab(tab, window, cx);
                }))
                .when_some(dot, |btn, color| {
                    btn.child(div().size(px(5.5)).rounded(px(99.0)).bg(color))
                })
                .child(icon(match tab {
                    BottomPanelTab::Terminal => Icon::Terminal,
                    BottomPanelTab::Spec => Icon::Spec,
                    BottomPanelTab::Node => Icon::Layers,
                    BottomPanelTab::UiDesign => Icon::Design,
                }))
                .child(SharedString::from(label))
        };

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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(status_tab_btn(
                        "statusbar-terminal-toggle",
                        BottomPanelTab::Terminal,
                        crate::i18n::t("chrome-terminal"),
                        crate::i18n::t("chrome-toggle-terminal"),
                        term_running.then(Theme::accent_green),
                        cx,
                    ))
                    .child(status_tab_btn(
                        "statusbar-spec-toggle",
                        BottomPanelTab::Spec,
                        "Spec".to_owned(),
                        crate::i18n::t("chrome-toggle-spec"),
                        None,
                        cx,
                    ))
                    .child(status_tab_btn(
                        "statusbar-node-toggle",
                        BottomPanelTab::Node,
                        "Node".to_owned(),
                        crate::i18n::t("chrome-toggle-node"),
                        None,
                        cx,
                    ))
                    .child(status_tab_btn(
                        "statusbar-uid-toggle",
                        BottomPanelTab::UiDesign,
                        "UI-D".to_owned(),
                        crate::i18n::t("chrome-toggle-uid"),
                        None,
                        cx,
                    ))
                    .child(
                        div()
                            .pl(px(6.0))
                            .child(SharedString::from(self.status_message.clone())),
                    ),
            )
            .child(SharedString::from(
                self.selected_node_id
                    .clone()
                    .unwrap_or_else(|| crate::tr!("statusbar-default-hint")),
            ))
    }
    /// Unified sidebar collapse/expand icon for both left explorer and right tool pane.
    /// Expanded state shows a solid filled accent-blue sidebar bar; collapsed state shows a muted outline.
    pub(super) fn sidebar_toggle_icon(is_left: bool, expanded: bool) -> gpui::Svg {
        glyph(
            match (is_left, expanded) {
                (true, true) => Icon::LeftClose,
                (true, false) => Icon::LeftOpen,
                (false, true) => Icon::RightClose,
                (false, false) => Icon::RightOpen,
            },
            Theme::text_secondary(),
        )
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
                                .filter(|r| !r.is_empty()).unwrap_or_else(|| crate::i18n::t("chrome-open-workspace"))))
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
                            .child(div().flex_none().text_size(px(10.5)).text_color(Theme::text_muted()).child(crate::i18n::t("chrome-workspace")))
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
                    .when(self.can_add_project(), |row| {
                        row.child(
                            div()
                                .id("ws-add-project-btn")
                                .flex_none()
                                .w(px(20.))
                                .h(px(20.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(15.))
                                .text_color(Theme::text_secondary())
                                .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::accent_blue()))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.open_directory_form(DirectoryMode::Import, cx)
                                }))
                                .tooltip(tree::tooltip(crate::tr!("icon-add-project")))
                                .child(icon(Icon::Add)),
                        )
                    })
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
                            .tooltip(tree::tooltip(crate::tr!("icon-hide-left")))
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
        let stage = div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(self.render_pane_node(center_node, center_path, cx))
            .into_any_element();

        if !self.bottom_panel_open {
            return stage;
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when(!self.bottom_panel_maximized, |col| {
                col.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(stage),
                )
            })
            .child(self.render_bottom_panel_drawer(cx))
            .into_any_element()
    }
}
