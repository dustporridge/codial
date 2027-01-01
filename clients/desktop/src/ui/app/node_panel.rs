//! Bottom drawer `Node` tab: sub-canvas / status document on the left + collapsible directory on the right.
use super::*;
use crate::ui::components::{Icon, glyph};
use serde_json::{Value, json};

pub(super) const NODE_PREVIEW_TAB_ID: u64 = u64::MAX - 1;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum NodePanelMode {
    #[default]
    Workspace,
    Project(String),
    Module(String),
}

#[derive(Debug)]
pub(super) struct NodePanelState {
    pub(super) mode: NodePanelMode,
    pub(super) show_doc: bool,
    pub(super) preview_module_id: Option<String>,
    pub(super) expanded_projects: HashSet<String>,
}

impl Default for NodePanelState {
    fn default() -> Self {
        Self {
            mode: NodePanelMode::Workspace,
            show_doc: true,
            preview_module_id: None,
            expanded_projects: HashSet::new(),
        }
    }
}

impl CodialApp {
    fn first_module_id(&self, project_id: Option<&str>) -> Option<String> {
        self.facts
            .domains
            .domains
            .iter()
            .find(|m| project_id.is_none_or(|pid| m.project_id == pid))
            .map(|m| m.id.clone())
    }

    pub(super) fn node_panel_doc_scope(&self) -> Option<Value> {
        match &self.node_panel.mode {
            NodePanelMode::Workspace => Some(json!({ "kind": "workspace" })),
            NodePanelMode::Project(pid) => Some(json!({
                "kind": "project",
                "projectId": pid,
            })),
            NodePanelMode::Module(mid) => {
                let m = self.facts.domains.domains.iter().find(|m| m.id == *mid)?;
                Some(json!({
                    "kind": "module",
                    "projectId": m.project_id,
                    "moduleId": m.id,
                }))
            }
        }
    }

