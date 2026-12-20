use super::*;
use crate::api::types::{BusinessModule, Feature};

impl CodialApp {
    pub(super) fn module_inspector(&self) -> gpui::Div {
        let mut d = div()
            .p(px(15.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_size(px(13.))
            .text_color(Theme::text_secondary());
        if let Some(m) = self
            .facts
            .domains
            .domains
            .iter()
            .find(|m| self.selected_node_id == Some(format!("module:{}", m.id)))
        {
            d = d
                .child(
                    div()
                        .text_color(Theme::text_primary())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(m.name.clone()),
                )
                .child(format!("{} 条功能链路", m.chain_ids.len()))
                .child(m.summary.clone().unwrap_or_default())
                .child("单击画布节点或方法查看详情，双击在工程目录中定位。");
        }
        d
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
                    self.reveal_target = Some(
                        if unit.unit_id == base
                            && unit
                                .primary_methods
                                .iter()
                                .chain(&unit.helper_methods)
                                .any(|m| m.id == id)
                        {
                            id.to_string()
                        } else {
                            unit.unit_id.clone()
                        },
                    );
                    self.tree_anchor.scroll_to(window, cx);
                    let entity = cx.entity();
                    window.on_next_frame(move |_, cx| entity.update(cx, |_, cx| cx.notify()));
                    let p = &project.project_id;
                    self.expanded_nodes.extend([
                        format!("proj:{p}"),
                        format!("base:{p}"),
                        format!("cat:{p}:{}", cat.category),
                        format!("unit:{}", unit.unit_id),
                    ]);
                    if unit.helper_methods.iter().any(|m| m.id == id) {
                        self.expanded_nodes.insert(format!("helpers:{base}"));
                    }
                    return;
                }
            }
        }
    }

    pub(super) fn open_module(&mut self, id: &str, title: &str, feature: Option<String>) {
        if self.layout.docs_active() && self.spec.id!=id {self.show_docs(id,"module");}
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

    fn section(
        &self,
        key: String,
        name: &'static str,
        count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.expanded_nodes.contains(&key);
        div()
            .id(SharedString::from(key.clone()))
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(5.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(Theme::bg_hover()))
            .text_size(px(12.))
            .text_color(Theme::text_primary())
            .font_weight(FontWeight::SEMIBOLD)
            .child(if open { "▾" } else { "▸" })
            .child(div().flex_1().child(name))
            .child(
                div()
                    .text_size(px(11.))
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
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(self.section(key.clone(), "业务模块", modules.len(), cx));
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
                body = body.child(self.section(pending.clone(), "未归类功能", remaining.len(), cx));
                if self.expanded_nodes.contains(&pending) {
                    for f in remaining {
                        body = body.child(self.feature_row(None, f, &f.label, cx));
                    }
                }
            } else if index.is_empty() {
                body = body.child(
                    div()
                        .pl(px(28.))
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无功能链路"),
                );
            }
        }
        body.child(self.section(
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
        let open = self.expanded_nodes.contains(&key);
        let active =
            self.selected_node_id.as_ref() == Some(&key) && self.selected_feature.is_none();
        let source = match m.confirmed_by.as_deref() {
            Some("human") => "人工",
            Some("agent") => "Agent",
            _ => "自动",
        };
        let docs_id=m.id.clone();
        let mut group = div().flex().flex_col().child(
            div()
                .flex()
                .items_center()
                .pl(px(24.))
                .pr(px(6.))
                .gap(px(5.))
                .rounded(px(4.))
                .text_size(px(12.))
                .when(active, |d| d.bg(Theme::bg_selected()))
                .hover(|s| s.bg(Theme::bg_hover()))
                .child(
                    div()
                        .id(SharedString::from(format!("fold-{key}")))
                        .p(px(4.))
                        .cursor_pointer()
                        .child(if open { "▾" } else { "▸" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_expand(key.clone());
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("open-{id}")))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .py(px(5.))
                        .cursor_pointer()
                        .text_color(if active {
                            Theme::accent_blue()
                        } else {
                            Theme::text_primary()
                        })
                        .child(name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_module(&id, &name, None);
                            cx.notify();
                        })),
                )
                .child(div().id(SharedString::from(format!("docs-{docs_id}"))).text_size(px(11.)).text_color(Theme::accent_blue()).cursor_pointer().p(px(3.)).rounded(px(4.)).hover(|s|s.bg(Theme::bg_selected())).child("文档")
                    .on_click(cx.listener(move|a,_,_,cx|{a.show_docs(&docs_id,"module");cx.notify();})))
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(if source == "Agent" {
                            Theme::accent_purple()
                        } else {
                            Theme::text_muted()
                        })
                        .child(source),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(Theme::text_secondary())
                        .child(features.len().to_string()),
                ),
        );
        if open {
            for (f, label) in features {
                group = group.child(self.feature_row(Some(m), f, label, cx));
            }
        }
        group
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
        div()
            .id(SharedString::from(format!(
                "feature-{}-{id}",
                m.map_or("", |m| m.id.as_str())
            )))
            .flex()
            .items_center()
            .gap(px(7.))
            .pl(px(48.))
            .py(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(selected, |d| d.bg(Theme::bg_selected()))
            .hover(|d| d.bg(Theme::bg_hover()))
            .text_size(px(12.))
            .child(div().text_color(Theme::accent_green()).child("ƒ"))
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
