//! The inspector follows selection. Only an explicit edit creates a draft or opens a chat.
use super::*;
use crate::ui::markdown::render_markdown;

fn active(item: &Value) -> bool {
    matches!(
        text(&item["stage"]),
        "draft" | "confirmed" | "running" | "review"
    )
}

pub(super) fn preferred<'a>(items: &'a [Value], scope: &Value) -> Option<&'a Value> {
    items
        .iter()
        .filter(|r| associated(r, scope))
        .max_by_key(|r| {
            (
                active(r),
                role(r, scope) == Some("core"),
                r["updated"].as_i64().unwrap_or_default(),
            )
        })
}

fn project_scope(id: &str) -> Value {
    json!({"kind":"project","projectId":id})
}
fn module_scope(project: &str, module: &str) -> Value {
    json!({"kind":"module","projectId":project,"moduleId":module})
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ui::app) enum Selection {
    Unit(String),
    Module(String),
    Domain(String),
    Project(String),
    Workbench(String),
    Empty,
}

impl Selection {
    /// Returns the direct 4-tier node scope (`workbench / project / domain / module`),
    /// or `None` for class-level (`Unit`) focus which has no standalone status document.
    pub(in crate::ui::app) fn direct_scope(
        &self,
        facts: &crate::api::types::FactsSnapshot,
    ) -> Option<Value> {
        match self {
            Self::Unit(_) => None,
            _ => self.resolve(facts),
        }
    }

    fn resolve(&self, facts: &crate::api::types::FactsSnapshot) -> Option<Value> {
        match self {
            Self::Unit(unit) => {
                let pid = &facts.units.iter().find(|u| u.id == *unit)?.project_id;
                let chains: HashSet<&str> = facts
                    .functional_chains
                    .iter()
                    .filter(|f| {
                        f.project_id == *pid
                            && (f.anchor_unit_id == *unit || f.unit_ids.iter().any(|u| u == unit))
                    })
                    .flat_map(|f| std::iter::once(&f.id).chain(&f.source_chain_ids))
                    .map(String::as_str)
                    .collect();
                let mut owners = facts.domains.domains.iter().filter(|m| {
                    m.project_id == *pid
                        && m.status != "proposed"
                        && m.chain_ids.iter().any(|r| {
                            r.belong != "secondary" && chains.contains(r.chain_id.as_str())
                        })
                });
                if let Some(m) = owners.next()
                    && owners.next().is_none()
                {
                    return Some(module_scope(pid, &m.id));
                }
                return Some(project_scope(pid));
            }

            Self::Module(mid) => {
                let m = facts.domains.domains.iter().find(|m| m.id == *mid)?;
                Some(module_scope(&m.project_id, mid))
            }
            Self::Domain(id) => Some(json!({"kind":"domain","domainId":id})),
            Self::Project(id) => Some(project_scope(id)),
            Self::Workbench(id) => Some(json!({"kind":"workbench","workbenchId":id})),
            Self::Empty => None,
        }
    }
}

impl CodialApp {
    pub(in crate::ui::app) fn inspect_project(&mut self, project: String) {
        self.sidebar_collapsed = false;
        self.layout.show_inspector();
        self.inspected = None;
        self.selected_feature = None;
        let center = format!("project:{project}");
        self.selected_node_id = Some(center.clone());
        let title = self
            .tree
            .iter()
            .find(|p| p.project_id == project)
            .map(|p| p.project_name.clone())
            .unwrap_or_else(|| project.clone());
        let changed = self.layout.active_canvas_center() != Some(&center);
        if let Some(tab) = self
            .layout
            .focus_canvas_center(center, format!("工程 · {title}"))
        {
            let default_vp = self.default_viewport();
            if changed {
                *self.viewport_mut(tab) = default_vp;
            }
        }
        self.board.clear_focus();
    }

    pub(in crate::ui::app) fn inspector_selection(&self) -> Selection {
        if let Some(unit) = self.inspected.as_deref().and_then(|s| s.split('#').next()) {
            return Selection::Unit(unit.to_owned());
        }
        let id = self.selected_node_id.as_deref().unwrap_or_default();
        if let Some(mid) = id.strip_prefix("module:") {
            return Selection::Module(mid.to_owned());
        }
        if let Some(pid) = id.strip_prefix("project:") {
            return Selection::Project(pid.to_owned());
        }
        if let Some(did) = &self.domains.active {
            return Selection::Domain(did.clone());
        }
        self.boards.active.clone().map(Selection::Workbench).unwrap_or(Selection::Empty)
    }

