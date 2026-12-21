use super::*;
use super::{agent::button, specs::inspector::Selection};
use crate::api::types::{BusinessModule, Feature};
use std::collections::HashSet;

impl CodialApp {
    pub(super) fn render_inspector_panel(
        &self,
        _tab: u64,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(self.node_structure(cx))
            .into_any_element()
    }

    fn inspector_list_section(
        &self,
        section_id: &str,
        title: String,
        right_action: Option<gpui::AnyElement>,
        content: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let key = "insp:section:list:closed";
        let open = !self.expanded_nodes.contains(key);
        let note_open = !self.expanded_nodes.contains("insp:section:note:closed");
        let bar = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .px(px(12.))
            .py(px(6.))
            .bg(Theme::bg_panel_header())
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .id(SharedString::from(format!("insp-toggle-list-{section_id}")))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.toggle_expand(key.to_owned());
                        cx.notify();
                    }))
                    .child(tree::chevron(open, Theme::text_muted()))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(title),
                    ),
            )
            .when_some(right_action, |d, action| {
                d.child(
                    div()
                        .flex_none()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(action),
                )
            });

        let mut section = div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!open || note_open, |d| d.flex_none())
            .when(open && !note_open, |d| d.flex_1().min_h_0())
            .child(bar);

        if open {
            section = section.child(
                content
                    .when(note_open, |d| d.max_h(px(220.)))
                    .when(!note_open, |d| d.flex_1().min_h_0())
                    .overflow_y_scroll()
                    .px(px(10.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .flex()
                    .flex_col()
                    .gap(px(3.)),
            );
        }
        section
    }

    /// Renders the 4-tier bidirectional lineage & detail inspector for any selected
    /// Class (CodeUnit), FeatureChain, BusinessModule, or BusinessDomain.
    fn node_structure(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        // 1) Class / Method inspected
        if let Some(inspected_id) = self.inspected.as_deref() {
            let base_id = inspected_id.split('#').next().unwrap_or(inspected_id);
            let detail = self.unit_detail_cache.get(base_id);
            let unit_label = detail
                .and_then(|d| d.unit.as_ref())
                .map(|u| u.display_name().to_string())
                .unwrap_or_else(|| base_id.rsplit(':').next().unwrap_or(base_id).to_owned());
            let crumb = self.unit_breadcrumb(base_id, &unit_label, cx);
            let methods = self.unit_methods_box(inspected_id, detail, cx);
            return div()
                .id(SharedString::from(format!("inspector-unit-{base_id}")))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .size_full()
                .bg(Theme::bg_panel())
                .child(div().px(px(12.)).pt(px(10.)).child(crumb))
                .when(methods.is_none(), |d| {
                    d.child(render_inspector_body(Some(inspected_id), detail))
                })
                .when_some(methods, |d, m| {
                    d.child(div().flex_none().px(px(12.)).pb(px(14.)).child(m))
                })
                .into_any_element();
        }

        let project = match self.inspector_selection() {
            Selection::Module(_) => return self.module_inspector(cx).into_any_element(),
            Selection::Domain(did) => {
                if let Some(domain) = self
                    .facts
                    .workbench
                    .as_ref()
                    .and_then(|wb| wb.business_domains.iter().find(|d| d.id == did))
                {
                    return self.domain_inspector(domain, cx).into_any_element();
                }
                return specs::hint("业务域已变更，请重新选择")
                    .p(px(12.))
                    .into_any_element();
            }
            Selection::Empty => {
                return specs::hint("选择工程或项目工作台查看详情")
                    .p(px(12.))
                    .into_any_element();
            }
            Selection::Project(id) => Some(id),
            _ => None,
        };

        let writable = self.health.as_ref().is_some_and(|h| !h.read_only);
        let (title_bar, list_section) = if let Some(pid) = project.as_deref() {
            let name = self
                .tree
                .iter()
                .find(|p| p.project_id == pid)
                .map(|p| p.project_name.as_str())
                .unwrap_or(pid);
            let plan_pid = pid.to_owned();
            let plan_name = name.to_owned();
            let mods: Vec<_> = self
                .facts
                .domains
                .domains
                .iter()
                .filter(|m| m.project_id == pid)
                .collect();
            let mut list_scroll = div().id(SharedString::from(format!("insp-proj-mods-{pid}")));
            if mods.is_empty() {
                list_scroll = list_scroll.child(
                    div()
                        .px(px(4.))
                        .py(px(2.))
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无业务模块"),
                );
            } else {
                for m in &mods {
                    let (id, proj_id) = (m.id.clone(), pid.to_owned());
                    let chain_count = m.chain_ids.len();
                    let chosen = self.board.project_module_highlighted(pid, &m.id);
                    list_scroll = list_scroll.child(
                        div()
                            .id(SharedString::from(format!("overview-mod-{id}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .px(px(6.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when(chosen, |s| s.bg(Theme::bg_selected()))
                            .when(!chosen, |s| s.hover(|s| s.bg(Theme::bg_hover())))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.board.toggle_project_module(&proj_id, &id);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().text_color(Theme::accent_blue()).child("◆"))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(if chosen {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_primary()
                                            })
                                            .child(m.name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{chain_count} 链路")),
                            ),
                    );
                }
            }
            let title_bar = div()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(Theme::border())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child(format!("工程 · {name}")),
                )
                .when(writable, |el| {
                    el.child(button(
                        format!("proj-classify-{pid}"),
                        "✦ 分类",
                        false,
                        cx,
                        move |s, cx| {
                            s.start_project_plan(plan_pid.clone(), plan_name.clone(), cx);
                        },
                    ))
                });
            let list_section = self.inspector_list_section(
                "project",
                format!("模块清单 ({})", mods.len()),
                None,
                list_scroll,
                cx,
            );
            (title_bar, list_section)
        } else {
            let domains = self
                .boards
                .view
                .as_ref()
                .map(|wb| wb.business_domains.as_slice())
                .unwrap_or(&[]);
            let mut list_scroll = div().id("insp-ws-domains");
            if domains.is_empty() {
                list_scroll = list_scroll.child(
                    div()
                        .px(px(4.))
                        .py(px(2.))
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无业务域"),
                );
            } else {
                for dom in domains {
                    let did = dom.id.clone();
                    let dname = dom.name.clone();
                    let mem_count = dom.members.len();
                    let chosen = self.board.domain_highlighted(&dom.id);
                    list_scroll = list_scroll.child(
                        div()
                            .id(SharedString::from(format!("overview-dom-{did}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .px(px(6.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when(chosen, |s| s.bg(Theme::bg_selected()))
                            .when(!chosen, |s| s.hover(|s| s.bg(Theme::bg_hover())))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.board.toggle_domain(&did);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().text_color(Theme::accent_purple()).child("◇"))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(if chosen {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_primary()
                                            })
                                            .child(dname),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{mem_count} 模块")),
                            ),
                    );
                }
            }
            let has_projects = self
                .boards
                .view
                .as_ref()
                .is_some_and(|wb| !wb.projects.is_empty());
            let title_bar = div()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(Theme::border())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child(format!("项目总览 · {}", self.active_board_name())),
                )
                .when(writable && has_projects, |el| {
                    el.child(button(
                        "board-plan-btn",
                        "✦ 规划",
                        false,
                        cx,
                        |s, cx| {
                            s.start_full_plan(cx);
                        },
                    ))
                });
            let list_section = self.inspector_list_section(
                "workbench",
                format!("业务域清单 ({})", domains.len()),
                None,
                list_scroll,
                cx,
            );
            (title_bar, list_section)
        };

        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(title_bar)
            .child(list_section)
            .child(self.inspector_note_section(cx))
            .into_any_element()
    }

    fn unit_breadcrumb(
        &self,
        base_id: &str,
        unit_label: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut features: Vec<(&Feature, &'static str)> = Vec::new();
        for fc in &self.facts.functional_chains {
            let role = if fc.anchor_unit_id == base_id {
                Some("锚点")
            } else if fc.unit_ids.iter().any(|u| u == base_id) {
                Some("核心")
            } else {
                None
            };
            if let Some(r) = role {
                features.push((fc, r));
            }
        }

        // Collect all owning modules, prioritizing active context -> anchor -> feature count.
        let mut mod_scores: Vec<(&BusinessModule, bool, usize)> = Vec::new();
        let mut seen_mods = HashSet::new();
        for (fc, role) in &features {
            if let Some(m) = self.facts.domains.domains.iter().find(|m| {
                m.project_id == fc.project_id
                    && m.chain_ids
                        .iter()
                        .any(|r| r.chain_id == fc.id && r.belong != "secondary")
            }) {
                if seen_mods.insert(m.id.as_str()) {
                    let is_anchor = *role == "锚点";
                    let count = features
                        .iter()
                        .filter(|(f, _)| {
                            f.project_id == m.project_id
                                && m.chain_ids
                                    .iter()
                                    .any(|r| r.chain_id == f.id && r.belong != "secondary")
                        })
                        .count();
                    mod_scores.push((m, is_anchor, count));
                }
            }
        }
        let ctx_mod = self
            .selected_node_id
            .as_deref()
            .and_then(|s| s.strip_prefix("module:"));
        mod_scores.sort_by(|a, b| {
            let a_ctx = ctx_mod == Some(a.0.id.as_str());
            let b_ctx = ctx_mod == Some(b.0.id.as_str());
            b_ctx
                .cmp(&a_ctx)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
        });
        let modules: Vec<&BusinessModule> = mod_scores.into_iter().map(|x| x.0).collect();

        // Collect all owning domains, prioritizing active context -> core role -> support role.
        let mut dom_scores: Vec<(&crate::api::types::BusinessDomain, String)> = Vec::new();
        let mut seen_doms = HashSet::new();
        for m in &modules {
            for d in self
                .facts
                .workbench
                .as_ref()
                .into_iter()
                .flat_map(|wb| &wb.business_domains)
            {
                if let Some(mem) = d
                    .members
                    .iter()
                    .find(|mem| mem.module_id == m.id && mem.project_id == m.project_id)
                {
                    if seen_doms.insert(d.id.as_str()) {
                        dom_scores.push((d, mem.role.clone()));
                    }
                }
            }
        }
        let ctx_dom = self.domains.active.as_deref();
        dom_scores.sort_by(|a, b| {
            let a_ctx = ctx_dom == Some(a.0.id.as_str());
            let b_ctx = ctx_dom == Some(b.0.id.as_str());
            let a_core = a.1 != "support";
            let b_core = b.1 != "support";
            b_ctx.cmp(&a_ctx).then_with(|| b_core.cmp(&a_core))
        });

        self.render_hierarchy_breadcrumb(&dom_scores,&modules,Some(unit_label),"unit",cx)
    }

    /// Renders a 3-segment breadcrumb (`业务域 (+N) / 业务模块 (+N) / 具体类`)
    /// with collapsible multi-owner selectors for jump navigation.
    fn render_hierarchy_breadcrumb(
        &self,
        domains: &[(&crate::api::types::BusinessDomain, String)],
        modules: &[&BusinessModule],
        leaf_label: Option<&str>,
        scope_tag: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let dom_key = format!("crumb:{scope_tag}:domains");
        let mod_key = format!("crumb:{scope_tag}:modules");
        let dom_open = self.expanded_nodes.contains(&dom_key);
        let mod_open = self.expanded_nodes.contains(&mod_key);

        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_size(px(11.));

        // Segment 1: Business Domain
        if let Some((primary, _)) = domains.first() {
            let did = primary.id.clone();
            bar = bar.child(
                div()
                    .id(SharedString::from(format!("crumb-dom-{scope_tag}-{did}")))
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(Theme::bg_card())
                    .text_color(Theme::accent_purple())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.enter_workbench_domain(Some(did.clone()));
                        cx.notify();
                    }))
                    .child(primary.name.clone()),
            );
            if domains.len() > 1 {
                let extra = domains.len() - 1;
                let key = dom_key.clone();
                bar = bar.child(
                    div()
                        .id(SharedString::from(format!("crumb-dom-more-{scope_tag}")))
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(if dom_open {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_card()
                        })
                        .text_size(px(10.))
                        .text_color(Theme::accent_blue())
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.toggle_expand(key.clone());
                            cx.notify();
                        }))
                        .child(format!("+{extra} {}", if dom_open { "▴" } else { "▾" })),
                );
            }
        } else {
            bar = bar.child(
                div()
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .text_color(Theme::text_muted())
                    .child("未归属业务域"),
            );
        }

        // Segment 2: Business Module (shown for module & unit views)
        if leaf_label.is_some() || !modules.is_empty() {
            bar = bar.child(div().text_color(Theme::text_muted()).child("/"));
            if let Some(primary) = modules.first() {
                let mid = primary.id.clone();
                let mname = primary.name.clone();
                bar = bar.child(
                    div()
                        .id(SharedString::from(format!("crumb-mod-{scope_tag}-{mid}")))
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(Theme::bg_card())
                        .text_color(if leaf_label.is_some() {
                            Theme::accent_blue()
                        } else {
                            Theme::text_primary()
                        })
                        .font_weight(if leaf_label.is_some() {
                            FontWeight::NORMAL
                        } else {
                            FontWeight::SEMIBOLD
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.open_module(&mid, &mname, None);
                            cx.notify();
                        }))
                        .child(primary.name.clone()),
                );
                if modules.len() > 1 {
                    let extra = modules.len() - 1;
                    let key = mod_key.clone();
                    bar = bar.child(
                        div()
                            .id(SharedString::from(format!("crumb-mod-more-{scope_tag}")))
                            .px(px(5.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(if mod_open {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_card()
                            })
                            .text_size(px(10.))
                            .text_color(Theme::accent_blue())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.toggle_expand(key.clone());
                                cx.notify();
                            }))
                            .child(format!("+{extra} {}", if mod_open { "▴" } else { "▾" })),
                    );
                }
            } else {
                bar = bar.child(
                    div()
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .text_color(Theme::text_muted())
                        .child("未归属模块"),
                );
            }
        }

        // Segment 3: Concrete Class (for unit view)
        if let Some(leaf) = leaf_label {
            bar = bar
                .child(div().text_color(Theme::text_muted()).child("/"))
                .child(
                    div()
                        .px(px(4.))
                        .py(px(2.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child(leaf.to_owned()),
                );
        }

        let mut wrap = div().flex().flex_col().gap(px(6.)).child(bar);

        // Clean dropdown for multiple domains
        if dom_open && domains.len() > 1 {
            let mut menu = div()
                .id(SharedString::from(format!("crumb-dom-menu-{scope_tag}")))
                .max_h(px(124.))
                .overflow_y_scroll()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .py(px(4.))
                .rounded(px(6.))
                .bg(Theme::bg_panel_header())
                .border_1()
                .border_color(Theme::border())
                .text_size(px(11.));
            for (d, role) in domains {
                let did = d.id.clone();
                let key = dom_key.clone();
                let tag = if role == "support" { "支撑" } else { "核心" };
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("crumb-pick-dom-{scope_tag}-{did}")))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.expanded_nodes.remove(&key);
                            a.enter_workbench_domain(Some(did.clone()));
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(Theme::text_primary())
                                .child(d.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .child(tag),
                        ),
                );
            }
            wrap = wrap.child(menu);
        }

        // Clean dropdown for multiple modules
        if mod_open && modules.len() > 1 {
            let mut menu = div()
                .id(SharedString::from(format!("crumb-mod-menu-{scope_tag}")))
                .max_h(px(124.))
                .overflow_y_scroll()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .py(px(4.))
                .rounded(px(6.))
                .bg(Theme::bg_panel_header())
                .border_1()
                .border_color(Theme::border())
                .text_size(px(11.));
            for m in modules {
                let mid = m.id.clone();
                let mname = m.name.clone();
                let key = mod_key.clone();
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("crumb-pick-mod-{scope_tag}-{mid}")))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.expanded_nodes.remove(&key);
                            a.open_module(&mid, &mname, None);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(Theme::text_primary())
                                .child(m.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .child(m.project_id.clone()),
                        ),
                );
            }
            wrap = wrap.child(menu);
        }

        wrap
    }

    fn unit_methods_box(
        &self,
        inspected_id: &str,
        detail: Option<&crate::api::types::UnitDetail>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let unit = detail?.unit.as_ref()?;
        if unit.methods.is_empty() {
            return None;
        }
        let primary: Vec<_> = unit.methods.iter().filter(|m| !m.helper).collect();
        let helpers: Vec<_> = unit.methods.iter().filter(|m| m.helper).collect();
        let unit_label = unit.display_name().to_string();

        let box_el = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(10.))
            .rounded(px(6.))
            .bg(Theme::bg_card())
            .border_1()
            .border_color(Theme::border())
            .text_size(px(11.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_secondary())
                            .child(format!("方法清单 ({})", unit.methods.len())),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(Theme::text_muted())
                            .child("点击高亮链路"),
                    ),
            );

        let render_group = |title: &str,
                            list: &[&crate::api::types::UnitMethod],
                            muted: bool,
                            cx: &mut Context<Self>| {
            let mut g = div().flex().flex_col().gap(px(3.)).child(
                div()
                    .text_size(px(10.))
                    .text_color(Theme::text_muted())
                    .mt(px(2.))
                    .child(format!("{title} ({})", list.len())),
            );
            for m in list {
                let mkey = m.method_key();
                let mid = format!("{}#{}", unit.id, mkey);
                let active = inspected_id == mid;
                let display = if mkey.contains('(') {
                    mkey.to_owned()
                } else {
                    format!("{mkey}()")
                };
                let unit_id_click = unit.id.clone();
                let unit_label_click = unit_label.clone();
                let mid_click = mid.clone();
                g = g.child(
                    div()
                        .id(SharedString::from(format!("insp-m-{mid}")))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(6.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .bg(if active {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_card()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focus_method_in_canvas(
                                &unit_id_click,
                                &unit_label_click,
                                &mid_click,
                            );
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_color(if muted {
                                    Theme::text_muted()
                                } else {
                                    Theme::accent_green()
                                })
                                .child("ƒ"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(if active {
                                    Theme::accent_blue()
                                } else if muted {
                                    Theme::text_muted()
                                } else {
                                    Theme::text_primary()
                                })
                                .child(display),
                        ),
                );
            }
            g
        };

        let mut scroll = div().flex_none().flex().flex_col().gap(px(6.));
        if !primary.is_empty() {
            scroll = scroll.child(render_group("核心方法", &primary, false, cx));
        }
        if !helpers.is_empty() {
            scroll = scroll.child(render_group("内部辅助方法", &helpers, true, cx));
        }
        Some(box_el.child(scroll))
    }

    pub(super) fn module_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(Theme::bg_panel());

        if let Some(m) = self
            .facts
            .domains
            .domains
            .iter()
            .find(|m| self.selected_node_id == Some(format!("module:{}", m.id)))
        {
            let mut doms: Vec<(&crate::api::types::BusinessDomain, String)> = self
                .facts
                .workbench
                .as_ref()
                .into_iter()
                .flat_map(|wb| &wb.business_domains)
                .filter_map(|dom| {
                    dom.members
                        .iter()
                        .find(|mem| mem.module_id == m.id && mem.project_id == m.project_id)
                        .map(|mem| (dom, mem.role.clone()))
                })
                .collect();
            let ctx_dom = self.domains.active.as_deref();
            doms.sort_by(|a, b| {
                let a_ctx = ctx_dom == Some(a.0.id.as_str());
                let b_ctx = ctx_dom == Some(b.0.id.as_str());
                let a_core = a.1 != "support";
                let b_core = b.1 != "support";
                b_ctx.cmp(&a_ctx).then_with(|| b_core.cmp(&a_core))
            });

            // Top breadcrumb: 业务域 (+N) / 业务模块
            root = root.child(
                div()
                    .flex_none()
                    .px(px(12.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(self.render_hierarchy_breadcrumb(&doms, &[m], None, "module", cx)),
            );

            // Feature chains list inside right-pane Inspector (click to focus canvas)
            let mut feature_index = HashMap::new();
            for fc in &self.facts.functional_chains {
                if fc.project_id == m.project_id {
                    for id in std::iter::once(&fc.id).chain(&fc.source_chain_ids) {
                        feature_index.insert(id.as_str(), fc);
                    }
                }
            }
            let mut seen_fc = HashSet::new();
            let mut mod_features: Vec<(&Feature, String)> = Vec::new();
            for r in &m.chain_ids {
                if let Some(&fc) = feature_index.get(r.chain_id.as_str()) {
                    if seen_fc.insert(fc.id.as_str()) {
                        let label = r
                            .name
                            .as_deref()
                            .filter(|n| !n.trim().is_empty())
                            .unwrap_or(&fc.label)
                            .to_owned();
                        mod_features.push((fc, label));
                    }
                }
            }
            let clear_btn = self.selected_feature.is_some().then(|| {
                let mid_all = m.id.clone();
                let mname_all = m.name.clone();
                button("insp-fc-clear", "查看全部", false, cx, move |a, _| {
                    a.open_module(&mid_all, &mname_all, None)
                })
                .into_any_element()
            });
            let mut fc_scroll =
                div().id(SharedString::from(format!("insp-mod-fc-scroll-{}", m.id)));
            if mod_features.is_empty() {
                fc_scroll = fc_scroll.child(
                    div()
                        .px(px(4.))
                        .py(px(2.))
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无功能链路"),
                );
            } else {
                for (fc, label) in &mod_features {
                    let fid = fc.id.clone();
                    let active = self.selected_feature.as_deref() == Some(fid.as_str());
                    let mid_click = m.id.clone();
                    let mname_click = m.name.clone();
                    let next_focus = if active { None } else { Some(fid.clone()) };
                    fc_scroll = fc_scroll.child(
                        div()
                            .id(SharedString::from(format!("insp-mod-fc-{fid}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .px(px(6.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when(active, |s| s.bg(Theme::bg_selected()))
                            .when(!active, |s| s.hover(|s| s.bg(Theme::bg_hover())))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.open_module(&mid_click, &mname_click, next_focus.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().text_color(Theme::accent_green()).child("ƒ"))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(if active {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_primary()
                                            })
                                            .child(label.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{} 类", fc.unit_ids.len())),
                            ),
                    );
                }
            }
            root = root.child(self.inspector_list_section(
                "module",
                format!("功能链路 ({})", mod_features.len()),
                clear_btn,
                fc_scroll,
                cx,
            ));
        }

        root.child(self.inspector_note_section(cx))
    }

    fn domain_inspector(
        &self,
        dom: &crate::api::types::BusinessDomain,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut mem_scroll =
            div().id(SharedString::from(format!("insp-dom-mem-scroll-{}", dom.id)));
        if dom.members.is_empty() {
            mem_scroll = mem_scroll.child(
                div()
                    .px(px(4.))
                    .py(px(2.))
                    .text_size(px(11.))
                    .text_color(Theme::text_muted())
                    .child("暂无成员模块"),
            );
        }
        for mem in &dom.members {
            let mid = mem.module_id.clone();
            let project = mem.project_id.clone();
            let domain = dom.id.clone();
            let chosen = self.board.member_highlighted(&domain, &project, &mid);
            let mname = self
                .facts
                .domains
                .domains
                .iter()
                .find(|m| m.id == mem.module_id && m.project_id == mem.project_id)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| mem.module_id.clone());
            let tag = if mem.role == "support" {
                "支撑"
            } else {
                "核心"
            };
            mem_scroll = mem_scroll.child(
                div()
                    .id(SharedString::from(format!("dom-mem-{project:?}-{mid:?}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(chosen, |s| s.bg(Theme::bg_selected()))
                    .when(!chosen, |s| s.hover(|s| s.bg(Theme::bg_hover())))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.board.toggle_member(&domain, &project, &mid);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .min_w_0()
                            .flex_1()
                            .child(div().text_color(Theme::accent_blue()).child("◆"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(if chosen {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .child(mname),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(Theme::text_muted())
                            .child(format!("{} · {tag}", mem.project_id)),
                    ),
            );
        }
        let title_bar = div()
            .flex_none()
            .px(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .truncate()
                    .text_size(px(13.5))
                    .text_color(Theme::text_primary())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("业务域 · {}", dom.name)),
            );

        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(title_bar)
            .child(self.inspector_list_section(
                "domain",
                format!("模块清单 ({})", dom.members.len()),
                None,
                mem_scroll,
                cx,
            ))
            .child(self.inspector_note_section(cx))
    }

    pub(super) fn inspect_card(
        &mut self,
        id: &str,
        reveal: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inspected = Some(id.to_owned());
        self.fetch_detail_if_needed(id);
        if !reveal {
            return;
        }
        self.left_sidebar_collapsed = false;
        self.interface_popover = None;
        let base = id.split('#').next().unwrap_or(id);
        for project in &self.tree {
            for cat in &project.categories {
                if let Some(unit) = cat.units.iter().find(|u| {
                    u.unit_id == base || u.interfaces.iter().any(|i| i.interface_id == base)
                }) {
                    self.reveal_target = Some(unit.unit_id.clone());
                    self.tree_anchor.scroll_to(window, cx);
                    let entity = cx.entity();
                    window.on_next_frame(move |_, cx| entity.update(cx, |_, cx| cx.notify()));
                    let p = &project.project_id;
                    self.expanded_nodes.extend([
                        format!("proj:{p}"),
                        format!("base:{p}"),
                        format!("cat:{p}:{}", cat.category),
                    ]);
                    return;
                }
            }
        }
    }

    pub(super) fn open_module(&mut self, id: &str, title: &str, feature: Option<String>) {
        self.sidebar_collapsed = false;
        self.layout.show_inspector();
        let center = format!("module:{id}");
        self.interface_popover = None;
        self.inspected = None;
        self.selected_node_id = Some(center.clone());
        self.selected_feature = feature.clone();
        self.expanded_nodes.insert(center.clone());
        let changed = self.layout.active_canvas_center() != Some(&center);
        if let Some(tab) = self
            .layout
            .focus_canvas_center(center.clone(), title.to_owned())
        {
            let default_vp = self.default_viewport();
            let vp = self.viewport_mut(tab);
            if changed {
                *vp = default_vp;
            }
            vp.feature = feature;
        }
        self.fetch_relations_if_needed(&center);
    }

    /// Highlight a method's call chain in-place on the active canvas without
    /// replacing the canvas center or resetting pan/zoom. Clicking the same
    /// method again clears the highlight.
    pub(super) fn focus_method_in_canvas(
        &mut self,
        unit_id: &str,
        unit_label: &str,
        method_id: &str,
    ) {
        let cur_center = self.layout.active_canvas_center().map(str::to_owned);
        let can_highlight_in_place = cur_center.as_deref().is_some_and(|cid| {
            cid == unit_id
                || self
                    .relations_cache
                    .get(cid)
                    .is_some_and(|v| v.feature_focus.contains_key(method_id))
        });

        let (target_center, target_title, reset_vp) = if can_highlight_in_place {
            let cid = cur_center.unwrap_or_else(|| unit_id.to_owned());
            (cid, unit_label.to_owned(), false)
        } else {
            (unit_id.to_owned(), unit_label.to_owned(), true)
        };

        if let Some(tab) = self
            .layout
            .focus_canvas_center(target_center.clone(), target_title)
        {
            let default_vp = self.default_viewport();
            let vp = self.viewport_mut(tab);
            if reset_vp {
                *vp = default_vp;
            }
            if vp.feature.as_deref() == Some(method_id) {
                vp.feature = None;
                self.inspected = Some(unit_id.to_owned());
            } else {
                vp.feature = Some(method_id.to_owned());
                vp.selected_edge = None;
                self.inspected = Some(method_id.to_owned());
            }
        }
        if reset_vp {
            self.fetch_relations_if_needed(&target_center);
        }
        self.fetch_detail_if_needed(unit_id);
    }

    fn section(
        &self,
        depth: usize,
        key: String,
        name: &'static str,
        count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.expanded_nodes.contains(&key);
        tree::row(depth)
            .id(SharedString::from(key.clone()))
            .cursor_pointer()
            .text_color(Theme::text_primary())
            .font_weight(FontWeight::MEDIUM)
            .child(tree::chevron(open, Theme::text_muted()))
            .child(div().flex_1().truncate().child(name))
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_expand(key.clone());
                cx.notify();
            }))
    }

    pub(super) fn project_sections(
        &self,
        project: &TreeProjectBranch,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pid = &project.project_id;
        let modules: Vec<_> = self
            .facts
            .domains
            .domains
            .iter()
            .filter(|m| &m.project_id == pid)
            .collect();
        let key = format!("modules:{pid}");
        let mut body = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(0.0))
            .child(self.section(2, key.clone(), "业务模块", modules.len(), cx));
        if self.expanded_nodes.contains(&key) {
            let mut remaining: Vec<_> = self
                .facts
                .functional_chains
                .iter()
                .filter(|f| &f.project_id == pid)
                .collect();
            let mut index = HashMap::new();
            for &f in &remaining {
                for id in std::iter::once(&f.id).chain(&f.source_chain_ids) {
                    index.insert(id, f);
                }
            }
            let mut owned = HashSet::new();
            for m in modules {
                let mut seen = HashSet::new();
                let mut features = Vec::new();
                for r in &m.chain_ids {
                    if let Some(&f) = index.get(&r.chain_id) {
                        if r.belong != "secondary" && m.status != "proposed" {
                            owned.insert(&f.id);
                        }
                        if seen.insert(&f.id) {
                            features.push((
                                f,
                                r.name
                                    .as_deref()
                                    .filter(|n| !n.trim().is_empty())
                                    .unwrap_or(&f.label),
                            ));
                        }
                    }
                }
                body = body.child(self.module_row(m, features, cx));
            }
            remaining.retain(|f| !owned.contains(&f.id));
            if !remaining.is_empty() {
                let pending = format!("pending:{pid}");
                body =
                    body.child(self.section(3, pending.clone(), "未归类功能", remaining.len(), cx));
                if self.expanded_nodes.contains(&pending) {
                    for f in remaining {
                        body = body.child(self.feature_row(None, f, &f.label, cx));
                    }
                }
            } else if index.is_empty() {
                body = body.child(
                    div()
                        .pl(px(tree::label_left(3)))
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无功能链路"),
                );
            }
        }
        body.child(self.section(
            2,
            format!("base:{pid}"),
            "基础分类",
            project.categories.iter().map(|c| c.units.len()).sum(),
            cx,
        ))
    }

    fn module_row(
        &self,
        m: &BusinessModule,
        features: Vec<(&Feature, &str)>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let id = m.id.clone();
        let name = m.name.clone();
        let key = format!("module:{id}");
        let active = self.selected_node_id.as_ref() == Some(&key);
        let source = match m.confirmed_by.as_deref() {
            Some("human") => "人工",
            Some("agent") => "Agent",
            _ => "自动",
        };
        tree::row(3)
            .when(active, |d| d.bg(Theme::bg_selected()))
            .child(
                div()
                    .id(SharedString::from(format!("open-{id}")))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .tooltip(tree::tooltip(name.clone()))
                    .text_color(if active {
                        Theme::accent_blue()
                    } else {
                        Theme::text_primary()
                    })
                    .child(tree::icon("◆", Theme::accent_blue()))
                    .child(div().min_w_0().flex_1().truncate().child(name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_module(&id, &name, None);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(if source == "Agent" {
                        Theme::accent_purple()
                    } else {
                        Theme::text_muted()
                    })
                    .child(source),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child(features.len().to_string()),
            )
    }

    fn feature_row(
        &self,
        m: Option<&BusinessModule>,
        f: &Feature,
        label: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let module = m.map(|m| (m.id.clone(), m.name.clone()));
        let id = f.id.clone();
        let name = label.to_owned();
        let selected = match m {
            Some(m) => {
                self.selected_feature.as_ref() == Some(&id)
                    && self.selected_node_id == Some(format!("module:{}", m.id))
            }
            None => self.selected_node_id.as_ref() == Some(&id),
        };
        tree::row(4)
            .id(SharedString::from(format!(
                "feature-{}-{id}",
                m.map_or("", |m| m.id.as_str())
            )))
            .cursor_pointer()
            .tooltip(tree::tooltip(name.clone()))
            .when(selected, |d| d.bg(Theme::bg_selected()))
            .child(tree::icon("ƒ", Theme::accent_green()))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(if selected {
                        Theme::accent_blue()
                    } else {
                        Theme::text_secondary()
                    })
                    .child(name.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some((mid, title)) = &module {
                    this.open_module(mid, title, Some(id.clone()))
                } else {
                    this.select_node(id.clone(), name.clone())
                }
                cx.notify();
            }))
    }
}
