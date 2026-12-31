//! Persistent notes are scoped to a node, independently of Spec and normal chat state.
use super::{
    specs::{hint, list, text},
    *,
};
use crate::{api::encode_path_segment, ui::markdown::render_markdown};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteSlot {
    Spec,
    Inspector,
    NodePanel,
}

#[derive(Default)]
pub(super) struct Notes {
    pub(super) legacy: bool,
    pub(super) pin: Value,
    pub(super) scope: Value,
    data: Value,
    serial: u64,
    generation: u64,
    pub(super) busy: bool,
    message: String,
    #[allow(dead_code)]
    pub(super) editor: Option<gpui::Entity<Composer>>,
    #[allow(dead_code)]
    choose: bool,
    pub(super) raw_mode: bool,
    #[allow(dead_code)]
    source: Value,
    #[allow(dead_code)]
    agents: bool,
}
impl CodialApp {
    #[allow(dead_code)]
    pub(super) fn show_note(&mut self, scope: Value) {
        self.open_canvas_spec();
        self.specs.pane_mode = "nodes";
        self.specs.dropdown = "";
        let n = &mut self.notes;
        if n.editor.is_some() || n.busy {
            return;
        }
        n.legacy = false;
        n.pin = scope;
        n.choose = false;
        n.agents = false;
        n.source = Value::Null;
        n.scope = Value::Null;
    }
    #[allow(dead_code)]
    pub(in crate::ui::app) fn choose_accepted_note(&mut self) {
        let r = &self.specs.record;
        self.notes.source = json!({"id":r["id"],"revision":r["revision"]});
        self.notes.scope = self.notes.pin.clone();
        self.notes.generation = self.generation;
        self.notes.data = Value::Null;
        self.notes.agents = true;
        self.init_agent();
        self.note_request("read", Value::Null)
    }
    pub(super) fn follow_note(&mut self) {
        if !self.connected
            || !self.bottom_panel_open
            || self.bottom_panel_tab != BottomPanelTab::Spec
            || self.specs.pane_mode != "nodes"
            || self.specs.workspace().is_empty()
        {
            return;
        }
        let n = &mut self.notes;
        if n.legacy || n.busy || n.editor.is_some() {
            return;
        }
        let scope = if !n.pin.is_null() {
            n.pin.clone()
        } else if self.specs.scope.is_null() {
            return;
        } else {
            self.specs.scope.clone()
        };
        if scope == n.scope && n.generation == self.generation {
            return;
        }
        if scope != n.scope {
            n.source = Value::Null;
            n.agents = false;
            n.data = Value::Null;
        }
        n.scope = scope;
        n.generation = self.generation;
        self.note_request("read", Value::Null)
    }
    fn note_slot(&self, slot: NoteSlot) -> &Notes {
        match slot {
            NoteSlot::Spec => &self.notes,
            NoteSlot::Inspector => &self.inspector_note,
            NoteSlot::NodePanel => &self.node_panel_note,
        }
    }
    fn note_slot_mut(&mut self, slot: NoteSlot) -> &mut Notes {
        match slot {
            NoteSlot::Spec => &mut self.notes,
            NoteSlot::Inspector => &mut self.inspector_note,
            NoteSlot::NodePanel => &mut self.node_panel_note,
        }
    }
    pub(super) fn note_doc_nodes(&self) -> Vec<Value> {
        let nodes = list(&self.specs.index["noteNodes"]);
        if !nodes.is_empty() {
            return nodes.to_vec();
        }
        list(&self.specs.index["targets"]).to_vec()
    }
    pub(super) fn note_sync_pending_count(&self) -> usize {
        self.note_doc_nodes()
            .iter()
            .filter(|n| {
                n["autoUpdate"].as_bool().unwrap_or(true)
                    && matches!(text(&n["status"]), "missing" | "stale")
            })
            .count()
    }
    pub(super) fn active_node_doc_scope(&self) -> Option<Value> {
        if !self.inspector_note.pin.is_null() {
            return Some(self.inspector_note.pin.clone());
        }
        if let Some(direct) = self.inspector_selection().direct_scope(&self.facts) {
            return Some(direct);
        }
        self.note_doc_nodes()
            .first()
            .map(|t| t["scope"].clone())
    }
    pub(super) fn select_node_doc(&mut self, scope: Value) {
        self.specs.side_mode = specs::SpecSideMode::Nodes;
        self.specs.dropdown = "";
        self.inspector_note.pin = scope;
        self.follow_inspector_note();
    }
    pub(super) fn follow_inspector_note(&mut self) {
        if !self.connected
            || !self.bottom_panel_open
            || self.bottom_panel_tab != BottomPanelTab::Spec
            || self.specs.workspace().is_empty()
        {
            return;
        }
        let Some(scope) = self.active_node_doc_scope() else {
            return;
        };
        let n = &mut self.inspector_note;
        if n.busy {
            return;
        }
        if n.scope != scope {
            // Keep the original base and stamp with unsaved text for conflict checks.
            if n.editor.is_some() {
                self.inspector_drafts.insert(n.scope.to_string(), std::mem::take(n));
            }
            if let Some(draft) = self.inspector_drafts.remove(&scope.to_string()) {
                *n = draft;
            }
        }
        if n.editor.is_some() {
            return;
        }
        if scope == n.scope && n.generation == self.generation {
            return;
        }
        if scope != n.scope {
            n.source = Value::Null;
            n.agents = false;
            n.data = Value::Null;
            n.message.clear();
        }
        n.scope = scope;
        n.generation = self.generation;
        self.note_request_for(NoteSlot::Inspector, "read", Value::Null);
    }
    pub(super) fn follow_node_panel_note(&mut self) {
        if !self.connected
            || !self.bottom_panel_open
            || self.bottom_panel_tab != BottomPanelTab::Node
            || !self.node_panel.show_doc
            || self.specs.workspace().is_empty()
        {
            return;
        }
        let Some(scope) = self.node_panel_doc_scope() else {
            return;
        };
        let n = &mut self.node_panel_note;
        if n.busy {
            return;
        }
        if scope == n.scope && n.generation == self.generation {
            return;
        }
        if scope != n.scope {
            n.source = Value::Null;
            n.agents = false;
            n.data = Value::Null;
            n.message.clear();
        }
        n.scope = scope;
        n.generation = self.generation;
        self.note_request_for(NoteSlot::NodePanel, "read", Value::Null);
    }
    fn note_request(&mut self, action: &'static str, extra: Value) {
        self.note_request_for(NoteSlot::Spec, action, extra);
    }
    fn note_request_for(&mut self, slot: NoteSlot, action: &'static str, extra: Value) {
        let workspace = self.specs.workspace();
        let serial = {
            let n = self.note_slot_mut(slot);
            if n.busy {
                return;
            }
            n.busy = true;
            n.message.clear();
            n.serial += 1;
            n.serial
        };
        let (epoch, client, tx) = (self.agent_epoch, self.client.clone(), self.tx.clone());
        let n = self.note_slot(slot);
        let mut body = json!({"workspace":workspace,"scope":n.scope,"base":n.data["base"],"stamp":n.data["stamp"],"proposalId":n.data["proposal"]["id"],"action":action});
        if let Some(fields) = extra.as_object() {
            body.as_object_mut().unwrap().extend(fields.clone())
        }
        std::thread::spawn(move || {
            let res = if action == "read" {
                client.get_json(&format!(
                    "/api/knowledge?workspace={workspace}&scope={}",
                    encode_path_segment(&body["scope"].to_string())
                ))
            } else {
                client.post_json("/api/knowledge", &body)
            };
            let _ = tx.send(AsyncMsg::Note(
                epoch,
                slot,
                serial,
                res.map_err(|e| format!("{e:#}")),
            ));
        });
    }
    pub(super) fn receive_note(
        &mut self,
        epoch: u64,
        slot: NoteSlot,
        serial: u64,
        res: Result<Value, String>,
    ) {
        if epoch != self.agent_epoch || serial != self.note_slot(slot).serial {
            return;
        }
        let n = self.note_slot_mut(slot);
        n.busy = false;
        match res {
            Ok(data) => {
                n.data = data;
                n.editor = None;
                n.agents = false;
                n.message.clear()
            }
            Err(e) => n.message = e,
        }
    }