    pub(super) fn read_preferred_spec(&mut self) {
        let m = &self.specs;
        let previous = m.remembered.get(&m.scope.to_string());
        let item = m
            .entries()
            .iter()
            .find(|r| associated(r, &m.scope) && previous.is_some_and(|id| text(&r["id"]) == id))
            .or_else(|| preferred(m.entries(), &m.scope));
        if let Some(item) = item {
            let q = format!("id={}", encode_path_segment(text(&item["id"])));
            self.spec_request("read", q, Value::Null);
        } else {
            self.specs.record = Value::Null;
            self.specs.history = Value::Null;
        }
    }

    pub(in crate::ui::app) fn follow_inspector(&mut self) {
        if !self.connected {
            return;
        }
        let identity = self.inspector_selection();
        let m = &self.specs;
        if m.identity.as_ref() == Some(&identity) && self.generation == m.selection_generation {
            return;
        }
        let scope = identity.resolve(&self.facts).unwrap_or_default();
        let m = &mut self.specs;
        let same = m.identity.as_ref() == Some(&identity);
        if m.editing() {
            if !same && !m.writing && m.message.is_empty() {
                m.message = "正在编辑原 Spec，保存或取消后将显示新节点。".into()
            }
            return;
        }
        if !same && m.identity.is_some() && m.scope == scope && !m.directory {
            m.identity = Some(identity);
            return;
        }
        m.selection_generation = self.generation;
        m.identity = Some(identity);
        if same && m.scope == scope {
            if !m.busy && !m.managing && !m.directory && m.index_generation != Some(self.generation)
            {
                self.spec_request("index", String::new(), Value::Null)
            }
            return;
        }
        m.scope = scope;
        m.busy = false;
        m.serial += 1;
        m.directory = false;
        m.managing = false;
        m.legacy = Value::Null;
        m.record = Value::Null;
        m.message.clear();
        m.tab = "spec";
        m.picker = "";
        if m.index_generation != Some(self.generation) || m.index.is_null() {
            self.spec_request("index", String::new(), Value::Null)
        } else {
            self.read_preferred_spec()
        }
    }

    pub(in crate::ui::app) fn bottom_panel_spec_summary(&self) -> String {
        let m = &self.specs;
        if !m.record.is_null() {
            let title = text(&m.record["definition"]["title"]);
            let st = stage(&m.record);
            if !title.is_empty() {
                return format!("· {title} ({st})");
            }
        }
        let count = if !m.scope.is_null() {
            m.entries()
                .iter()
                .filter(|r| associated(r, &m.scope))
                .count()
        } else {
            m.entries().len()
        };
        if count > 0 {
            format!("· {count} 条")
        } else {
            String::new()
        }
    }

    pub(in crate::ui::app) fn render_spec_bottom_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;
        if let Some((key, e)) = &m.editor {
            return self.doc_editor(key, e, cx);
        }
        if m.managing {
            return self.manage_records(cx);
        }
        let root = div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_row()
            .text_size(px(12.5))
            .text_color(Theme::text_primary())
            .overflow_hidden();
        if !self.connected {
            return root.child(hint("连接服务后可查看 Spec").p(px(12.)));
        }

        // Left sidebar inside bottom panel: unified Spec catalog (current node / all workspace Specs)
        let left_col = self.bottom_spec_catalog(cx);

        // Right main content inside bottom panel: Two-tab dropdown bar (Spec docs / Linked node status docs)
        let r = &m.record;
        let d = &r["definition"];
        let links = if r.is_null() { Vec::new() } else { nodes(d) };
        let on_nodes_tab = m.pane_mode == "nodes";
        let docs_dropdown_open = m.dropdown == "docs";
        let nodes_dropdown_open = m.dropdown == "nodes";

        let active_doc_label = if m.tab == "trace" {
            "追踪".to_owned()
        } else {
            m.title(m.tab)
        };

