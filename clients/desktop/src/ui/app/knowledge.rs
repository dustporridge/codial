//! Persistent notes are scoped to a node, independently of Spec and normal chat state.
use super::{
    agent::button,
    specs::{hint, label, list, row, text},
    *,
};
use crate::{api::encode_path_segment, ui::markdown::render_markdown};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteSlot {
    Spec,
    Inspector,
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
    pub(super) editor: Option<gpui::Entity<Composer>>,
    #[allow(dead_code)]
    choose: bool,
    source: Value,
    agents: bool,
}
impl CodialApp {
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
        }
    }
    fn note_slot_mut(&mut self, slot: NoteSlot) -> &mut Notes {
        match slot {
            NoteSlot::Spec => &mut self.notes,
            NoteSlot::Inspector => &mut self.inspector_note,
        }
    }
    pub(super) fn active_node_doc_scope(&self) -> Option<Value> {
        if !self.inspector_note.pin.is_null() {
            return Some(self.inspector_note.pin.clone());
        }
        self.inspector_selection()
            .direct_scope(&self.facts)
            .or_else(|| {
                list(&self.specs.index["targets"])
                    .first()
                    .map(|t| t["scope"].clone())
            })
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
        let n = &self.inspector_note;
        let active_scope = self.active_node_doc_scope();
        let synced = active_scope.as_ref() == Some(&n.scope);
        let node_title = active_scope
            .as_ref()
            .map(|s| self.specs.name(s))
            .unwrap_or_else(|| "节点状态文档".to_owned());
        let v = &n.data;
        let p = &v["proposal"];
        let writable = self.health.as_ref().is_some_and(|h| !h.read_only);
        let current = text(&v["content"]);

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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_primary())
                    .child(SharedString::from(node_title)),
            );

        if synced {
            let mut actions = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            if n.editor.is_some() {
                actions = actions
                    .child(button("insp-discard-note", "取消", false, cx, |s, _| {
                        s.inspector_note.editor = None;
                        s.inspector_note.message.clear();
                        s.inspector_note.scope = Value::Null;
                    }))
                    .child(button("insp-save-note", "保存", true, cx, |s, cx| {
                        let content = s
                            .inspector_note
                            .editor
                            .as_ref()
                            .unwrap()
                            .read(cx)
                            .text
                            .clone();
                        s.note_request_for(NoteSlot::Inspector, "save", json!({"content":content}));
                    }));
            } else {
                actions = actions.child(button("insp-refresh-note", "刷新", false, cx, |s, _| {
                    s.inspector_note.scope = Value::Null;
                }));
                if !n.busy && !v.is_null() {
                    if p.is_object() && writable {
                        actions = actions.child(button("insp-reject-note", "拒绝", false, cx, |s, _| {
                            s.note_request_for(NoteSlot::Inspector, "reject", Value::Null);
                        }));
                        if p["stale"] == false {
                            actions =
                                actions.child(button("insp-adopt-note", "采纳", true, cx, |s, _| {
                                    s.note_request_for(NoteSlot::Inspector, "adopt", Value::Null);
                                }));
                        }
                    } else if writable {
                        actions = actions
                            .child(button("insp-edit-note", "编辑", false, cx, |s, cx| {
                                let v = &s.inspector_note.data;
                                let initial = if text(&v["content"]).is_empty() {
                                    format!(
                                        "# {}\n\n## 职责与边界\n\n## 关键流程\n\n## 协作与契约\n\n## 决策与注意事项\n",
                                        label(&v["target"])
                                    )
                                } else {
                                    text(&v["content"]).to_owned()
                                };
                                s.inspector_note.editor = Some(cx.new(|cx| {
                                    Composer::document(initial, "维护节点状态文档", 220., cx)
                                }));
                            }))
                            .child(button(
                                "insp-draft-note",
                                "Agent 提案",
                                n.agents,
                                cx,
                                |s, _| {
                                    s.inspector_note.agents ^= true;
                                    if s.inspector_note.agents {
                                        s.init_agent();
                                    }
                                },
                            ));
                    }
                }
            }
            bar = bar.child(actions);
        }

        if !synced {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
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
            .id(SharedString::from(format!("insp-note-body-{}", n.scope)))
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
            body = body.child(hint(if n.agents {
                "Agent 正在生成，完成后请复核差异…"
            } else {
                "正在同步状态文档…"
            }));
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(bar)
                .child(body);
        }
        if let Some(e) = &n.editor {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(bar)
                .child(body.child(e.clone()));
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
                    if v["changed"] == true {
                        " · 有变更"
                    } else {
                        ""
                    }
                ))
                .text_size(px(11.)),
            );
            if p.is_object() {
                body = body
                    .child(hint(format!("待审提案 · {}", text(&p["agentId"]))).text_size(px(11.)))
                    .child(documents::difference(current, text(&p["content"])));
                if p["stale"] == true {
                    body = body.child(hint("提案已过期，请拒绝后重新生成"));
                }
            } else if n.agents && writable {
                let mut agents = row().child(hint("选择 Agent 生成状态文档提案"));
                let options = self.agent.available_for_spec();
                if options.is_empty() {
                    agents = agents.child(hint("请在设置中接入并登录 Agent"));
                }
                for (id, name) in options {
                    agents = agents.child(button(
                        format!("insp-draft-{id}"),
                        name,
                        false,
                        cx,
                        move |s, _| {
                            s.note_request_for(
                                NoteSlot::Inspector,
                                "generate",
                                json!({"agentId":id}),
                            );
                        },
                    ));
                }
                body = body.child(agents);
            }
            if current.is_empty() {
                body = body.child(hint("尚未编写状态文档，可点击「编辑」或「Agent 提案」生成。"));
            } else {
                body = body.child(render_markdown(7_500_000, current, cx));
            }
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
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
            body = body.child(render_markdown(7_500_000, current, cx));
        }
        root.child(body)
    }
}