    /// Status document panel rendered inside the bottom Spec drawer when viewing Node docs.
    pub(super) fn inspector_note_section(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.render_note_panel_body(
            NoteSlot::Inspector,
            self.active_node_doc_scope(),
            "insp-note",
            None,
            cx,
        )
    }

    /// Reusable status document panel for both Inspector/Spec drawer and bottom Node tab.
    pub(super) fn render_note_panel_body(
        &self,
        slot: NoteSlot,
        active_scope: Option<Value>,
        id_prefix: &'static str,
        extra_bar_btn: Option<gpui::AnyElement>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let n = self.note_slot(slot);
        let synced = active_scope.as_ref() == Some(&n.scope);
        let node_title = active_scope
            .as_ref()
            .map(|s| self.specs.name(s))
            .unwrap_or_else(|| "节点状态文档".to_owned());
        let v = &n.data;
        let current = text(&v["content"]);
        let status = if !synced || v.is_null() {
            ""
        } else {
            let s = text(&v["status"]);
            if !s.is_empty() {
                s
            } else if current.trim().is_empty() {
                "missing"
            } else if v["factsChanged"] == true {
                "stale"
            } else {
                "clean"
            }
        };
        let (status_badge, status_color) = match status {
            "missing" => ("MISSING", Theme::text_muted()),
            "stale" => ("STALE", Theme::accent_amber()),
            "clean" => ("SYNCED", Theme::accent_green()),
            _ => ("", Theme::text_muted()),
        };
        let pending_count = self.note_sync_pending_count();
        let sync_label = if pending_count > 0 {
            format!("同步文档 ({pending_count})")
        } else {
            "同步文档".to_owned()
        };

        let mut bar = div()
            .flex_none()
            .h(px(30.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel_header())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(SharedString::from(node_title.clone())),
                    )
                    .when(!status_badge.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(status_color)
                                .child(status_badge),
                        )
                    }),
            );

        let mut actions = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        if let Some(btn) = extra_bar_btn {
            actions = actions.child(btn);
        }

        if synced {
            let parsed_for_bar = if !current.trim().is_empty() {
                Some(documents::markdown::parse_structured(current))
            } else {
                None
            };
            if parsed_for_bar
                .as_ref()
                .is_some_and(|p| !p.sections.is_empty())
            {
                let is_raw = n.raw_mode;
                actions = actions.child(
                    div()
                        .id(SharedString::from(format!("{id_prefix}-md-toggle")))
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
                        .on_click(cx.listener(move |a, _, _, cx| {
                            let st = a.note_slot_mut(slot);
                            st.raw_mode = !st.raw_mode;
                            cx.notify();
                        }))
                        .child("MD"),
                );
            }
        }
        if self.connected && self.health.as_ref().is_some_and(|h| !h.read_only) {
            if let Some(scope) = active_scope.as_ref().filter(|s| text(&s["kind"]) == "module") {
                let pid = text(&scope["projectId"]).to_owned();
                let mid = text(&scope["moduleId"]).to_owned();
                let mname = node_title.clone();
                if !pid.is_empty() && !mid.is_empty() {
                    actions = actions.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-sync-module")))
                            .flex_none()
                            .px(px(7.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(Theme::bg_selected())
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::accent_blue())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .tooltip(tree::tooltip("通过 Agent 手动生成或更新当前模块状态文档"))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.trigger_codial_module_note(
                                    pid.clone(),
                                    mid.clone(),
                                    mname.clone(),
                                );
                                cx.notify();
                            }))
                            .child("更新模块文档"),
                    );
                }
            }
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("{id_prefix}-sync-all")))
                    .flex_none()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(if pending_count > 0 {
                        Theme::bg_selected()
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .font_weight(if pending_count > 0 {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if pending_count > 0 {
                        Theme::accent_blue()
                    } else {
                        Theme::text_secondary()
                    })
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    .tooltip(tree::tooltip(
                        "通过 Agent 按需增量同步工作台分类与缺失/过期节点状态文档（/codial）",
                    ))
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.trigger_codial_workspace();
                        cx.notify();
                    }))
                    .child(SharedString::from(sync_label)),
            );
        }
        bar = bar.child(actions);

        if !synced {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(Theme::bg_panel())
                .child(bar)
                .child(
                    div()
                        .p(px(12.))
                        .text_size(px(12.))
                        .text_color(Theme::text_secondary())
                        .child(if self.connected {
                            "正在加载状态文档…"
                        } else {
                            "连接服务后可查看节点状态文档"
                        }),
                );
        }

        let mut body = div()
            .id(SharedString::from(format!("{id_prefix}-body-{}", n.scope)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.));

        if !n.message.is_empty() {
            body = body.child(hint(n.message.clone()).text_color(Theme::accent_amber()));
        }
        if n.busy {
            body = body.child(hint("正在读取状态文档…"));
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(Theme::bg_panel())
                .child(bar)
                .child(body);
        }
        if !self.connected {
            body = body.child(hint("连接服务后可查看节点状态文档"));
        } else if v.is_null() {
            body = body.child(hint("暂无状态文档数据"));
        } else {
            let facts = &v["facts"];
            body = body.child(
                hint(format!(
                    "实时事实 · {} 模块 · {} 功能 · {} 关系{}",
                    list(&facts["modules"]).len(),
                    facts["features"],
                    list(&facts["edges"]).len(),
                    if status == "stale" {
                        " · 事实已变化，可按需同步"
                    } else {
                        ""
                    }
                ))
                .text_size(px(11.)),
            );
            if current.is_empty() {
                body = body.child(hint(
                    "尚无状态文档，可点击右上角「同步文档」或在对话中输入 /codial 按需生成。",
                ));
            } else {
                let parsed = documents::markdown::parse_structured(current);
                let md_seed = match slot {
                    NoteSlot::NodePanel => 7_600_000,
                    _ => 7_500_000,
                };
                if n.raw_mode || parsed.sections.is_empty() {
                    body = body.child(render_markdown(md_seed, current, cx));
                } else {
                    let doc_key = format!("{id_prefix}:{}", n.scope);
                    body = body.child(self.render_structured_doc(&doc_key, None, &parsed, cx));
                }
            }
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(bar)
            .child(body)
    }
    pub(super) fn notes_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let n = &self.notes;
        let root = div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .text_color(Theme::text_primary());
        let v = &n.data;
        let mut body = div()
            .id(SharedString::from(format!("note-{}", n.scope)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(14.))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.));
        if !n.message.is_empty() {
            body = body.child(hint(n.message.clone()).text_color(Theme::accent_amber()));
        }
        if n.busy {
            return root.child(body.child(hint("正在读取节点状态文档…")));
        }
        if v.is_null() {
            return root.child(body.child(hint("暂无节点状态文档")));
        }
        let facts = &v["facts"];
        let current = text(&v["content"]);
        body = body.child(
            hint(format!(
                "当前分析 · {} 个模块 · {} 个功能 · {} 条关系{}",
                list(&facts["modules"]).len(),
                facts["features"],
                list(&facts["edges"]).len(),
                if v["changed"] == true {
                    " · 上次保存后分析结果已变化"
                } else {
                    ""
                }
            ))
            .text_size(px(11.)),
        );
        if let Some(count) = facts["analysis"]["chainCount"].as_u64() {
            let stacks = facts["analysis"]["unitCountByStack"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>();
            body = body.child(
                hint(format!(
                    "已扫描 · {count} 条功能链路 · 各技术栈单元数 {}",
                    stacks.join(" / ")
                ))
                .text_size(px(11.)),
            );
        }
        if current.is_empty() {
            body = body.child(hint("尚未编写状态文档"));
        } else {
            let parsed = documents::markdown::parse_structured(current);
            if self.specs.raw_mode || parsed.sections.is_empty() {
                body = body.child(render_markdown(7_500_000, current, cx));
            } else {
                let doc_key = format!("spec-node-note:{}", n.scope);
                body = body.child(self.render_structured_doc(&doc_key, None, &parsed, cx));
            }
        }
        root.child(body)
    }
}
