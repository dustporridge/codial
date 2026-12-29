//! Left sidebar project explorer tree, workspace dropdown menu, and interface popover.
use crate::ui::components::{Icon, icon, labeled};
use super::*;

impl CodialApp {
    pub(super) fn render_workspace_dropdown_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut menu = div()
            .absolute()
            .top(px(30.0))
            .left(px(6.0))
            .right(px(6.0))
            .p(px(5.0))
            .rounded(px(6.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .when(self.health.as_ref().is_some_and(|h| !h.read_only), |d| {
                d.child(
                    div()
                        .id("ws-choose-directory")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::accent_blue())
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_directory_form(DirectoryMode::Workspace, cx);
                            cx.notify();
                        }))
                        .child(labeled(Icon::Add, "新建或打开工作区…")),
                )
            })
            .child(div().h(px(1.0)).w_full().my(px(2.0)).bg(Theme::border()));

        if self.workspaces.is_empty() {
            menu = menu.child(
                div()
                    .p(px(8.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .child(crate::i18n::t("sidebar-no-workspaces")),
            );
        } else {
            for (idx, ws) in self.workspaces.iter().enumerate() {
                let path = ws.path.clone();
                let ws_available = ws.has_workspace;
                let rm_id = ws.id.clone();
                let rm_path = ws.path.clone();
                let title = if !ws.has_workspace {
                    format!("{} · 目录或工作区配置缺失", ws.name)
                } else if ws.name.is_empty() {
                    ws.path.clone()
                } else {
                    ws.name.clone()
                };
                let is_current = self
                    .workspace
                    .as_ref()
                    .is_some_and(|cur| cur.root == ws.path);
                let row_group = SharedString::from(format!("ws-row-{idx}"));
                menu = menu.child(
                    div()
                        .id(("ws-item", idx))
                        .group(row_group.clone())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if is_current {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_popover()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if ws_available {
                                this.trigger_switch_workspace(path.clone());
                            } else {
                                this.open_directory_form(DirectoryMode::Workspace, cx);
                                this.directory_error = Some(format!("原工作区不可用，请重新选择目录：{path}"));
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(title)),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(Theme::text_muted())
                                        .truncate()
                                        .child(SharedString::from(ws.path.clone())),
                                ),
                        )
                        .child(
                            div()
                                .id(("ws-rm", idx))
                                .invisible()
                                .group_hover(row_group, |s| s.visible())
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .text_size(px(11.0))
                                .text_color(Theme::text_muted())
                                .hover(|s| {
                                    s.bg(Theme::bg_card()).text_color(Theme::accent_red())
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.trigger_remove_workspace(rm_id.clone(), rm_path.clone());
                                    cx.notify();
                                }))
                                .child(crate::i18n::t("sidebar-delete")),
                        ),
                );
            }
        }
        menu
    }

    pub(super) fn render_project_tree_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .id("project-tree-scroll")
            .track_scroll(&self.tree_scroll)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .px(px(0.0))
            .py(px(2.0))
            .gap(px(0.0))
            .bg(Theme::bg_panel());

        root = root.child(self.workbench_tree(cx));
        for proj in &self.tree {
            let proj_key = format!("proj:{}", proj.project_id);
            let proj_open = self.expanded_nodes.contains(&proj_key);
            let proj_key_click = proj_key.clone();
            let code_proj_id = proj.project_id.clone();
            let code_btn_id = format!("code-view-proj:{}", proj.project_id);
            let code_mode = self.code_view.is_code_mode(&proj.project_id);
            let (proj_pending, proj_tip) = self.project_sync_badge(&proj.project_id);
            let proj_badge_id = format!("proj-pending-badge:{}", proj.project_id);
            let ctx_proj_id = proj.project_id.clone();
            let ctx_proj_name = proj.project_name.clone();

            root = root.child(
                tree::row(0)
                    .id(ElementId::Name(SharedString::from(proj_key.clone())))
                    .when(self.selected_node_id.as_deref() == Some(format!("project:{}", proj.project_id).as_str()), |row| row.bg(Theme::bg_selected()))
                    .cursor_pointer()
                    .tooltip(tree::tooltip(proj.project_name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_expand(proj_key_click.clone());
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.workspace_menu_open = false;
                            this.project_context_menu = Some((
                                ctx_proj_id.clone(),
                                ctx_proj_name.clone(),
                                ev.position,
                            ));
                            cx.notify();
                        }),
                    )
                    .child(tree::chevron(proj_open, Theme::text_muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(SharedString::from(proj.project_name.clone())),
                    )
                    .when(proj_pending > 0, |r| {
                        r.child(
                            div()
                                .id(ElementId::Name(SharedString::from(proj_badge_id)))
                                .flex_none()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(99.0))
                                .bg(Theme::accent_amber())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::primary_fg())
                                .tooltip(tree::tooltip(format!(
                                    "{proj_tip}\n可在 Agent 输入 /codial 同步"
                                )))
                                .child(format!("{proj_pending}")),
                        )
                    })
                    .child(
                        div()
                            .id(ElementId::Name(SharedString::from(code_btn_id)))
                            .flex_none()
                            .w(px(22.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .when(code_mode, |s| s.bg(Theme::bg_selected()))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_selected()))
                            .tooltip(tree::tooltip(if code_mode {
                                crate::tr!("explorer-toggle-arch-view")
                            } else {
                                crate::tr!("explorer-toggle-code-view")
                            }))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_project_code_mode(code_proj_id.clone());
                                cx.notify();
                            }))
                            .child(code_view::code_toggle_icon(if code_mode {
                                Theme::accent_blue()
                            } else {
                                Theme::text_muted()
                            })),
                    ),
            );

            if !proj_open {
                continue;
            }

            if code_mode {
                root = root.child(self.render_project_source_tree(&proj.project_id, cx));
                continue;
            }

            let base = format!("base:{}", proj.project_id);
            root = root.child(self.project_sections(proj, cx));
            if !self.expanded_nodes.contains(&base) {
                continue;
            }
            for cat in &proj.categories {
                let cat_key = format!("cat:{}:{}", proj.project_id, cat.category);
                let cat_open = self.expanded_nodes.contains(&cat_key);
                let cat_key_click = cat_key.clone();
                let cat_color = Theme::layer_color(cat.category);

                root = root.child(
                    tree::row(2)
                        .id(ElementId::Name(SharedString::from(cat_key.clone())))
                        .justify_between()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_expand(cat_key_click.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(tree::chevron(cat_open, cat_color))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_secondary())
                                        .child(Theme::layer_label(cat.category)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .child(format!("{}", cat.units.len())),
                        ),
                );

                if !cat_open {
                    continue;
                }

                for unit in &cat.units {
                    let inspected_base = self
                        .inspected
                        .as_deref()
                        .map(|s| s.split('#').next().unwrap_or(s));
                    let is_selected = inspected_base == Some(unit.unit_id.as_str());
                    let unit_id_click = unit.unit_id.clone();
                    let unit_label_click = unit.label.clone();
                    let method_count = unit.primary_methods.len() + unit.helper_methods.len();
                    let methods_key = format!("unit-methods:{}", unit.unit_id);
                    let methods_open =
                        method_count > 0 && self.expanded_nodes.contains(&methods_key);
                    let methods_key_click = methods_key.clone();

                    let mut row = tree::row(3)
                        .id(ElementId::Name(SharedString::from(format!(
                            "row-{}",
                            unit.unit_id
                        ))))
                        .cursor_pointer()
                        .tooltip(tree::tooltip(unit.label.clone()))
                        .bg(if is_selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_panel()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_node(unit_id_click.clone(), unit_label_click.clone());
                            cx.notify();
                        }))
                        .child(if method_count > 0 {
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "unit-toggle-{}",
                                    unit.unit_id
                                ))))
                                .w(px(14.0))
                                .h(px(18.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_expand(methods_key_click.clone());
                                    cx.notify();
                                }))
                                .child(tree::chevron(methods_open, Theme::text_muted()))
                                .into_any_element()
                        } else {
                            div().w(px(14.0)).flex_none().into_any_element()
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .child(tree::symbol_badge(
                                    if unit.is_interface { "I" } else { "C" },
                                    if unit.is_interface {
                                        Theme::accent_purple()
                                    } else {
                                        Theme::accent_blue()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .text_color(if is_selected {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_primary()
                                        })
                                        .child(SharedString::from(unit.label.clone())),
                                ),
                        );

                let mut right_meta = div().flex().flex_none().items_center().gap(px(5.0));

                // Purple I / I N badge for implemented interfaces, or 无实现 tag
                if !unit.interfaces.is_empty() {
                    let badge_label = if unit.interfaces.len() > 1 {
                        format!("I {}", unit.interfaces.len())
                    } else {
                        "I".to_string()
                    };
                    let owner_id = unit.unit_id.clone();
                    let ifaces = unit.interfaces.clone();
                    right_meta = right_meta.child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!(
                                "iface-badge-{}",
                                unit.unit_id
                            ))))
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::accent_purple_dim())
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::accent_purple())
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.interface_popover = Some(InterfacePopoverState {
                                    owner_unit_id: owner_id.clone(),
                                    interfaces: ifaces.clone(),
                                    active_index: 0,
                                });
                                cx.notify();
                            }))
                            .child(badge_label),
                    );
                } else if unit.unimplemented {
                    right_meta = right_meta.child(
                        div()
                            .px(px(4.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .bg(Theme::bg_card())
                            .text_size(px(9.0))
                            .text_color(Theme::text_muted())
                            .child(crate::i18n::t("sidebar-no-implementation")),
                    );
                }

                if method_count > 0 {
                    right_meta = right_meta.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Theme::text_muted())
                            .child(method_count.to_string()),
                    );
                }

                row = row.child(right_meta);

                root = root.child(
                    row.anchor_scroll(
                        (self.reveal_target.as_ref() == Some(&unit.unit_id))
                            .then(|| self.tree_anchor.clone()),
                    ),
                );

                if methods_open {
                    for m in unit.primary_methods.iter().chain(unit.helper_methods.iter()) {
                        let mid = m.id.clone();
                        let active = self.inspected.as_deref() == Some(mid.as_str());
                        let display = if m.name.contains('(') {
                            m.name.clone()
                        } else {
                            format!("{}()", m.name)
                        };
                        let uid = unit.unit_id.clone();
                        let ulabel = unit.label.clone();
                        let is_helper = m.helper;
                        root = root.child(
                            tree::row(4)
                                .id(ElementId::Name(SharedString::from(format!(
                                    "tree-m-{mid}"
                                ))))
                                .cursor_pointer()
                                .tooltip(tree::tooltip(display.clone()))
                                .when(active, |r| r.bg(Theme::bg_selected()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.focus_method_in_canvas(&uid, &ulabel, &mid);
                                    cx.notify();
                                }))
                                .child(tree::symbol_badge(
                                    "ƒ",
                                    if is_helper {
                                        Theme::text_muted()
                                    } else {
                                        Theme::accent_green()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.0))
                                        .text_color(if active {
                                            Theme::accent_blue()
                                        } else if is_helper {
                                            Theme::text_muted()
                                        } else {
                                            Theme::text_secondary()
                                        })
                                        .child(SharedString::from(display)),
                                )
                                .when(is_helper, |r| {
                                    r.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(9.5))
                                            .text_color(Theme::text_muted())
                                            .child(crate::i18n::t("sidebar-secondary")),
                                    )
                                }),
                        );
                    }
                }
            }
        }
    }

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(Theme::bg_panel())
            .child(root)
            .when_some(self.interface_popover.as_ref(), |d, pop| {
                d.child(
                    div()
                        .absolute()
                        .top(px(44.))
                        .left(px(8.))
                        .right(px(8.))
                        .max_h(gpui::relative(0.80))
                        .id("interface-overlay")
                        .overflow_y_scroll()
                        .occlude()
                        .child(self.render_interface_popover(pop, cx)),
                )
            })
    }

    pub(super) fn render_interface_popover(
        &self,
        pop: &InterfacePopoverState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .mb(px(6.0))
            .rounded(px(6.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::accent_purple());

        if pop.interfaces.len() > 1 {
            let mut tab_row = div().flex().items_center().gap(px(4.0));
            for (idx, iface) in pop.interfaces.iter().enumerate() {
                let active = idx == pop.active_index;
                tab_row = tab_row.child(
                    div()
                        .id(("iface-pop-tab", idx))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if active {
                            Theme::accent_purple_dim()
                        } else {
                            Theme::bg_card()
                        })
                        .text_size(px(10.0))
                        .text_color(if active {
                            Theme::accent_purple()
                        } else {
                            Theme::text_secondary()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = &mut this.interface_popover {
                                p.active_index = idx;
                            }
                            cx.notify();
                        }))
                        .child(SharedString::from(iface.name.clone())),
                );
            }
            card = card.child(tab_row);
        }

        if let Some(iface) = pop.active() {
            let iface_id = iface.interface_id.clone();
            let iface_name = iface.name.clone();
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::accent_purple())
                                    .child("«interface»"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(SharedString::from(iface.name.clone())),
                            ),
                    )
                    .child(
                        div()
                            .id("iface-pop-close")
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_muted())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.interface_popover = None;
                                cx.notify();
                            }))
                            .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                            .child(icon(Icon::Close)),
                    ),
            );

            card = card.child(
                div()
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child(format!("实现类 ({})", iface.implementations.len())),
            );

            for (idx, imp) in iface.implementations.iter().enumerate() {
                let is_cur = imp.unit_id == pop.owner_unit_id;
                let imp_id = imp.unit_id.clone();
                let imp_label = imp.label.clone();
                card = card.child(
                    div()
                        .id(("iface-pop-impl", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if is_cur {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_card()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.inspect_card(&imp_id, true, window, cx);
                            this.select_node(imp_id.clone(), imp_label.clone());
                            this.interface_popover = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Theme::accent_blue())
                                        .child("C"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(imp.label.clone())),
                                ),
                        )
                        .when(is_cur, |r| {
                            r.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::accent_blue())
                                    .child(crate::i18n::t("sidebar-current")),
                            )
                        }),
                );
            }

            if !iface.methods.is_empty() {
                card = card.child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(10.0))
                        .text_color(Theme::text_muted())
                        .child(crate::i18n::t("sidebar-methods")),
                );
                for (index, mname) in iface.methods.iter().enumerate() {
                    let id = format!("{}#{}", iface.interface_id, mname);
                    let label = format!("{}.{}", iface.name, mname);
                    card = card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .pl(px(6.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .id(("declaration", index))
                            .cursor_pointer()
                            .hover(|d| d.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_node(id.clone(), label.clone());
                                cx.notify();
                            }))
                            .child(div().text_color(Theme::accent_green()).child("ƒ"))
                            .child(format!("{mname}()")),
                    );
                }
            }

            card = card.child(
                div()
                    .id("iface-pop-graph-btn")
                    .mt(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(Theme::accent_purple_dim())
                    .text_size(px(11.0))
                    .text_color(Theme::accent_purple())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_node(iface_id.clone(), iface_name.clone());
                        this.interface_popover = None;
                        cx.notify();
                    }))
                    .child(labeled(Icon::External, "查看接口关系图")),
            );
        }

        card
    }
}
