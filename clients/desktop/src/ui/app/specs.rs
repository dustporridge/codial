use super::{agent::button, *};
use crate::api::encode_path_segment;
use serde_json::{Value, json};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum SpecSideMode {
    #[default]
    Specs,
    Nodes,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum SpecListFilter {
    #[default]
    All,
    Incomplete,
    Done,
}

impl SpecListFilter {
    pub(super) fn matches(self, stage: &str) -> bool {
        match self {
            Self::All => true,
            Self::Incomplete => matches!(stage, "draft" | "running"),
            Self::Done => matches!(stage, "done" | "archived"),
        }
    }
}

#[derive(Clone)]
pub(super) struct PendingSpecDelete {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) revision: u64,
}

#[derive(Default)]
pub(super) struct Manager {
    serial: u64,
    identity: Option<inspector::Selection>,
    index_generation: Option<u64>,
    selection_generation: u64,
    pub(super) managing: bool,
    pub(super) directory: bool,
    bind_after_save: Option<String>,
    associations: Option<Vec<Value>>,
    remembered: HashMap<String, String>,
    writing: bool,
    pub(super) index: Value,
    pub(super) editor: Option<(&'static str, gpui::Entity<Composer>)>,
    pub(super) scope: Value,
    pub(super) record: Value,
    pub(super) history: Value,
    legacy: Value,
    pub(super) preview: Value,
    form: Option<Form>,
    pub(super) busy: bool,
    pub(super) message: String,
    pub(super) picker: &'static str,
    pub(super) tab: &'static str,
    pub(super) pane_mode: &'static str,
    pub(super) dropdown: &'static str,
    pub(super) raw_mode: bool,
    pub(super) expanded_items: HashSet<String>,
    pub(super) confirm: String,
    pub(super) side_mode: SpecSideMode,
    pub(super) list_filter: SpecListFilter,
    pub(super) pending_delete: Option<PendingSpecDelete>,
}
struct Form {
    title: gpui::Entity<Composer>,
    spec: gpui::Entity<Composer>,
    execution: gpui::Entity<Composer>,
    nodes: Vec<Value>,
    source: Value,
}
mod catalog;
use catalog::{associated, nodes, role, role_label};
pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub(super) fn row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(6.))
}
pub(super) fn hint(s: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .text_color(Theme::text_secondary())
        .child(s.into())
}
pub(super) fn label(t: &Value) -> String {
    let kind = match text(&t["scope"]["kind"]) {
        "workspace" => "项目工作台",
        "project" => "工程",
        "module" => "模块",
        "domain" => "业务域",
        _ => "范围",
    };
    format!("{} · {}", kind, text(&t["label"]))
}
pub(super) fn stage(r: &Value) -> &'static str {
    match text(&r["stage"]) {
        "draft" => "未执行",
        "running" => "执行中",
        "done" => "已完成",
        "archived" => "已归档",
        _ => "未知",
    }
}
pub(super) fn lines<'a>(
    record: &'a Value,
    prefix: &'a str,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    list(&record["trace"]["rows"])
        .iter()
        .filter(move |row| row["kind"] == prefix)
        .map(|row| (text(&row["id"]), text(&row["title"])))
}
impl Manager {
    pub(super) fn name(&self, s: &Value) -> String {
        if s.is_null() {
            return "全部记录".into();
        }
        list(&self.index["targets"])
            .iter()
            .find(|t| t["scope"] == *s)
            .map(label)
            .unwrap_or_else(|| "范围失效 · 请重新选择".into())
    }
}
pub(super) mod inspector;
impl CodialApp {
    pub(super) fn refresh_link_record(&mut self, data: &Value) {
        let m = &mut self.specs;
        m.sync_summary(&data["record"]);
        if !m.busy
            && m.editor.is_none()
            && m.form.is_none()
            && m.associations.is_none()
            && m.record["id"] == data["record"]["id"]
            && m.record["revision"].as_u64() <= data["record"]["revision"].as_u64()
        {
            m.record = data["record"].clone();
            m.history = data["history"].clone();
            m.confirm.clear();
        }
    }
    pub(super) fn spec_request(&mut self, op: &'static str, query: String, body: Value) {
        let m = &mut self.specs;
        if m.busy {
            return;
        }
        m.busy = true;
        m.writing = op == "write";
        m.serial += 1;
        let serial = m.serial;
        m.message.clear();
        m.confirm.clear();
        let (tx, client, epoch) = (self.tx.clone(), self.client.clone(), self.agent_epoch);
        let workspace = text(&m.index["workspace"]).to_string();
        std::thread::spawn(move || {
            let res = if op == "write" {
                client.post_json("/api/specs", &body)
            } else if matches!(op, "index" | "list") {
                client.get_json("/api/specs")
            } else {
                client.get_json(&format!("/api/specs?workspace={workspace}&{query}"))
            };
            let _ = tx.send(AsyncMsg::Specs(
                (epoch, serial),
                op,
                res.map_err(|e| format!("{e:#}")),
            ));
        });
    }
    pub(super) fn specs_response(
        &mut self,
        (epoch, serial): (u64, u64),
        op: &str,
        res: Result<Value, String>,
        cx: &mut Context<Self>,
    ) {
        if self.agent_epoch != epoch || serial != self.specs.serial {
            return;
        }
        let m = &mut self.specs;
        m.writing = false;
        m.busy = false;
        let v = match res {
            Ok(v) => v,
            Err(e) => {
                m.message = e;
                return;
            }
        };
        match op {
            "index" | "list" => {
                m.index = v;
                m.index_generation = Some(m.selection_generation);
                if op == "index" && !m.managing {
                    self.read_preferred_spec()
                }
            }
            "legacy" => m.legacy = v,
            "preview" => m.preview = v,
            "read" => {
                m.sync_summary(&v["record"]);
                m.record = v["record"].clone();
                m.history = v["history"].clone();
                m.preview = Value::Null;
                if !matches!(m.tab, "history" | "trace")
                    && !documents::enabled(&m.record["definition"]).any(|key| key == m.tab)
                {
                    m.tab = "spec"
                }
            }
            "write" => {
                if v["deleted"] == true {
                    let deleted_id = text(&v["id"]).to_owned();
                    m.pending_delete = None;
                    if let Some(rows) = m.index["list"].as_array_mut() {
                        rows.retain(|s| text(&s["id"]) != deleted_id);
                    }
                    let was_current = text(&m.record["id"]) == deleted_id;
                    if was_current {
                        m.record = Value::Null;
                        m.history = Value::Null;
                        m.pane_mode = "docs";
                        m.tab = "spec";
                        m.dropdown = "";
                    }
                    self.sync_agent_spec();
                    if was_current {
                        self.read_preferred_spec();
                    }
                    return;
                }
                let writing_other_item = m.form.is_none()
                    && m.associations.is_none()
                    && m.editor.is_none()
                    && !m.record.is_null()
                    && m.record["id"] != v["id"];
                m.sync_summary(&v);
                if writing_other_item {
                    self.sync_agent_spec();
                    return;
                }
                if m.form.is_some() || m.associations.is_some() || m.picker == "attach" {
                    m.managing = false;
                    if !associated(&v["definition"], &m.scope) {
                        m.directory = true
                    }
                }
                if let Some((k, _)) = m.editor.take() {
                    m.tab = if documents::enabled(&v["definition"]).any(|key| key == k) {
                        k
                    } else {
                        "spec"
                    };
                }
                m.associations = None;
                m.form = None;
                m.record = v;
                m.preview = Value::Null;
                m.legacy = Value::Null;
                m.picker = "";
                let id = text(&m.record["id"]).to_owned();
                m.remember(&id);
                if let Some(cid) = m.bind_after_save.take() {
                    let key = m.workspace();
                    let record = m.record.clone();
                    self.open_link(key, record, Some(("bind", cid)), cx);
                } else {
                    self.sync_agent_spec();
                    self.spec_request(
                        "read",
                        format!("id={}", encode_path_segment(&id)),
                        Value::Null,
                    )
                }
            }
            _ => {}
        }
    }
    #[allow(dead_code)]
    fn edit_change(&mut self, old: Value, cx: &mut Context<Self>) {
        let m = &mut self.specs;
        let d = &m.record["definition"];
        let new = d.is_null();
        let field = |value: &str, hint: &'static str, h, cx: &mut Context<Self>| {
            cx.new(|cx| Composer::document(value.to_owned(), hint, h, cx))
        };
        let spec = if !new {
            text(&d["spec"])
        } else if !old.is_null() {
            text(&old["spec"])
        } else {
            text(&m.metadata("spec")["template"])
        };
        let plan = if !new {
            text(&d["execution"])
        } else if !old.is_null() {
            text(&old["execution"])
        } else {
            text(&m.metadata("execution")["template"])
        };
        let (spec, plan) = (spec.to_owned(), plan.to_owned());
        m.picker = "";
        m.tab = "spec";
        m.message.clear();
        m.managing = true;
        m.form = Some(Form {
            title: field(text(&d["title"]), "变更标题", 42., cx),
            spec: field(&spec, "需求设计", 330., cx),
            execution: field(&plan, "开发验证", 330., cx),
            nodes: if !new {
                nodes(d)
            } else if (!m.directory || !old.is_null()) && !m.scope.is_null() {
                vec![json!({"scope":m.scope,"role":"core"})]
            } else {
                vec![]
            },
            source: old["source"].clone(),
        });
    }
    fn apply_change(&mut self, action: &str, cx: &mut Context<Self>) {
        let m = &mut self.specs;
        let r = &m.record;
        if action == "archive" && m.confirm != action {
            m.confirm = action.into();
            return;
        }
        let mut body = json!({
            "workspace": m.index["workspace"],
            "id": r["id"],
            "revision": r["revision"],
            "action": action,
            "done": r["done"]
        });
        if let Some(f) = &m.form {
            body["action"] = json!(if r.is_null() { "create" } else { "save" });
            body["title"] = json!(f.title.read(cx).text);
            body["spec"] = json!(f.spec.read(cx).text);
            body["execution"] = json!(f.execution.read(cx).text);
            body["associations"] = json!(f.nodes);
            body["sourceScope"] = m.scope.clone();
            body["source"] = f.source.clone();
        }
        self.spec_request("write", String::new(), body)
    }

    pub(super) fn archive_spec_entry(&mut self, id: &str, revision: u64) {
        let body = json!({
            "workspace": self.specs.index["workspace"],
            "id": id,
            "revision": revision,
            "action": "archive",
        });
        self.spec_request("write", String::new(), body);
    }

    pub(super) fn delete_spec_entry(&mut self, id: &str, revision: u64) {
        let body = json!({
            "workspace": self.specs.index["workspace"],
            "id": id,
            "revision": revision,
            "action": "delete",
        });
        self.spec_request("write", String::new(), body);
    }

    pub(super) fn render_spec_delete_modal(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let pending = self.specs.pending_delete.clone()?;
        let id = pending.id.clone();
        let rev = pending.revision;
        let title = pending.title.clone();

        Some(
            div()
                .id("spec-delete-modal-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.specs.pending_delete = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("spec-delete-modal-card")
                        .w(px(360.0))
                        .p(px(16.0))
                        .rounded(px(8.0))
                        .bg(Theme::bg_panel())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child("删除 Spec"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(Theme::text_secondary())
                                .child(format!(
                                    "确定要永久删除「{title}」吗？该操作不可撤销，关联的文档与记录将被彻底移除。"
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .mt(px(4.0))
                                .child(
                                    div()
                                        .id("spec-delete-cancel")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .border_1()
                                        .border_color(Theme::border())
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.specs.pending_delete = None;
                                            cx.notify();
                                        }))
                                        .child("取消"),
                                )
                                .child(
                                    div()
                                        .id("spec-delete-confirm")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .bg(Theme::accent_red())
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::rgb(0xffffff))
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.specs.pending_delete = None;
                                            this.delete_spec_entry(&id, rev);
                                            cx.notify();
                                        }))
                                        .child("确认删除"),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
    fn manage_records(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;
        let r = &m.record;
        let mut root = div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .text_color(Theme::text_primary())
            .bg(Theme::bg_panel());
        let mut head = row()
            .p(px(12.))
            .bg(Theme::bg_panel_header())
            .child(div().font_weight(FontWeight::SEMIBOLD).child(if m.form.is_some() {
                "新建 Spec"
            } else {
                "关联节点"
            }));
        if m.busy {
            return root.child(head).child(hint("正在同步开发记录…"));
        }
        if !m.message.is_empty() {
            root = root.child(
                div()
                    .p(px(10.))
                    .text_color(Theme::accent_amber())
                    .child(m.message.clone()),
            )
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "specs-{}-{}-{}-{}",
                text(&r["id"]),
                m.tab,
                m.picker,
                m.form.is_some()
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(14.));
        if m.index.is_null() {
            return root.child(head).child(hint("刷新以载入工作区"));
        }
        if !m.picker.is_empty() {
            return self.node_picker(root, head, body, cx);
        } else if let Some(f) = &m.form {
            head = head
                .child(button("discard", "放弃编辑", false, cx, |a, _| {
                    a.specs.form = None;
                    a.specs.bind_after_save = None;
                    a.specs.confirm.clear();
                    a.specs.message.clear();
                    a.specs.managing = false;
                    if a.specs.record.is_null() {
                        a.specs.directory = false;
                        a.read_preferred_spec()
                    }
                }))
                .child(button(
                    "save",
                    "保存",
                    true,
                    cx,
                    |a, cx| a.apply_change("save", cx),
                ));
            if m.bind_after_save.is_some() {
                body = body.child(hint("保存后将当前对话绑定到此 Spec"))
            }
            body = body.child(f.title.clone()).child(
                row()
                    .my(px(9.))
                    .child(button(
                        "nodes",
                        format!("选择关联节点 ({})", f.nodes.len()),
                        false,
                        cx,
                        |a, _| a.specs.picker = "form",
                    ))
                    .child(hint("可稍后关联")),
            );
            for node in &f.nodes {
                body = body.child(hint(format!(
                    "{} · {}",
                    role_label(text(&node["role"])),
                    m.name(&node["scope"])
                )));
            }
            body = body
                .child(hint("需求文档 · 可先填写初步需求").my(px(7.)))
                .child(f.spec.clone())
                .child(hint("开发文档 · 可稍后生成").my(px(7.)))
                .child(f.execution.clone());
        } else {
            head = head.child(button("back-to-doc", "返回文档", false, cx, |a, _| {
                a.specs.managing = false;
                a.specs.message.clear();
            }));
        }
        root.child(head).child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_picker_distinguishes_modules_in_two_projects() {
        let a = json!({"kind":"module","projectId":"a","moduleId":"m"});
        let b = json!({"kind":"module","projectId":"b","moduleId":"m"});
        let m = Manager {
            index: json!({"targets":[{"scope":a,"label":"A"},{"scope":b,"label":"B"}]}),
            ..Default::default()
        };
        assert_ne!(m.name(&a), m.name(&b));
    }
    #[test]
    fn task_display_uses_stable_ids() {
        let md = json!({"trace":{"rows":[{"kind":"T","id":"T2","title":"第二项"},{"kind":"AC","id":"AC1","title":"说明"},{"kind":"T","id":"T1","title":"第一项"}]}});
        assert_eq!(
            lines(&md, "T").collect::<Vec<_>>(),
            vec![("T2", "第二项"), ("T1", "第一项")]
        );
    }
}