    fn node_panel_doc_status(&self, scope: &Value) -> &'static str {
        for node in self.note_doc_nodes() {
            if &node["scope"] == scope {
                return match node["status"].as_str().unwrap_or("") {
                    "clean" => "clean",
                    "stale" => "stale",
                    "missing" => "missing",
                    _ => "",
                };
            }
        }
        ""
    }

    pub(super) fn sync_node_panel_workspace(&mut self) {
        self.node_panel.mode = NodePanelMode::Workspace;
        self.node_panel.show_doc = true;
        let valid = self.node_panel.preview_module_id.as_deref().is_some_and(|mid| {
            self.facts.domains.domains.iter().any(|m| m.id == mid)
        });
        if !valid {
            self.node_panel.preview_module_id = self.first_module_id(None);
        }
        self.follow_node_panel_note();
    }

    pub(super) fn sync_node_panel_project(&mut self, project_id: &str) {
        self.node_panel.mode = NodePanelMode::Project(project_id.to_owned());
        self.node_panel.show_doc = true;
        let valid = self.node_panel.preview_module_id.as_deref().is_some_and(|mid| {
            self.facts
                .domains
                .domains
                .iter()
                .any(|m| m.id == mid && m.project_id == project_id)
        });
        if !valid {
            self.node_panel.preview_module_id = self.first_module_id(Some(project_id));
            self.canvas_viewports.remove(&NODE_PREVIEW_TAB_ID);
        }
        self.follow_node_panel_note();
    }

    pub(super) fn sync_node_panel_module(&mut self, module_id: &str) {
        let changed = self.node_panel.preview_module_id.as_deref() != Some(module_id);
        self.node_panel.mode = NodePanelMode::Module(module_id.to_owned());
        self.node_panel.show_doc = false;
        self.node_panel.preview_module_id = Some(module_id.to_owned());
        if changed {
            self.canvas_viewports.remove(&NODE_PREVIEW_TAB_ID);
        }
        self.fetch_relations_if_needed(&format!("module:{module_id}"));
    }

    /// Double-clicking a module card in the workbench / project swimlane focuses it inside
    /// the bottom Node tab sub-canvas without navigating away from the main canvas.
    pub(super) fn focus_node_panel_module_from_workbench(
        &mut self,
        project_id: &str,
        module_id: &str,
        feature: Option<String>,
    ) {
        let changed = self.node_panel.preview_module_id.as_deref() != Some(module_id);
        self.node_panel.show_doc = false;
        self.node_panel.preview_module_id = Some(module_id.to_owned());
        self.node_panel.expanded_projects.insert(project_id.to_owned());
        let default_vp = self.default_viewport_for(NODE_PREVIEW_TAB_ID);
        let vp = self.viewport_mut(NODE_PREVIEW_TAB_ID);
        if changed {
            *vp = default_vp;
        }
        if vp.feature != feature {
            vp.feature = feature;
            vp.initialized = false;
            vp.auto_fit = true;
            vp.selected_edge = None;
        }
        self.bottom_panel_open = true;
        self.bottom_panel_tab = BottomPanelTab::Node;
        self.terminal_cwd_menu_open = false;
        self.fetch_relations_if_needed(&format!("module:{module_id}"));
    }

    pub(super) fn select_node_panel_preview_module(&mut self, module_id: &str) {
        let changed = self.node_panel.preview_module_id.as_deref() != Some(module_id);
        self.node_panel.show_doc = false;
        self.node_panel.preview_module_id = Some(module_id.to_owned());
        if changed {
            self.canvas_viewports.remove(&NODE_PREVIEW_TAB_ID);
        } else if let Some(vp) = self.canvas_viewports.get_mut(&NODE_PREVIEW_TAB_ID) {
            if vp.feature.take().is_some() {
                vp.initialized = false;
                vp.auto_fit = true;
                vp.selected_edge = None;
            }
        }
        self.fetch_relations_if_needed(&format!("module:{module_id}"));
    }

    pub(super) fn select_node_panel_primary_doc(&mut self) {
        self.node_panel.show_doc = true;
        self.follow_node_panel_note();
    }

    pub(super) fn toggle_node_panel_feature(&mut self, chain_id: &str) {
        let was_doc = self.node_panel.show_doc;
        self.node_panel.show_doc = false;
        let vp = self.viewport_mut(NODE_PREVIEW_TAB_ID);
        if !was_doc && vp.feature.as_deref() == Some(chain_id) {
            vp.feature = None;
        } else {
            vp.feature = Some(chain_id.to_owned());
        }
        vp.selected_edge = None;
        if let Some(m) = self.active_node_panel_module() {
            let mid = m.id.clone();
            self.fetch_relations_if_needed(&format!("module:{mid}"));
        }
    }

    pub(super) fn active_node_panel_module(&self) -> Option<&crate::api::types::BusinessModule> {
        let target_id = match &self.node_panel.mode {
            NodePanelMode::Module(mid) => Some(mid.as_str()),
            NodePanelMode::Workspace | NodePanelMode::Project(_) => {
                self.node_panel.preview_module_id.as_deref()
            }
        };
        if let Some(id) = target_id {
            if let Some(m) = self.facts.domains.domains.iter().find(|m| m.id == id) {
                return Some(m);
            }
        }
        match &self.node_panel.mode {
            NodePanelMode::Project(pid) => self
                .facts
                .domains
                .domains
                .iter()
                .find(|m| m.project_id == *pid),
            NodePanelMode::Workspace => self.facts.domains.domains.first(),
            NodePanelMode::Module(_) => None,
        }
    }

    pub(super) fn ensure_node_panel_loaded(&mut self) {
        if self.node_panel.show_doc {
            self.follow_node_panel_note();
        }
        if let Some(m) = self.active_node_panel_module() {
            let mid = m.id.clone();
            if self.node_panel.preview_module_id.is_none() {
                self.node_panel.preview_module_id = Some(mid.clone());
            }
            if !self.node_panel.show_doc || matches!(self.node_panel.mode, NodePanelMode::Module(_)) {
                self.fetch_relations_if_needed(&format!("module:{mid}"));
            }
        }
    }

    pub(super) fn render_node_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let active_module = self.active_node_panel_module();
        let active_mid = active_module.map(|m| m.id.clone());

        let left_pane = if self.node_panel.show_doc {
            let back_btn = if matches!(self.node_panel.mode, NodePanelMode::Module(_)) {
                Some(
                    div()
                        .id("node-panel-back-subcanvas")
                        .flex_none()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .text_size(px(10.5))
                        .text_color(Theme::text_secondary())
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .tooltip(tree::tooltip("切回当前模块子画布"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.node_panel.show_doc = false;
                            if let Some(m) = this.active_node_panel_module() {
                                let mid = m.id.clone();
                                this.fetch_relations_if_needed(&format!("module:{mid}"));
                            }
                            cx.notify();
                        }))
                        .child("返回子画布")
                        .into_any_element(),
                )
            } else {
                None
            };
            self.render_note_panel_body(
                knowledge::NoteSlot::NodePanel,
                self.node_panel_doc_scope(),
                "node-panel-note",
                back_btn,
                cx,
            )
            .into_any_element()
        } else if let Some(m) = active_module {
            let center_id = format!("module:{}", m.id);
            let proj_name = self
                .tree
                .iter()
                .find(|p| p.project_id == m.project_id)
                .map(|p| p.project_name.as_str())
                .unwrap_or(&m.project_id);
            let is_module_mode = matches!(self.node_panel.mode, NodePanelMode::Module(_));
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(Theme::bg_canvas())
                .child(
                    div()
                        .flex_none()
                        .h(px(30.0))
                        .px(px(10.0))
                        .border_b_1()
                        .border_color(Theme::border())
                        .bg(Theme::bg_panel_header())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(glyph(Icon::Layers, Theme::accent_blue()))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(format!(
                                            "{proj_name} · {}",
                                            m.name
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .when(is_module_mode, |d| {
                                    d.child(
                                        div()
                                            .id("node-subcanvas-open-doc")
                                            .flex_none()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .text_size(px(10.5))
                                            .text_color(Theme::text_secondary())
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(Theme::bg_hover())
                                                    .text_color(Theme::text_primary())
                                            })
                                            .tooltip(tree::tooltip("查看当前模块状态文档"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.select_node_panel_primary_doc();
                                                cx.notify();
                                            }))
                                            .child("状态文档"),
                                    )
                                })
                                .child(
                                    div()
                                        .id("node-subcanvas-reset")
                                        .flex_none()
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.canvas_viewports.remove(&NODE_PREVIEW_TAB_ID);
                                            cx.notify();
                                        }))
                                        .child("重置视图"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.render_canvas_tab(
                            NODE_PREVIEW_TAB_ID,
                            Some(&center_id),
                            false,
                            cx,
                        )),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(Theme::bg_canvas())
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child("在右侧选择一个模块以查看其内部结构")
                .into_any_element()
        };

        let right_list = self.render_node_panel_right_list(active_mid.as_deref(), cx);

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_row()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(left_pane)
            .child(self.render_bottom_right_resize_handle(cx))
            .child(right_list)
            .into_any_element()
    }

    fn render_node_panel_primary_row(
        &self,
        id: &'static str,
        label: String,
        subtitle: &'static str,
        scope: Option<Value>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let selected = self.node_panel.show_doc;
        let status = scope
            .as_ref()
            .map(|s| self.node_panel_doc_status(s))
            .unwrap_or("");
        let (dot_color, dot_tip) = match status {
            "clean" => (Some(Theme::accent_green()), "状态文档已同步"),
            "stale" => (Some(Theme::accent_amber()), "事实已变化，待更新"),
            "missing" => (Some(Theme::text_muted()), "尚未生成状态文档"),
            _ => (None, ""),
        };
        div()
            .id(id)
            .flex_none()
            .h(px(28.0))
            .px(px(8.0))
            .border_b_1()
            .border_color(Theme::border())
            .bg(if selected {
                Theme::bg_selected()
            } else {
                Theme::bg_panel_header()
            })
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .hover(|s| s.bg(Theme::bg_hover()))
            .tooltip(tree::tooltip(format!("{label} · 点击查看状态文档")))
            .on_click(cx.listener(|this, _, _, cx| {
                this.select_node_panel_primary_doc();
                cx.notify();
            }))
            .child(glyph(
                Icon::Document,
                if selected {
                    Theme::accent_blue()
                } else {
                    Theme::text_secondary()
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if selected {
                        Theme::accent_blue()
                    } else {
                        Theme::text_primary()
                    })
                    .child(SharedString::from(label)),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(9.5))
                    .text_color(Theme::text_muted())
                    .child(subtitle),
            )
            .when_some(dot_color, |d, color| {
                d.child(
                    div()
                        .id(SharedString::from(format!("{id}-dot")))
                        .size(px(6.0))
                        .rounded(px(99.0))
                        .bg(color)
                        .flex_none()
                        .tooltip(tree::tooltip(dot_tip)),
                )
            })
    }

    fn render_node_panel_right_list(
        &self,
        active_mid: Option<&str>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let container = div()
            .w(px(self.bottom_right_list_width))
            .flex_none()
            .h_full()
            .min_h_0()
            .bg(Theme::bg_panel())
            .flex()
            .flex_col()
            .overflow_hidden();

        let (primary_header, list_body) = match &self.node_panel.mode {
            NodePanelMode::Workspace => {
                let header = self.render_node_panel_primary_row(
                    "node-panel-primary-ws",
                    format!("项目工作台 · {}", self.current_workspace_name()),
                    "状态文档",
                    Some(json!({ "kind": "workspace" })),
                    cx,
                );
                let mut scroll = div()
                    .id("node-panel-ws-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py(px(4.0))
                    .px(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0));

                if self.tree.is_empty() {
                    scroll = scroll.child(
                        div()
                            .p(px(12.0))
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .child("当前工作区暂无工程"),
                    );
                } else {
                    for proj in &self.tree {
                        let pid = proj.project_id.clone();
                        let open = self.node_panel.expanded_projects.contains(&pid);
                        let mods: Vec<_> = self
                            .facts
                            .domains
                            .domains
                            .iter()
                            .filter(|m| m.project_id == pid)
                            .collect();
                        let pid_toggle = pid.clone();
                        scroll = scroll.child(
                            div()
                                .id(SharedString::from(format!("node-ws-proj-{pid}")))
                                .h(px(24.0))
                                .px(px(6.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.node_panel.expanded_projects.remove(&pid_toggle) {
                                        this.node_panel
                                            .expanded_projects
                                            .insert(pid_toggle.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(tree::chevron(open, Theme::text_muted()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(proj.project_name.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_muted())
                                        .child(mods.len().to_string()),
                                ),
                        );
                        if open {
                            if mods.is_empty() {
                                scroll = scroll.child(
                                    div()
                                        .pl(px(22.0))
                                        .py(px(3.0))
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_muted())
                                        .child("暂无模块"),
                                );
                            } else {
                                for m in mods {
                                    scroll = scroll.child(self.render_node_panel_module_row(
                                        m,
                                        !self.node_panel.show_doc
                                            && active_mid == Some(m.id.as_str()),
                                        true,
                                        cx,
                                    ));
                                }
                            }
                        }
                    }
                }
                (header, scroll)
            }
            NodePanelMode::Project(pid) => {
                let pname = self
                    .tree
                    .iter()
                    .find(|p| p.project_id == *pid)
                    .map(|p| p.project_name.as_str())
                    .unwrap_or(pid);
                let mods: Vec<_> = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .filter(|m| m.project_id == *pid)
                    .collect();
                let header = self.render_node_panel_primary_row(
                    "node-panel-primary-proj",
                    pname.to_owned(),
                    "状态文档",
                    Some(json!({ "kind": "project", "projectId": pid })),
                    cx,
                );
                let mut scroll = div()
                    .id("node-panel-proj-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py(px(4.0))
                    .px(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0));

                if mods.is_empty() {
                    scroll = scroll.child(
                        div()
                            .p(px(12.0))
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .child("当前工程暂无模块"),
                    );
                } else {
                    for m in mods {
                        scroll = scroll.child(self.render_node_panel_module_row(
                            m,
                            !self.node_panel.show_doc && active_mid == Some(m.id.as_str()),
                            false,
                            cx,
                        ));
                    }
                }
                (header, scroll)
            }
            NodePanelMode::Module(mid) => {
                let module_obj = self.facts.domains.domains.iter().find(|m| m.id == *mid);
                let mname = module_obj.map(|m| m.name.as_str()).unwrap_or(mid);
                let mod_scope = module_obj.map(|m| {
                    json!({
                        "kind": "module",
                        "projectId": m.project_id,
                        "moduleId": m.id,
                    })
                });
                let active_feature = if self.node_panel.show_doc {
                    None
                } else {
                    self.viewport_for(NODE_PREVIEW_TAB_ID).feature
                };
                let header = self.render_node_panel_primary_row(
                    "node-panel-primary-mod",
                    mname.to_owned(),
                    "状态文档",
                    mod_scope,
                    cx,
                );
                let mut scroll = div()
                    .id("node-panel-mod-chains")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py(px(4.0))
                    .px(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0));

                if let Some(m) = module_obj {
                    if m.chain_ids.is_empty() {
                        scroll = scroll.child(
                            div()
                                .p(px(12.0))
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child("当前模块暂无功能链路"),
                        );
                    } else {
                        for chain_ref in &m.chain_ids {
                            let cid = chain_ref.chain_id.clone();
                            let fc = self
                                .facts
                                .functional_chains
                                .iter()
                                .find(|f| f.id == cid);
                            let label = chain_ref
                                .name
                                .as_deref()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned)
                                .or_else(|| fc.map(|f| f.label.clone()))
                                .unwrap_or_else(|| cid.clone());
                            let selected = active_feature.as_deref() == Some(cid.as_str());
                            let cid_click = cid.clone();
                            scroll = scroll.child(
                                div()
                                    .id(SharedString::from(format!("node-mod-chain-{cid}")))
                                    .h(px(24.0))
                                    .px(px(6.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .cursor_pointer()
                                    .when(selected, |d| d.bg(Theme::bg_selected()))
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .tooltip(tree::tooltip(if selected {
                                        format!("{label} · 再次点击取消高亮")
                                    } else {
                                        format!("{label} · 点击高亮该功能链路")
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_node_panel_feature(&cid_click);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .size(px(6.0))
                                            .rounded(px(99.0))
                                            .bg(if selected {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .flex_none(),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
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
                                            .child(SharedString::from(label)),
                                    ),
                            );
                        }
                    }
                } else {
                    scroll = scroll.child(
                        div()
                            .p(px(12.0))
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .child("未找到模块信息"),
                    );
                }

                (header, scroll)
            }
        };

        container.child(primary_header).child(list_body)
    }

    fn render_node_panel_module_row(
        &self,
        m: &crate::api::types::BusinessModule,
        selected: bool,
        indented: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let mid = m.id.clone();
        let name = m.name.clone();
        let chains = m.chain_ids.len();
        div()
            .id(SharedString::from(format!("node-panel-mod-{mid}")))
            .h(px(24.0))
            .pl(px(if indented { 20.0 } else { 6.0 }))
            .pr(px(6.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .gap(px(5.0))
            .cursor_pointer()
            .when(selected, |d| d.bg(Theme::bg_selected()))
            .hover(|s| s.bg(Theme::bg_hover()))
            .tooltip(tree::tooltip(name.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_node_panel_preview_module(&mid);
                cx.notify();
            }))
            .child(glyph(
                Icon::Layers,
                if selected {
                    Theme::accent_blue()
                } else {
                    Theme::text_muted()
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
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
                    .child(SharedString::from(name)),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child(chains.to_string()),
            )
    }
}
