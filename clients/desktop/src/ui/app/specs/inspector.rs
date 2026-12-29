//! The inspector follows selection. Only an explicit edit creates a draft or opens a chat.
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
                                    .child("✓"),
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
                                                .child("▾"),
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
                return root.child(right_col.child(body.child(documents::trace(r))));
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
                    body = body.child(self.render_structured_spec_doc(
                        r,
                        m.tab,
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

    fn render_structured_spec_doc(
        &self,
        r: &Value,
        tab: &str,
        parsed: &documents::markdown::StructuredDoc,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let m = &self.specs;
        let spec_id = text(&r["id"]);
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

        let tests_list = list(&r["trace"]["tests"]);
        let done_set: HashSet<&str> = list(&r["done"]).iter().map(text).collect();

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

                // Structured FR / AC / T / V entries: 1-line collapsible title, click to expand details
                for (ei, entry) in sec.entries.iter().enumerate() {
                    let entry_key = format!("{spec_id}:{tab}:s{si}:e{ei}");
                    let entry_open = m.expanded_items.contains(&entry_key);
                    let has_detail = entry.has_detail();
                    let entry_key_click = entry_key.clone();

                    let (show_check, sym, sym_color, is_done) = match entry.kind {
                        "V" => {
                            let (s, c) = match entry.status {
                                "pass" => ("✓", Theme::accent_green()),
                                "fail" => ("✗", Theme::accent_red()),
                                _ => ("○", Theme::text_muted()),
                            };
                            (true, s, c, entry.status == "pass")
                        }
                        "T" => {
                            let done = entry.checked == Some(true)
                                || done_set.contains(entry.id.as_str());
                            (
                                true,
                                if done { "✓" } else { "○" },
                                if done {
                                    Theme::accent_green()
                                } else {
                                    Theme::text_muted()
                                },
                                done,
                            )
                        }
                        "AC" => {
                            let done = tests_list.iter().any(|t| {
                                text(&t["status"]) == "pass"
                                    && list(&t["acRefs"])
                                        .iter()
                                        .any(|a| text(a) == entry.id.as_str())
                            });
                            (
                                true,
                                if done { "✓" } else { "○" },
                                if done {
                                    Theme::accent_green()
                                } else {
                                    Theme::text_muted()
                                },
                                done,
                            )
                        }
                        _ => (false, "", Theme::text_muted(), false),
                    };

                    let title_text = if !entry.summary.is_empty() {
                        entry.summary.clone()
                    } else if let Some(fp) = &entry.file {
                        fp.clone()
                    } else {
                        entry.id.clone()
                    };

                    let mut header = div()
                        .id(SharedString::from(format!("spec-entry-{si}-{ei}")))
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(5.))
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
                        }));

                    if show_check {
                        header = header.child(
                            div()
                                .w(px(11.))
                                .flex_none()
                                .text_color(sym_color)
                                .child(sym),
                        );
                    }

                    header = header
                        .child(
                            div()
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
                                .when(is_done && entry.kind == "T", |d| d.opacity(0.68))
                                .child(title_text),
                        );

                    if entry.kind == "V" {
                        let (status_label, status_color) = match entry.status {
                            "pass" => ("PASS", Theme::accent_green()),
                            "fail" => ("FAIL", Theme::accent_red()),
                            _ => ("PENDING", Theme::text_muted()),
                        };
                        header = header.child(
                            div()
                                .flex_none()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(status_color)
                                .child(status_label),
                        );
                    } else if !entry.refs.is_empty() {
                        header = header.child(
                            div()
                                .flex_none()
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .child(entry.refs.join(" · ")),
                        );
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
                            let resolved_pid =
                                self.resolve_test_project_id(entry.project_id.as_deref(), r);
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

                        if entry.kind == "V" && !entry.refs.is_empty() {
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

                // Plain checklists (for non-numbered checklist sections)
                if !sec.checklist.is_empty() {
                    for (done, label) in &sec.checklist {
                        content = content.child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(5.))
                                .py(px(1.))
                                .text_size(px(11.5))
                                .child(
                                    div()
                                        .w(px(11.))
                                        .flex_none()
                                        .mt(px(1.))
                                        .text_color(if *done {
                                            Theme::accent_green()
                                        } else {
                                            Theme::text_muted()
                                        })
                                        .child(if *done { "✓" } else { "○" }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_color(if *done {
                                            Theme::text_muted()
                                        } else {
                                            Theme::text_primary()
                                        })
                                        .child(label.clone()),
                                ),
                        );
                    }
                }

                // Minimalist `###` / titled-bullet collapsible items: unified 1-line style matching FR/AC/T/V
                for (ii, item) in sec.items.iter().enumerate() {
                    let item_key = format!("{spec_id}:{tab}:s{si}:i{ii}");
                    let item_open = m.expanded_items.contains(&item_key);
                    let has_detail = !item.detail.trim().is_empty();
                    let item_key_click = item_key.clone();

                    let mut header = div()
                        .id(SharedString::from(format!("spec-item-{si}-{ii}")))
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(5.))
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
                        }));

                    if !item.summary.is_empty() {
                        header = header
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::accent_blue())
                                    .child(item.tag.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(Theme::text_primary())
                                    .child(item.summary.clone()),
                            );
                    } else {
                        header = header.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(Theme::text_primary())
                                .child(item.tag.clone()),
                        );
                    }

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
