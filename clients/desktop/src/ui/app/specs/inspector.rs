//! The inspector follows selection. Only an explicit edit creates a draft or opens a chat.
use crate::ui::components::{Icon, icon};
use super::*;
use crate::ui::markdown::render_markdown;

fn active(item: &Value) -> bool {
    matches!(text(&item["stage"]), "draft" | "running")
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
    Workspace,
    Empty,
}

impl Selection {
    /// Returns the direct 4-tier node scope (`workspace / project / domain / module`),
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
            Self::Workspace => Some(json!({"kind":"workspace"})),
            Self::Empty => None,
        }
    }
}

impl CodialApp {
    pub(in crate::ui::app) fn inspect_project(&mut self, project: String) {
        self.open_canvas_inspector();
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
        if self.has_workspace() { Selection::Workspace } else { Selection::Empty }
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
        if !self.connected || !self.has_workspace() {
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

    #[allow(dead_code)]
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

        if !self.has_workspace() {
            return root.child(hint("打开工作区后可查看 Spec").p(px(12.)));
        }

        if m.side_mode == SpecSideMode::Nodes {
            return root.child(self.inspector_note_section(cx));
        }

        // Single minimalist header row: Title + unified stage indicator + view selector dropdown + MD toggle
        let r = &m.record;
        let d = &r["definition"];
        let spec_nodes = if !r.is_null() { nodes(d) } else { Vec::new() };
        let view_menu_open = !r.is_null() && m.dropdown == "view";

        let active_spec_label = if !r.is_null() {
            let t = text(&d["title"]);
            if t.is_empty() {
                "当前 Spec".to_owned()
            } else {
                t.to_owned()
            }
        } else {
            "暂无 Spec".to_owned()
        };

        let current_view_label = if m.pane_mode == "nodes" {
            let active_scope = if !self.notes.pin.is_null() {
                &self.notes.pin
            } else {
                &self.notes.scope
            };
            format!("节点 · {}", m.name(active_scope))
        } else if m.tab == "trace" {
            "Spec 追踪".to_owned()
        } else {
            m.title(m.tab)
        };

        let view_popover = if view_menu_open {
            let mut menu = div()
                .id("bottom-spec-view-popover")
                .absolute()
                .top(px(26.0))
                .left(px(0.0))
                .min_w(px(210.0))
                .max_w(px(300.0))
                .max_h(px(320.0))
                .overflow_y_scroll()
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .shadow_md()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

            menu = menu.child(
                div()
                    .px(px(10.0))
                    .py(px(3.0))
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child("Spec 与文档"),
            );

            // Spec trace first, followed by spec / execution / supplement docs
            let view_keys: Vec<(&'static str, String)> =
                std::iter::once(("trace", "Spec 追踪".to_owned()))
                    .chain(documents::enabled(d).map(|key| {
                        let label = match key {
                            "spec" => "需求文档".to_owned(),
                            "execution" => "开发文档".to_owned(),
                            _ => m.title(key),
                        };
                        (key, label)
                    }))
                    .collect();

            for (key, label) in view_keys {
                let selected = m.pane_mode != "nodes" && m.tab == key;
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("bottom-view-opt-{key}")))
                        .px(px(10.0))
                        .py(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            gpui::rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(if selected {
                            Theme::accent_blue()
                        } else {
                            Theme::text_primary()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.specs.tab = key;
                            a.specs.pane_mode = "docs";
                            a.specs.dropdown = "";
                            cx.notify();
                        }))
                        .child(label)
                        .when(selected, |row| {
                            row.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::accent_blue())
                                    .child(icon(Icon::Check)),
                            )
                        }),
                );
            }

            menu = menu
                .child(div().w_full().h(px(1.0)).bg(Theme::border()).my(px(4.0)))
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(3.0))
                        .text_size(px(10.0))
                        .text_color(Theme::text_muted())
                        .child("关联节点"),
                );

            if spec_nodes.is_empty() {
                menu = menu.child(
                    div()
                        .px(px(10.0))
                        .py(px(5.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child("暂无关联节点"),
                );
            } else {
                let active_node_scope = if !self.notes.pin.is_null() {
                    &self.notes.pin
                } else {
                    &self.notes.scope
                };
                for (idx, node) in spec_nodes.iter().enumerate() {
                    let scope = node["scope"].clone();
                    let name = m.name(&scope);
                    let role_txt = role_label(text(&node["role"]));
                    let selected = m.pane_mode == "nodes" && *active_node_scope == scope;
                    menu = menu.child(
                        div()
                            .id(("bottom-view-node-opt", idx))
                            .px(px(10.0))
                            .py(px(5.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .bg(if selected {
                                Theme::bg_selected()
                            } else {
                                gpui::rgba(0x00000000)
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.show_note(scope.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(if selected {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .child(SharedString::from(name)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .child(role_txt),
                            ),
                    );
                }
            }

            Some(gpui::deferred(menu).with_priority(9).into_any_element())
        } else {
            None
        };

        let mut nav_row = div()
            .w_full()
            .min_w_0()
            .h(px(30.0))
            .px(px(10.0))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .max_w(px(320.0))
                            .truncate()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if r.is_null() {
                                Theme::text_muted()
                            } else {
                                Theme::text_primary()
                            })
                            .child(active_spec_label),
                    )
                    .when(!r.is_null(), |left| {
                        let st = text(&r["stage"]);
                        let stage_color = match st {
                            "done" => Theme::accent_green(),
                            "running" => Theme::accent_blue(),
                            "archived" => Theme::text_muted(),
                            _ => Theme::accent_amber(),
                        };
                        left.child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(10.5))
                                .text_color(stage_color)
                                .child(
                                    div()
                                        .size(px(5.5))
                                        .rounded(px(99.0))
                                        .bg(stage_color),
                                )
                                .child(stage(r)),
                        )
                        .child(div().w(px(1.0)).h(px(12.0)).bg(Theme::border()))
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .child(
                                    div()
                                        .id("bottom-spec-view-selector")
                                        .max_w(px(180.0))
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .bg(if view_menu_open {
                                            Theme::bg_selected()
                                        } else {
                                            gpui::rgba(0x00000000)
                                        })
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(if view_menu_open {
                                            Theme::text_primary()
                                        } else {
                                            Theme::text_secondary()
                                        })
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .tooltip(tree::tooltip("切换 Spec 追踪、文档与关联节点"))
                                        .on_click(cx.listener(|a, _, _, cx| {
                                            a.specs.dropdown = if a.specs.dropdown == "view" {
                                                ""
                                            } else {
                                                "view"
                                            };
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .truncate()
                                                .child(SharedString::from(current_view_label)),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(9.5))
                                                .text_color(Theme::text_muted())
                                                .child(icon(Icon::Down)),
                                        ),
                                )
                                .when_some(view_popover, |wrap, pop| wrap.child(pop)),
                        )
                    }),
            );

        let has_structured_doc = !r.is_null()
            && m.pane_mode != "nodes"
            && m.tab != "trace"
            && !documents::body(d, m.tab).trim().is_empty();
        if has_structured_doc {
            let parsed_for_bar = documents::markdown::parse_structured(documents::body(d, m.tab));
            if !parsed_for_bar.sections.is_empty() {
                let is_raw = m.raw_mode;
                nav_row = nav_row.child(
                    div()
                        .id("bottom-spec-mode-toggle")
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(if is_raw {
                            Theme::bg_selected()
                        } else {
                            gpui::rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .font_weight(if is_raw {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_raw {
                            Theme::accent_blue()
                        } else {
                            Theme::text_muted()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .tooltip(tree::tooltip(if is_raw {
                            "当前：Markdown 格式（点击切回结构化视图）"
                        } else {
                            "打开 Markdown 格式"
                        }))
                        .on_click(cx.listener(|a, _, _, cx| {
                            a.specs.raw_mode = !a.specs.raw_mode;
                            cx.notify();
                        }))
                        .child("MD"),
                );
            }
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
            .child(nav_row);

        if view_menu_open {
            right_col = right_col.child(
                div()
                    .id("bottom-spec-view-backdrop")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.specs.dropdown = "";
                        cx.notify();
                    })),
            );
        }

        if m.busy {
            right_col = right_col.child(hint("正在读取文档…").p(px(12.)));
            return root.child(right_col);
        }
        if !m.message.is_empty() {
            right_col = right_col.child(
                hint(m.message.clone())
                    .px(px(12.))
                    .pt(px(6.))
                    .text_color(Theme::accent_amber()),
            );
        }
        if !r.is_null() && m.pane_mode == "nodes" {
            return root.child(
                right_col.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.notes_panel(cx)),
                ),
            );
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "bottom-node-doc-{}-{}",
                text(&r["id"]),
                m.tab
            )))
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .py(px(6.));
        if r.is_null() {
            body = body.child(hint("暂无关联 Spec，可在右侧列表选择工作区 Spec"));
        } else {
            if m.tab == "trace" {
                return root.child(right_col.child(body.child(self.render_spec_trace(r, cx))));
            }
            let doc = documents::body(d, m.tab);
            if doc.trim().is_empty() {
                body = body.child(
                    hint(if m.tab == "execution" {
                        "暂无开发验证文档"
                    } else {
                        "暂无需求设计文档"
                    })
                    .mt(px(6.)),
                );
            } else {
                let parsed = documents::markdown::parse_structured(doc);
                if m.raw_mode || parsed.sections.is_empty() {
                    body = body.child(render_markdown(usize::MAX / 3, doc, cx));
                } else {
                    let doc_key = format!("{}:{}", text(&r["id"]), m.tab);
                    body = body.child(self.render_structured_doc(
                        &doc_key,
                        Some(r),
                        &parsed,
                        cx,
                    ));
                }
            }
        }
        right_col = right_col.child(body);
        root.child(right_col)
    }

    fn resolve_test_project_id(&self, entry_project: Option<&str>, r: &Value) -> Option<String> {
        if let Some(pid) = entry_project {
            if self.tree.iter().any(|p| p.project_id == pid) {
                return Some(pid.to_owned());
            }
            if let Some(p) = self.tree.iter().find(|p| p.project_name == pid) {
                return Some(p.project_id.clone());
            }
        }
        for n in nodes(&r["definition"]) {
            if let Some(pid) = n["scope"]["projectId"].as_str() {
                if !pid.is_empty() {
                    return Some(pid.to_owned());
                }
            }
        }
        self.tree.first().map(|p| p.project_id.clone())
    }

    fn render_spec_trace(&self, r: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let t = &r["trace"];
        let spec_id = text(&r["id"]);
        let done_set: HashSet<&str> = list(&r["done"]).iter().map(text).collect();
        let fr_lines: Vec<(&str, &str)> = specs::lines(r, "FR").collect();
        let ac_lines: Vec<(&str, &str)> = specs::lines(r, "AC").collect();
        let t_lines: Vec<(&str, &str)> = specs::lines(r, "T").collect();
        let tests_list = list(&t["tests"]);

        let ac_is_pass = |ac_id: &str| -> bool {
            tests_list.iter().any(|test| {
                text(&test["status"]) == "pass"
                    && list(&test["acRefs"]).iter().any(|a| text(a) == ac_id)
            })
        };
        let ac_has_fail = |ac_id: &str| -> bool {
            tests_list.iter().any(|test| {
                text(&test["status"]) == "fail"
                    && list(&test["acRefs"]).iter().any(|a| text(a) == ac_id)
            })
        };

        let ac_pass_cnt = ac_lines.iter().filter(|(id, _)| ac_is_pass(id)).count();
        let t_done_cnt = t_lines
            .iter()
            .filter(|(id, _)| done_set.contains(*id))
            .count();
        let v_pass_cnt = tests_list
            .iter()
            .filter(|test| text(&test["status"]) == "pass")
            .count();
        let v_fail_cnt = tests_list
            .iter()
            .filter(|test| text(&test["status"]) == "fail")
            .count();
        let errors = list(&t["errors"]);
        let gaps = list(&t["gaps"]);

        let mut wrap = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pb(px(8.));

        // Compact health summary bar
        let mut summary = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .px(px(2.))
            .py(px(3.))
            .border_b_1()
            .border_color(Theme::border())
            .text_size(px(11.))
            .text_color(Theme::text_secondary())
            .child(format!("FR {}", fr_lines.len()))
            .child(format!("AC {ac_pass_cnt}/{}", ac_lines.len()))
            .child(format!("T {t_done_cnt}/{}", t_lines.len()))
            .child(
                div()
                    .text_color(if v_fail_cnt > 0 {
                        Theme::accent_red()
                    } else if !tests_list.is_empty() && v_pass_cnt == tests_list.len() {
                        Theme::accent_green()
                    } else {
                        Theme::text_secondary()
                    })
                    .child(format!("V {v_pass_cnt}/{}", tests_list.len())),
            );
        if !errors.is_empty() {
            summary = summary.child(
                div()
                    .text_color(Theme::accent_red())
                    .child(format!("{} ERR", errors.len())),
            );
        }
        if !gaps.is_empty() {
            summary = summary.child(
                div()
                    .text_color(Theme::accent_amber())
                    .child(format!("{} GAP", gaps.len())),
            );
        }
        wrap = wrap.child(summary);

        // Errors & gaps section (only when present)
        if !errors.is_empty() || !gaps.is_empty() {
            let mut issue_box = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(4.))
                .bg(Theme::bg_card())
                .border_1()
                .border_color(Theme::border());
            for err in errors {
                issue_box = issue_box.child(
                    div()
                        .text_size(px(11.))
                        .text_color(Theme::accent_red())
                        .child(format!("ERR · {}", text(err))),
                );
            }
            for gap in gaps {
                issue_box = issue_box.child(
                    div()
                        .text_size(px(11.))
                        .text_color(Theme::accent_amber())
                        .child(format!("GAP · {}", text(gap))),
                );
            }
            wrap = wrap.child(issue_box);
        }

        // Track which AC / T / V are covered under FRs
        let mut covered_acs: HashSet<&str> = HashSet::new();
        let mut covered_ts: HashSet<&str> = HashSet::new();
        let mut covered_vs: HashSet<&str> = HashSet::new();

        // Primary section: Requirement Trace (FR -> AC -> T / V)
        if !fr_lines.is_empty() {
            let mut fr_section = div().w_full().min_w_0().flex().flex_col();
            fr_section = fr_section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(3.))
                    .px(px(2.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("需求追踪"),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(Theme::text_muted())
                            .child(format!("{}", fr_lines.len())),
                    ),
            );

            let mut fr_body = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .pt(px(4.))
                .pl(px(4.));

            for (fi, (fr_id, fr_title)) in fr_lines.iter().enumerate() {
                let rel_acs: Vec<(&str, &str)> = ac_lines
                    .iter()
                    .copied()
                    .filter(|(ac_id, _)| {
                        list(&t["links"][*ac_id])
                            .iter()
                            .any(|x| text(x) == *fr_id)
                    })
                    .collect();
                let rel_ac_ids: HashSet<&str> = rel_acs.iter().map(|(id, _)| *id).collect();
                for id in &rel_ac_ids {
                    covered_acs.insert(*id);
                }

                let rel_ts: Vec<(&str, &str)> = t_lines
                    .iter()
                    .copied()
                    .filter(|(t_id, _)| {
                        list(&t["links"][*t_id])
                            .iter()
                            .any(|x| rel_ac_ids.contains(text(x)) || text(x) == *fr_id)
                    })
                    .collect();
                for (id, _) in &rel_ts {
                    covered_ts.insert(*id);
                }

                let rel_vs: Vec<&Value> = tests_list
                    .iter()
                    .filter(|test| {
                        list(&test["acRefs"])
                            .iter()
                            .any(|a| rel_ac_ids.contains(text(a)))
                    })
                    .collect();
                for test in &rel_vs {
                    covered_vs.insert(text(&test["id"]));
                }

                let has_children = !rel_acs.is_empty() || !rel_ts.is_empty() || !rel_vs.is_empty();
                let fr_key = format!("{spec_id}:trace:fr:{fi}");
                let fr_open = self.specs.expanded_items.contains(&fr_key);
                let fr_key_click = fr_key.clone();

                let (fr_status, fr_status_color) = if rel_vs.iter().any(|v| text(&v["status"]) == "fail")
                    || rel_acs.iter().any(|(id, _)| ac_has_fail(id))
                {
                    ("FAIL", Theme::accent_red())
                } else if !rel_acs.is_empty() && rel_acs.iter().all(|(id, _)| ac_is_pass(id)) {
                    ("PASS", Theme::accent_green())
                } else {
                    ("PENDING", Theme::text_muted())
                };

                let clean_title = documents::markdown::clean_inline_markdown(fr_title);
                let header = div()
                    .id(SharedString::from(format!("trace-fr-{fi}")))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(3.))
                    .py(px(2.5))
                    .rounded(px(3.))
                    .text_size(px(11.5))
                    .when(has_children, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                if !a.specs.expanded_items.remove(&fr_key_click) {
                                    a.specs.expanded_items.insert(fr_key_click.clone());
                                }
                                cx.notify();
                            }))
                    })
                    .child(div().flex_none().child(if has_children {
                        tree::chevron(fr_open, Theme::text_muted()).into_any_element()
                    } else {
                        div()
                            .w(px(10.))
                            .text_size(px(10.))
                            .text_color(Theme::text_muted())
                            .child("·")
                            .into_any_element()
                    }))
                    .child(
                        div()
                            .min_w(px(28.))
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::accent_blue())
                            .child((*fr_id).to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(Theme::text_primary())
                            .child(clean_title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fr_status_color)
                            .child(fr_status),
                    );

                let mut fr_wrap = div().w_full().min_w_0().flex().flex_col().child(header);

                if fr_open && has_children {
                    let mut child_box = div()
                        .w_full()
                        .min_w_0()
                        .ml(px(7.))
                        .pl(px(10.))
                        .py(px(3.))
                        .border_l_2()
                        .border_color(Theme::border())
                        .flex()
                        .flex_col()
                        .gap(px(2.5));

                    for (ac_id, ac_title) in &rel_acs {
                        let (st, col) = if ac_has_fail(ac_id) {
                            ("FAIL", Theme::accent_red())
                        } else if ac_is_pass(ac_id) {
                            ("PASS", Theme::accent_green())
                        } else {
                            ("PENDING", Theme::text_muted())
                        };
                        child_box = child_box.child(Self::trace_leaf_row(
                            ac_id,
                            &documents::markdown::clean_inline_markdown(ac_title),
                            st,
                            col,
                        ));
                    }
                    for (t_id, t_title) in &rel_ts {
                        let done = done_set.contains(*t_id);
                        let (st, col) = if done {
                            ("DONE", Theme::accent_green())
                        } else {
                            ("TODO", Theme::text_muted())
                        };
                        child_box = child_box.child(Self::trace_leaf_row(
                            t_id,
                            &documents::markdown::clean_inline_markdown(t_title),
                            st,
                            col,
                        ));
                    }
                    for test in &rel_vs {
                        let vid = text(&test["id"]);
                        let vtitle = {
                            let tt = text(&test["title"]);
                            if !tt.is_empty() {
                                tt
                            } else {
                                text(&test["file"])
                            }
                        };
                        let (st, col) = match text(&test["status"]) {
                            "pass" => ("PASS", Theme::accent_green()),
                            "fail" => ("FAIL", Theme::accent_red()),
                            _ => ("PENDING", Theme::text_muted()),
                        };
                        child_box = child_box.child(Self::trace_leaf_row(
                            vid,
                            &documents::markdown::clean_inline_markdown(vtitle),
                            st,
                            col,
                        ));
                    }

                    fr_wrap = fr_wrap.child(child_box);
                }

                fr_body = fr_body.child(fr_wrap);
            }

            fr_section = fr_section.child(fr_body);
            wrap = wrap.child(fr_section);
        }

        // Unlinked / orphan items (only shown if any exist)
        let orphan_acs: Vec<(&str, &str)> = ac_lines
            .iter()
            .copied()
            .filter(|(id, _)| !covered_acs.contains(id))
            .collect();
        let orphan_ts: Vec<(&str, &str)> = t_lines
            .iter()
            .copied()
            .filter(|(id, _)| !covered_ts.contains(id))
            .collect();
        let orphan_vs: Vec<&Value> = tests_list
            .iter()
            .filter(|test| !covered_vs.contains(text(&test["id"])))
            .collect();
        let orphan_total = orphan_acs.len() + orphan_ts.len() + orphan_vs.len();
        if orphan_total > 0 {
            let mut orphan_sec = div().w_full().min_w_0().flex().flex_col();
            orphan_sec = orphan_sec.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(3.))
                    .px(px(2.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("未归属项"),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(Theme::accent_amber())
                            .child(format!("{orphan_total}")),
                    ),
            );
            let mut body = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.5))
                .pt(px(4.))
                .pl(px(6.));
            for (ac_id, ac_title) in orphan_acs {
                let (st, col) = if ac_has_fail(ac_id) {
                    ("FAIL", Theme::accent_red())
                } else if ac_is_pass(ac_id) {
                    ("PASS", Theme::accent_green())
                } else {
                    ("PENDING", Theme::text_muted())
                };
                body = body.child(Self::trace_leaf_row(
                    ac_id,
                    &documents::markdown::clean_inline_markdown(ac_title),
                    st,
                    col,
                ));
            }
            for (t_id, t_title) in orphan_ts {
                let done = done_set.contains(t_id);
                let (st, col) = if done {
                    ("DONE", Theme::accent_green())
                } else {
                    ("TODO", Theme::text_muted())
                };
                body = body.child(Self::trace_leaf_row(
                    t_id,
                    &documents::markdown::clean_inline_markdown(t_title),
                    st,
                    col,
                ));
            }
            for test in orphan_vs {
                let vid = text(&test["id"]);
                let vtitle = {
                    let tt = text(&test["title"]);
                    if !tt.is_empty() {
                        tt
                    } else {
                        text(&test["file"])
                    }
                };
                let (st, col) = match text(&test["status"]) {
                    "pass" => ("PASS", Theme::accent_green()),
                    "fail" => ("FAIL", Theme::accent_red()),
                    _ => ("PENDING", Theme::text_muted()),
                };
                body = body.child(Self::trace_leaf_row(
                    vid,
                    &documents::markdown::clean_inline_markdown(vtitle),
                    st,
                    col,
                ));
            }
            wrap = wrap.child(orphan_sec.child(body));
        }

        // Associated nodes section
        if let Some(nodes_map) = t["nodes"].as_object() {
            if !nodes_map.is_empty() {
                let mut node_sec = div().w_full().min_w_0().flex().flex_col();
                node_sec = node_sec.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .py(px(3.))
                        .px(px(2.))
                        .border_b_1()
                        .border_color(Theme::border())
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child("关联节点"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Theme::text_muted())
                                .child(format!("{}", nodes_map.len())),
                        ),
                );
                let mut node_body = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .pt(px(4.))
                    .pl(px(6.));
                for (ni, (nid, nval)) in nodes_map.iter().enumerate() {
                    let scope = nval["scope"].clone();
                    let name = label(nval);
                    node_body = node_body.child(
                        div()
                            .id(("trace-node-link", ni))
                            .w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(3.))
                            .py(px(2.))
                            .rounded(px(3.))
                            .text_size(px(11.5))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.select_node_doc(scope.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .min_w(px(28.))
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::accent_blue())
                                    .child(nid.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(Theme::text_primary())
                                    .child(name),
                            ),
                    );
                }
                wrap = wrap.child(node_sec.child(node_body));
            }
        }

        wrap
    }

    fn trace_leaf_row(
        id: &str,
        title: &str,
        status: &'static str,
        status_color: gpui::Rgba,
    ) -> gpui::Div {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .py(px(1.5))
            .text_size(px(11.))
            .child(
                div()
                    .min_w(px(28.))
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::accent_blue())
                    .child(id.to_owned()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(Theme::text_secondary())
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(status_color)
                    .child(status),
            )
    }

    pub(in crate::ui::app) fn render_structured_doc(
        &self,
        doc_key: &str,
        r: Option<&Value>,
        parsed: &documents::markdown::StructuredDoc,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let m = &self.specs;
        let mut wrap = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pb(px(8.));

        if !parsed.preamble.is_empty() {
            wrap = wrap.child(render_markdown(usize::MAX / 3 - 10_000, &parsed.preamble, cx));
        }

        let tests_list: &[Value] = r.map(|rec| list(&rec["trace"]["tests"])).unwrap_or(&[]);
        let done_set: HashSet<&str> = r
            .map(|rec| list(&rec["done"]).iter().map(text).collect())
            .unwrap_or_default();

        for (si, sec) in parsed.sections.iter().enumerate() {
            let badge = if !sec.entries.is_empty() {
                if sec.entries.iter().all(|e| e.kind == "T") {
                    let done = sec
                        .entries
                        .iter()
                        .filter(|e| e.checked == Some(true) || done_set.contains(e.id.as_str()))
                        .count();
                    Some(format!("{done}/{}", sec.entries.len()))
                } else if sec.entries.iter().all(|e| e.kind == "V") {
                    let pass = sec.entries.iter().filter(|e| e.status == "pass").count();
                    Some(format!("{pass}/{}", sec.entries.len()))
                } else {
                    Some(format!("{}", sec.entries.len()))
                }
            } else if !sec.checklist.is_empty() {
                let done = sec.checklist.iter().filter(|(d, _)| *d).count();
                Some(format!("{done}/{}", sec.checklist.len()))
            } else if !sec.items.is_empty() {
                Some(format!("{}", sec.items.len()))
            } else {
                None
            };

            let mut block = div().w_full().min_w_0().flex().flex_col();

            // Fixed primary section header (no collapse/expand; only sub-items collapse)
            block = block.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .py(px(3.))
                    .px(px(2.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(sec.title.clone()),
                    )
                    .when_some(badge, |d, b| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(Theme::text_muted())
                                .child(b),
                        )
                    }),
            );

            {
                let mut content = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .pt(px(4.))
                    .pb(px(2.))
                    .pl(px(4.));

                if !sec.intro.is_empty() && sec.checklist.is_empty() {
                    content = content.child(render_markdown(
                        usize::MAX / 3 - 20_000 - si * 1000,
                        &sec.intro,
                        cx,
                    ));
                }

                // Structured FR / AC / T / V entries: left chevron + ID only, right English status
                for (ei, entry) in sec.entries.iter().enumerate() {
                    let entry_key = format!("{doc_key}:s{si}:e{ei}");
                    let entry_open = m.expanded_items.contains(&entry_key);
                    let has_detail = entry.has_detail();
                    let entry_key_click = entry_key.clone();

                    let right_status: Option<(&'static str, gpui::Rgba)> = match entry.kind {
                        "V" => Some(match entry.status {
                            "pass" => ("PASS", Theme::accent_green()),
                            "fail" => ("FAIL", Theme::accent_red()),
                            _ => ("PENDING", Theme::text_muted()),
                        }),
                        "T" => {
                            let done = entry.checked == Some(true)
                                || done_set.contains(entry.id.as_str());
                            Some(if done {
                                ("DONE", Theme::accent_green())
                            } else {
                                ("TODO", Theme::text_muted())
                            })
                        }
                        "AC" => {
                            let has_fail = tests_list.iter().any(|t| {
                                text(&t["status"]) == "fail"
                                    && list(&t["acRefs"])
                                        .iter()
                                        .any(|a| text(a) == entry.id.as_str())
                            });
                            let pass = tests_list.iter().any(|t| {
                                text(&t["status"]) == "pass"
                                    && list(&t["acRefs"])
                                        .iter()
                                        .any(|a| text(a) == entry.id.as_str())
                            });
                            Some(if has_fail {
                                ("FAIL", Theme::accent_red())
                            } else if pass {
                                ("PASS", Theme::accent_green())
                            } else {
                                ("PENDING", Theme::text_muted())
                            })
                        }
                        _ => None,
                    };

                    let raw_title = if !entry.summary.is_empty() {
                        entry.summary.as_str()
                    } else if let Some(fp) = &entry.file {
                        fp.as_str()
                    } else {
                        entry.id.as_str()
                    };
                    let title_text = documents::markdown::clean_inline_markdown(raw_title);

                    let mut header = div()
                        .id(SharedString::from(format!("spec-entry-{si}-{ei}")))
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(3.))
                        .py(px(2.5))
                        .rounded(px(3.))
                        .text_size(px(11.5))
                        .when(has_detail, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    if !a.specs.expanded_items.remove(&entry_key_click) {
                                        a.specs.expanded_items.insert(entry_key_click.clone());
                                    }
                                    cx.notify();
                                }))
                        })
                        .child(div().flex_none().child(if has_detail {
                            tree::chevron(entry_open, Theme::text_muted()).into_any_element()
                        } else {
                            div()
                                .w(px(10.))
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .child("·")
                                .into_any_element()
                        }))
                        .child(
                            div()
                                .min_w(px(28.))
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::accent_blue())
                                .child(entry.id.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(Theme::text_primary())
                                .child(title_text),
                        );

                    if let Some((status_label, status_color)) = right_status {
                        header = header.child(
                            div()
                                .flex_none()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(status_color)
                                .child(status_label),
                        );
                    } else if entry.kind == "CH" {
                        if let Some(sid) = entry.spec_ref.clone() {
                            let tip = format!("打开关联 Spec: {sid}");
                            header = header.child(
                                div()
                                    .id(SharedString::from(format!("ch-spec-link-{si}-{ei}")))
                                    .flex_none()
                                    .px(px(5.))
                                    .py(px(1.))
                                    .rounded(px(3.))
                                    .bg(Theme::bg_selected())
                                    .cursor_pointer()
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::accent_blue())
                                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                    .tooltip(tree::tooltip(tip))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |a, _, _, cx| {
                                        a.specs.side_mode = SpecSideMode::Specs;
                                        a.select_spec(&sid, false);
                                        cx.notify();
                                    }))
                                    .child("SPEC"),
                            );
                        } else if let Some(tag) = &entry.source_tag {
                            header = header.child(
                                div()
                                    .flex_none()
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_muted())
                                    .child(tag.to_ascii_uppercase()),
                            );
                        }
                    }

                    let mut entry_wrap = div().w_full().min_w_0().flex().flex_col().child(header);

                    if entry_open && has_detail {
                        let mut detail_box = div()
                            .w_full()
                            .min_w_0()
                            .ml(px(7.))
                            .pl(px(8.))
                            .py(px(3.))
                            .border_l_2()
                            .border_color(Theme::border())
                            .flex()
                            .flex_col()
                            .gap(px(3.));

                        if let Some(file_path) = &entry.file {
                            let display_path = match &entry.case {
                                Some(c) => format!("{file_path}#{c}"),
                                None => file_path.clone(),
                            };
                            let resolved_pid = r.and_then(|rec| {
                                self.resolve_test_project_id(entry.project_id.as_deref(), rec)
                            });
                            if let Some(pid) = resolved_pid {
                                let fp = file_path.clone();
                                detail_box = detail_box.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "spec-test-file-{si}-{ei}"
                                        )))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .text_color(Theme::accent_blue())
                                        .hover(|s| s.underline())
                                        .tooltip(tree::tooltip(format!("打开测试源码：{fp}")))
                                        .on_click(cx.listener(move |a, _, _, cx| {
                                            a.open_source_file(pid.clone(), fp.clone(), false);
                                            cx.notify();
                                        }))
                                        .child(display_path),
                                );
                            } else {
                                detail_box = detail_box.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(Theme::text_secondary())
                                        .child(display_path),
                                );
                            }
                        }

                        if !entry.detail.trim().is_empty() {
                            detail_box = detail_box.child(render_markdown(
                                usize::MAX / 3 - 40_000 - si * 1000 - ei,
                                &entry.detail,
                                cx,
                            ));
                        }

                        if let Some(cmd) = &entry.cmd {
                            detail_box = detail_box.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_secondary())
                                    .child(format!("cmd: {cmd}")),
                            );
                        }

                        if let Some(res) = &entry.result {
                            detail_box = detail_box.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_size(px(10.5))
                                    .text_color(match entry.status {
                                        "pass" => Theme::accent_green(),
                                        "fail" => Theme::accent_red(),
                                        _ => Theme::text_muted(),
                                    })
                                    .child(format!("result: {res}")),
                            );
                        }

                        if !entry.refs.is_empty() {
                            detail_box = detail_box.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(Theme::text_muted())
                                    .child(format!("关联：{}", entry.refs.join(" · "))),
                            );
                        }

                        entry_wrap = entry_wrap.child(detail_box);
                    }

                    content = content.child(entry_wrap);
                }

                // Plain checklists: left short prefix ID, right DONE / TODO
                if !sec.checklist.is_empty() {
                    let prefix = documents::markdown::section_prefix(&sec.title);
                    for (ci, (done, label)) in sec.checklist.iter().enumerate() {
                        let (st, col) = if *done {
                            ("DONE", Theme::accent_green())
                        } else {
                            ("TODO", Theme::text_muted())
                        };
                        content = content.child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(3.))
                                .py(px(2.))
                                .text_size(px(11.5))
                                .child(
                                    div()
                                        .w(px(10.))
                                        .flex_none()
                                        .text_size(px(10.))
                                        .text_color(Theme::text_muted())
                                        .child("·"),
                                )
                                .child(
                                    div()
                                        .min_w(px(28.))
                                        .flex_none()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::accent_blue())
                                        .child(format!("{prefix}{}", ci + 1)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(Theme::text_primary())
                                        .child(documents::markdown::clean_inline_markdown(label)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(col)
                                        .child(st),
                                ),
                        );
                    }
                }

                // Secondary items (`###` / titled bullets): unified chevron + short prefixed ID (e.g. D1, P1, BG1) + 1-line title
                let sec_prefix = documents::markdown::section_prefix(&sec.title);
                for (ii, item) in sec.items.iter().enumerate() {
                    let item_key = format!("{doc_key}:s{si}:i{ii}");
                    let item_open = m.expanded_items.contains(&item_key);
                    let has_detail = !item.detail.trim().is_empty();
                    let item_key_click = item_key.clone();
                    let item_code = format!("{sec_prefix}{}", ii + 1);
                    let clean_tag = documents::markdown::clean_inline_markdown(&item.tag);
                    let clean_summary = documents::markdown::clean_inline_markdown(&item.summary);
                    let title_line = if clean_summary.is_empty() {
                        clean_tag
                    } else if clean_tag.is_empty() {
                        clean_summary
                    } else {
                        format!("{clean_tag}：{clean_summary}")
                    };

                    let header = div()
                        .id(SharedString::from(format!("spec-item-{si}-{ii}")))
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(3.))
                        .py(px(2.5))
                        .rounded(px(3.))
                        .text_size(px(11.5))
                        .when(has_detail, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    if !a.specs.expanded_items.remove(&item_key_click) {
                                        a.specs.expanded_items.insert(item_key_click.clone());
                                    }
                                    cx.notify();
                                }))
                        })
                        .child(div().flex_none().child(if has_detail {
                            tree::chevron(item_open, Theme::text_muted()).into_any_element()
                        } else {
                            div()
                                .w(px(10.))
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .child("·")
                                .into_any_element()
                        }))
                        .child(
                            div()
                                .min_w(px(28.))
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::accent_blue())
                                .child(item_code),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(Theme::text_primary())
                                .child(title_line),
                        );

                    let mut item_wrap = div().w_full().min_w_0().flex().flex_col().child(header);

                    if item_open && has_detail {
                        item_wrap = item_wrap.child(
                            div()
                                .w_full()
                                .min_w_0()
                                .ml(px(7.))
                                .pl(px(8.))
                                .py(px(3.))
                                .border_l_2()
                                .border_color(Theme::border())
                                .child(render_markdown(
                                    usize::MAX / 3 - 50_000 - si * 1000 - ii * 10,
                                    &item.detail,
                                    cx,
                                )),
                        );
                    }

                    content = content.child(item_wrap);
                }

                block = block.child(content);
            }

            wrap = wrap.child(block);
        }

        wrap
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
            {"id":"old","stage":"done","owner":{"scope":s},"updated":20},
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
