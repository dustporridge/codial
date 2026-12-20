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
    Workspace,
}

impl Selection {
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
        }
    }
}

impl CodialApp {
    pub(in crate::ui::app) fn inspect_overview(&mut self, project: Option<String>) {
        self.sidebar_collapsed = false;
        self.layout.show_inspector();
        self.inspected = None;
        self.selected_feature = None;
        self.selected_node_id = Some(
            project
                .map(|p| format!("project:{p}"))
                .unwrap_or_else(|| "workspace".into()),
        );
    }

    pub(in crate::ui::app) fn inspector_selection(&self) -> Selection {
        if let Some(unit) = self.inspected.as_deref().and_then(|s| s.split('#').next()) {
            return Selection::Unit(unit.to_owned());
        }
        let id = self.selected_node_id.as_deref().unwrap_or_default();
        if let Some(mid) = id.strip_prefix("module:") {
            return Selection::Module(mid.to_owned());
        }
        if id == "workspace" {
            return Selection::Workspace;
        }
        if let Some(pid) = id.strip_prefix("project:") {
            return Selection::Project(pid.to_owned());
        }
        if let Some(did) = &self.domains.active {
            return Selection::Domain(did.clone());
        }
        self.selected_project_filter
            .clone()
            .map(Selection::Project)
            .unwrap_or(Selection::Workspace)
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

    pub(in crate::ui::app) fn directory_detail(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let m = &self.specs;
        if !m.directory {
            return None;
        }
        let d = &m.record["definition"];
        let mut top = row().child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(if d.is_null() {
                    "工作区 Spec".to_owned()
                } else {
                    text(&d["title"]).to_owned()
                }),
        );
        if !m.editing() && !m.busy {
            top = top.child(button("back-node", "返回节点", false, cx, |a, _| {
                a.specs.directory = false;
                a.specs.managing = false;
                a.specs.picker = "";
                a.specs.tab = "spec";
                a.read_preferred_spec()
            }))
        }
        let mut root = div()
            .flex_none()
            .px(px(12.))
            .py(px(9.))
            .border_b_1()
            .border_color(Theme::border())
            .text_size(px(13.))
            .child(top);
        if !d.is_null() && !m.managing {
            let links = nodes(d);
            root = root.child(hint(format!("关联节点 ({})", links.len())).mt(px(6.)));
            let mut body = div()
                .id("spec-details-targets")
                .max_h(px(125.))
                .overflow_y_scroll();
            for n in links {
                body = body.child(
                    hint(format!(
                        "{} · {}",
                        role_label(text(&n["role"])),
                        m.name(&n["scope"])
                    ))
                    .mt(px(4.)),
                )
            }
            root = root.child(body)
        }
        Some(root)
    }