        let active_node_scope = if !self.notes.pin.is_null() {
            Some(self.notes.pin.clone())
        } else if !self.notes.scope.is_null() {
            Some(self.notes.scope.clone())
        } else {
            links.first().map(|n| n["scope"].clone())
        };
        let active_node_label = active_node_scope
            .as_ref()
            .map(|s| m.name(s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{} 个节点", links.len()));

        let first_link_scope = links.first().map(|n| n["scope"].clone());

        let tab_pill = |id: &'static str,
                        title: String,
                        active: bool,
                        dropdown_open: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(4.))
                .cursor_pointer()
                .border_1()
                .border_color(if dropdown_open {
                    Theme::border_active()
                } else if active {
                    Theme::border_strong()
                } else {
                    gpui::rgba(0x00000000)
                })
                .bg(if active {
                    Theme::bg_selected()
                } else {
                    Theme::bg_panel()
                })
                .text_size(px(12.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    Theme::accent_blue()
                } else {
                    Theme::text_secondary()
                })
                .hover(|s| s.bg(Theme::bg_hover()))
                .child(title)
                .child(tree::chevron(true, Theme::text_muted()))
        };

        let mut nav = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(5.))
            .border_b_1()
            .border_color(Theme::border())
            .child(
                tab_pill(
                    "bottom-spec-tab-docs",
                    if r.is_null() {
                        "Spec 文档".to_owned()
                    } else {
                        format!("Spec 文档 · {active_doc_label}")
                    },
                    !on_nodes_tab,
                    docs_dropdown_open,
                )
                .on_click(cx.listener(|a, _, _, cx| {
                    if a.specs.pane_mode == "nodes" {
                        a.specs.pane_mode = "docs";
                        a.specs.dropdown = "";
                    } else {
                        a.specs.dropdown = if a.specs.dropdown == "docs" {
                            ""
                        } else {
                            "docs"
                        };
                    }
                    cx.notify();
                })),
            )
            .child(
                tab_pill(
                    "bottom-spec-tab-nodes",
                    if links.is_empty() && !on_nodes_tab {
                        "节点状态文档".to_owned()
                    } else {
                        format!("节点状态文档 · {active_node_label}")
                    },
                    on_nodes_tab,
                    nodes_dropdown_open,
                )
                .on_click(cx.listener(move |a, _, _, cx| {
                    if a.specs.pane_mode != "nodes" {
                        a.specs.pane_mode = "nodes";
                        a.specs.dropdown = "";
                        if let Some(scope) = first_link_scope.clone() {
                            let in_links = !a.notes.pin.is_null()
                                && nodes(&a.specs.record["definition"])
                                    .iter()
                                    .any(|n| n["scope"] == a.notes.pin);
                            if !in_links {
                                a.show_note(scope);
                            }
                        }
                    } else {
                        a.specs.dropdown = if a.specs.dropdown == "nodes" {
                            ""
                        } else {
                            "nodes"
                        };
                    }
                    cx.notify();
                })),
            );

        if !r.is_null() {
            nav = nav.child(hint(format!("{} · v{}", stage(r), r["revision"])).ml(px(4.)));
        }
        nav = nav.child(div().flex_1());

        if !m.busy {
            if !m.message.is_empty() {
                nav = nav.child(button("bottom-reload-doc", "刷新", false, cx, |a, _| {
                    a.spec_request("index", String::new(), Value::Null)
                }));
            } else if !r.is_null()
                && !on_nodes_tab
                && self.health.as_ref().is_some_and(|h| !h.read_only)
                && !matches!(text(&r["stage"]), "archived" | "cancelled")
            {
                if matches!(text(&r["stage"]), "draft" | "confirmed") && m.tab != "trace" {
                    nav = nav.child(button("edit-doc", "编辑", false, cx, |a, cx| {
                        a.specs.dropdown = "";
                        a.edit_doc(a.specs.tab, cx)
                    }));
                }
                nav = nav.child(button(
                    "bottom-spec-nodes",
                    "关联节点",
                    false,
                    cx,
                    |a, _| {
                        a.specs.dropdown = "";
                        a.specs.associations = Some(nodes(&a.specs.record["definition"]));
                        a.specs.managing = true;
                        a.specs.picker = "nodes";
                    },
                ));
            }
            if !m.index.is_null() && !on_nodes_tab {
                nav = nav.child(button("bottom-doc-more", "管理", false, cx, |a, _| {
                    a.specs.dropdown = "";
                    if a.specs.tab == "trace" {
                        a.specs.tab = "spec"
                    }
                    a.specs.managing = true
                }))
            }
        }

        // Dropdown menus anchored to `nav`
        if docs_dropdown_open {
            let mut menu = div()
                .absolute()
                .top(px(34.))
                .left(px(10.))
                .w(px(196.))
                .p(px(4.))
                .rounded(px(6.))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(2.));
            if r.is_null() {
                menu = menu.child(hint("请先在左侧选择一个 Spec").p(px(6.)));
            } else {
                for key in documents::enabled(d).chain(["trace"]) {
                    let title = if key == "trace" {
                        "追踪".to_owned()
                    } else {
                        m.title(key)
                    };
                    let selected = key == m.tab;
                    menu = menu.child(
                        div()
                            .id(SharedString::from(format!("bottom-doc-pick-{key}")))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .when(selected, |el| {
                                el.bg(Theme::bg_selected()).text_color(Theme::accent_blue())
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.specs.tab = key;
                                a.specs.pane_mode = "docs";
                                a.specs.dropdown = "";
                                cx.notify();
                            }))
                            .child(title),
                    );
                }
                let can_add = self.health.as_ref().is_some_and(|h| !h.read_only)
                    && matches!(text(&r["stage"]), "draft" | "confirmed");
                let addable: Vec<&'static str> = documents::KEYS
                    .into_iter()
                    .skip(2)
                    .filter(|k| !d["supplements"][*k].is_string())
                    .collect();
                if can_add && !addable.is_empty() {
                    menu = menu
                        .child(div().h(px(1.)).w_full().my(px(2.)).bg(Theme::border()))
                        .child(
                            hint("＋ 添加选配文档")
                                .px(px(8.))
                                .py(px(2.))
                                .text_size(px(10.5)),
                        );
                    for k in addable {
                        let label = format!("＋ {}", m.title(k));
                        menu = menu.child(
                            div()
                                .id(SharedString::from(format!("bottom-doc-add-{k}")))
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .text_color(Theme::accent_blue())
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.specs.dropdown = "";
                                    a.edit_doc(k, cx);
                                    cx.notify();
                                }))
                                .child(label),
                        );
                    }
                }
            }
            nav = nav.child(
                gpui::deferred(
                    menu.occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .with_priority(5),
            );
        } else if nodes_dropdown_open {
            let mut menu = div()
                .absolute()
                .top(px(34.))
                .left(px(140.))
                .w(px(240.))
                .max_h(px(220.))
                .id("bottom-nodes-dropdown-scroll")
                .overflow_y_scroll()
                .p(px(4.))
                .rounded(px(6.))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(2.));
            if links.is_empty() {
                menu = menu.child(hint("当前 Spec 暂无关联节点").p(px(6.)));
            } else {
                for (i, n) in links.iter().enumerate() {
                    let scope = n["scope"].clone();
                    let selected = active_node_scope.as_ref() == Some(&scope);
                    let role_str = role_label(text(&n["role"]));
                    let name_str = m.name(&scope);
                    menu = menu.child(
                        div()
                            .id(SharedString::from(format!("bottom-node-pick-{i}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .when(selected, |el| {
                                el.bg(Theme::bg_selected()).text_color(Theme::accent_blue())
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.show_note(scope.clone());
                                cx.notify();
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(name_str))
                            .child(hint(role_str).text_size(px(10.5))),
                    );
                }
            }
            nav = nav.child(
                gpui::deferred(
                    menu.occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .with_priority(5),
            );
        }

        let mut right_col = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(nav);

        if docs_dropdown_open || nodes_dropdown_open {
            right_col = right_col.child(
                gpui::deferred(
                    div()
                        .id("bottom-spec-dropdown-backdrop")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|a, _, _, cx| {
                                cx.stop_propagation();
                                a.specs.dropdown = "";
                                cx.notify();
                            }),
                        ),
                )
                .with_priority(4),
            );
        }

        if on_nodes_tab {
            if links.is_empty() && self.notes.pin.is_null() {
                right_col = right_col.child(
                    hint("当前 Spec 尚未关联节点，可在「Spec 文档」页点击「关联节点」添加")
                        .p(px(14.)),
                );
            } else {
                right_col = right_col.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_hidden()
                        .child(self.notes_panel(cx)),
                );
            }
            return root.child(left_col).child(right_col);
        }

        if m.busy {
            right_col = right_col.child(hint("正在读取文档…").p(px(12.)));
            return root.child(left_col).child(right_col);
        }
        if !m.message.is_empty() {
            right_col = right_col.child(
                hint(m.message.clone())
                    .px(px(12.))
                    .pt(px(6.))
                    .text_color(Theme::accent_amber()),
            );
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "bottom-node-doc-{}-{}",
                text(&r["id"]),
                m.tab
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(14.))
            .py(px(10.));
        if r.is_null() {
            body = body.child(hint(
                "暂无关联文档，可在左侧选择已有 Spec 或点击顶部「＋ 新建」",
            ));
        } else {
            if matches!(text(&r["stage"]), "accepted" | "archived") {
                let mut actions = row().child(hint("复核节点知识"));
                for (i, node) in links
                    .iter()
                    .filter(|v| v["role"] != "reference")
                    .enumerate()
                {
                    let scope = node["scope"].clone();
                    actions = actions.child(button(
                        format!("review-note-{i}"),
                        m.name(&scope),
                        false,
                        cx,
                        move |s, _| {
                            s.show_note(scope.clone());
                            if !s.notes.busy && s.notes.editor.is_none() {
                                s.choose_accepted_note()
                            }
                        },
                    ));
                }
                body = body.child(actions);
            }
            if m.tab == "trace" {
                return root
                    .child(left_col)
                    .child(right_col.child(body.child(documents::trace(r))));
            }
            let doc = documents::body(d, m.tab);
            if doc.trim().is_empty() {
                body = body.child(
                    hint(if m.tab == "execution" {
                        "暂无开发验证文档"
                    } else {
                        "暂无需求设计文档"
                    })
                    .mt(px(8.)),
                );
            } else {
                body = body.child(render_markdown(usize::MAX / 3, doc, cx));
            }
        }
        right_col = right_col.child(body);
        root.child(left_col).child(right_col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_open_owned_spec_then_recent_and_ignore_other_nodes() {
        let s = project_scope("p");
        let items = json!([
            {"id":"other","stage":"draft","owner":{"scope":project_scope("q")},"updated":30},
            {"id":"old","stage":"accepted","owner":{"scope":s},"updated":20},
            {"id":"related","stage":"running","impacts":[{"scope":s}],"updated":19},
            {"id":"draft1","stage":"draft","owner":{"scope":s},"updated":1},
            {"id":"draft2","stage":"draft","owner":{"scope":s},"updated":2}
        ]);
        let entries = list(&items);
        assert_eq!(preferred(entries, &s).unwrap()["id"], "draft2");
        assert_eq!(preferred(&entries[..3], &s).unwrap()["id"], "related");
        assert_eq!(preferred(&entries[..2], &s).unwrap()["id"], "old");
        assert!(preferred(entries, &project_scope("unknown")).is_none());
    }

    #[test]
    fn class_requires_a_unique_primary_module_in_the_same_project() {
        use crate::api::types::{BusinessModule, CodeUnit, FactsSnapshot, Feature, FeatureRef};
        let mut facts = FactsSnapshot::default();
        facts.units.push(CodeUnit {
            id: "u".into(),
            project_id: "p".into(),
            ..Default::default()
        });
        facts.functional_chains.push(Feature {
            project_id: "p".into(),
            id: "group".into(),
            anchor_unit_id: "u".into(),
            source_chain_ids: vec!["chain".into()],
            ..Default::default()
        });
        let module = |p: &str, m: &str, role: &str| BusinessModule {
            project_id: p.into(),
            id: m.into(),
            chain_ids: vec![FeatureRef {
                chain_id: "chain".into(),
                belong: role.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let unit = Selection::Unit("u".into());
        facts.domains.domains = vec![
            module("q", "other", "primary"),
            module("p", "also", "secondary"),
        ];
        assert_eq!(unit.resolve(&facts), Some(project_scope("p")));
        facts.domains.domains.push(module("p", "own", "primary"));
        assert_eq!(unit.resolve(&facts), Some(module_scope("p", "own")));
        facts
            .domains
            .domains
            .push(module("p", "another", "primary"));
        assert_eq!(unit.resolve(&facts), Some(project_scope("p")));
        assert_eq!(Selection::Unit("missing".into()).resolve(&facts), None);
    }
}