    #[allow(dead_code)]
    fn related_list(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;
        let items: Vec<_> = m
            .entries()
            .iter()
            .filter(|r| associated(r, &m.scope))
            .collect();
        let mut head = row().child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("关联 Spec ({})", items.len())),
        );
        if !m.index.is_null() && !m.busy && self.health.as_ref().is_some_and(|h| !h.read_only) {
            head = head
                .child(button("node-attach", "关联已有", false, cx, |a, _| {
                    a.specs.managing = true;
                    a.specs.picker = "attach"
                }))
                .child(button("node-new", "＋ 新建", false, cx, |a, cx| {
                    a.new_spec(false, None, cx)
                }))
        }
        let mut root = div().flex_none().px(px(12.)).pt(px(9.)).child(head);
        let mut rows = div()
            .id(SharedString::from(format!("spec-related-{}", m.scope)))
            .max_h(px(98.))
            .overflow_y_scroll();
        for item in items {
            let id = text(&item["id"]).to_owned();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("spec-related-{id}")))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .py(px(5.))
                    .px(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(m.record["id"] == item["id"], |d| {
                        d.bg(Theme::bg_selected()).text_color(Theme::accent_blue())
                    })
                    .hover(|d| d.bg(Theme::bg_hover()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(text(&item["title"]).to_owned()),
                    )
                    .child(hint(role_label(role(item, &m.scope).unwrap_or_default())))
                    .child(hint(stage(item)))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.select_spec(&id, false);
                        cx.notify()
                    })),
            )
        }
        root = root.child(hint(m.name(&m.scope)).my(px(4.)));
        root.child(rows)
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
        if !m.directory && m.scope.is_null() {
            return root.child(hint("当前节点暂无可用的 Spec 范围").p(px(12.)));
        }

        // Left sidebar inside bottom panel: Directory detail or Related Spec list
        let left_col = if let Some(dir) = self.directory_detail(cx) {
            div()
                .w(px(250.0))
                .flex_none()
                .h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .border_r_1()
                .border_color(Theme::border())
                .overflow_hidden()
                .child(dir)
        } else {
            let items: Vec<_> = m
                .entries()
                .iter()
                .filter(|r| associated(r, &m.scope))
                .collect();
            let mut head = row().child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(12.0))
                    .child(format!("关联 Spec ({})", items.len())),
            );
            if !m.index.is_null()
                && !m.busy
                && self.health.as_ref().is_some_and(|h| !h.read_only)
            {
                head = head
                    .child(button("node-attach", "关联", false, cx, |a, _| {
                        a.specs.managing = true;
                        a.specs.picker = "attach"
                    }))
                    .child(button("node-new", "＋ 新建", false, cx, |a, cx| {
                        a.new_spec(false, None, cx)
                    }));
            }
            let mut rows = div()
                .id(SharedString::from(format!("bottom-spec-related-{}", m.scope)))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(6.0))
                .pb(px(8.0));
            if items.is_empty() {
                rows = rows.child(hint("当前范围暂无关联 Spec").px(px(6.0)).py(px(6.0)));
            }
            for item in items {
                let id = text(&item["id"]).to_owned();
                rows = rows.child(
                    div()
                        .id(SharedString::from(format!("bottom-spec-item-{id}")))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .py(px(4.))
                        .px(px(6.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .when(m.record["id"] == item["id"], |d| {
                            d.bg(Theme::bg_selected()).text_color(Theme::accent_blue())
                        })
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.0))
                                .child(text(&item["title"]).to_owned()),
                        )
                        .child(hint(role_label(role(item, &m.scope).unwrap_or_default())))
                        .child(hint(stage(item)))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.select_spec(&id, false);
                            cx.notify()
                        })),
                );
            }
            div()
                .w(px(250.0))
                .flex_none()
                .h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .border_r_1()
                .border_color(Theme::border())
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .px(px(10.0))
                        .pt(px(8.0))
                        .pb(px(6.0))
                        .border_b_1()
                        .border_color(Theme::border())
                        .child(head)
                        .child(hint(m.name(&m.scope)).mt(px(3.0))),
                )
                .child(rows)
        };

        // Right main content inside bottom panel: Spec / Execution doc viewer
        let r = &m.record;
        let d = &r["definition"];
        let mut nav = row()
            .flex_none()
            .px(px(12.))
            .py(px(6.))
            .border_b_1()
            .border_color(Theme::border());
        for (key, title) in [("spec", "需求设计"), ("execution", "开发验证")] {
            nav = nav.child(button(
                format!("bottom-doc-{key}"),
                title,
                key == m.tab,
                cx,
                move |a, _| a.specs.tab = key,
            ));
        }
        if !r.is_null() {
            nav = nav.child(hint(format!("{} · v{}", stage(r), r["revision"])).ml(px(6.)));
        }
        nav = nav.child(div().flex_1());
        if !m.busy {
            if !m.message.is_empty() {
                nav = nav.child(button("bottom-reload-doc", "刷新", false, cx, |a, _| {
                    a.spec_request("index", String::new(), Value::Null)
                }));
            } else if !r.is_null()
                && self.health.as_ref().is_some_and(|h| !h.read_only)
                && !matches!(text(&r["stage"]), "archived" | "cancelled")
            {
                nav = nav.child(button("bottom-spec-nodes", "关联节点", false, cx, |a, _| {
                    a.specs.associations = Some(nodes(&a.specs.record["definition"]));
                    a.specs.managing = true;
                    a.specs.picker = "nodes";
                }));
            }
            if !m.index.is_null() {
                nav = nav.child(button("bottom-doc-more", "管理", false, cx, |a, _| {
                    a.specs.managing = true
                }))
            }
        }

        let mut right_col = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(nav);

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
            body = body.child(hint("暂无关联文档，可在左侧选择已有 Spec 或点击「＋ 新建」"));
        } else {
            let doc = text(&d[m.tab]);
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

    #[allow(dead_code)]
    pub(in crate::ui::app) fn node_documents(&self, tab: u64, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;
        if m.managing {
            return self.manage_records(cx);
        }
        let mut root = div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .text_color(Theme::text_primary())
            .overflow_hidden();
        if !self.connected {
            return root.child(hint("连接服务后可查看 Spec").p(px(12.)));
        }
        if !m.directory {
            if m.scope.is_null() {
                return root.child(hint("当前节点暂无可用的 Spec 范围").p(px(12.)));
            }
            root = root.child(self.related_list(cx));
        }
        let r = &m.record;
        let d = &r["definition"];
        let mut nav = row().flex_none().px(px(12.)).py(px(9.));
        for (key, title) in [("spec", "需求设计"), ("execution", "开发验证")] {
            nav = nav.child(button(
                format!("node-doc-{key}"),
                title,
                key == m.tab,
                cx,
                move |a, _| a.specs.tab = key,
            ));
        }
        nav = nav.child(div().flex_1());
        if !m.busy {
            if !m.message.is_empty() {
                nav = nav.child(button("reload-doc", "刷新", false, cx, |a, _| {
                    a.spec_request("index", String::new(), Value::Null)
                }));
            } else if !r.is_null()
                && self.health.as_ref().is_some_and(|h| !h.read_only)
                && !matches!(text(&r["stage"]), "archived" | "cancelled")
            {
                nav = nav.child(button("spec-nodes", "关联节点", false, cx, |a, _| {
                    a.specs.associations = Some(nodes(&a.specs.record["definition"]));
                    a.specs.managing = true;
                    a.specs.picker = "nodes";
                }));
            }
            if !m.index.is_null() {
                nav = nav.child(button("doc-more", "更多", false, cx, |a, _| {
                    a.specs.managing = true
                }))
            }
        }
        root = root.child(nav);
        if m.busy {
            return root.child(hint("正在读取文档…").px(px(12.)));
        }
        if !m.message.is_empty() {
            root = root.child(
                hint(m.message.clone())
                    .px(px(12.))
                    .text_color(Theme::accent_amber()),
            )
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "node-doc-{tab}-{}-{}",
                text(&r["id"]),
                m.tab
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(12.));
        if !r.is_null() {
            body = body.child(hint(format!("{} · v{}", stage(r), r["revision"])).mb(px(7.)));
        } else {
            return root.child(body.child(hint("暂无关联文档")));
        }
        let doc = text(&d[m.tab]);
        if doc.trim().is_empty() {
            body = body.child(
                hint(if m.tab == "execution" {
                    "暂无开发验证文档"
                } else {
                    "暂无需求设计文档"
                })
                .mt(px(14.)),
            )
        } else {
            body = body.child(render_markdown(usize::MAX / 3, doc, cx))
        }
        root.child(body)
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
