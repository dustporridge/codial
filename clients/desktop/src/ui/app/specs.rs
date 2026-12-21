use super::{agent::button, *};
use crate::api::encode_path_segment;
use serde_json::{Value, json};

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
    evidence: Option<(String, gpui::Entity<Composer>)>,
    pub(super) confirm: String,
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
        "workbench" => "项目工作台",
        "workspace" => "工作区",
        "project" => "工程",
        "module" => "模块",
        "domain" => "业务域",
        _ => "范围",
    };
    format!("{} · {}", kind, text(&t["label"]))
}
pub(super) fn stage(r: &Value) -> &'static str {
    match text(&r["stage"]) {
        "draft" => "草稿",
        "confirmed" => "已确认",
        "running" => "执行中",
        "review" => "待验收",
        "accepted" => "已验收",
        "archived" => "已归档",
        "cancelled" => "已取消",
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
    fn name(&self, s: &Value) -> String {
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
            && m.evidence.is_none()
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
                m.sync_summary(&v);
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
                m.evidence = None;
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
        if matches!(action, "accept" | "archive" | "cancel" | "return")
            || action == "save" && !r.is_null() && r["stage"] != "draft"
        {
            if m.confirm != action {
                m.confirm = action.into();
                return;
            }
        }
        let mut body = json!({"workspace":m.index["workspace"],"id":r["id"],"revision":r["revision"],"action":action,"done":r["done"],"evidence":r["evidence"]});
        if let Some(f) = &m.form {
            body["action"] = json!(if r.is_null() { "create" } else { "save" });
            body["title"] = json!(f.title.read(cx).text);
            body["spec"] = json!(f.spec.read(cx).text);
            body["execution"] = json!(f.execution.read(cx).text);
            body["associations"] = json!(f.nodes);
            body["sourceScope"] = m.scope.clone();
            body["source"] = f.source.clone();
        }
        if let Some((k, e)) = &m.evidence {
            body["evidence"][k] = json!(e.read(cx).text)
        }
        self.spec_request("write", String::new(), body)
    }
    fn manage_records(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;
        let r = &m.record;
        let ro = self.health.as_ref().is_none_or(|h| h.read_only);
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
            .child(div().font_weight(FontWeight::SEMIBOLD).child("记录管理"));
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
        if m.form.is_none() && m.evidence.is_none() && m.picker.is_empty() {
            head = head
                .child(button("back-to-doc", "返回文档", false, cx, |a, _| {
                    a.specs.managing = false;
                    a.specs.message.clear();
                    if a.specs.tab == "history" {
                        a.specs.tab = "spec";
                    }
                    if a.specs.record.is_null() {
                        a.specs.directory = false;
                        a.read_preferred_spec()
                    }
                }))
                .child(button("s-list", "切换 / 新建", false, cx, |a, _| {
                    a.specs.record = Value::Null;
                    a.specs.legacy = Value::Null;
                    a.spec_request("list", String::new(), Value::Null)
                }));
        }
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
                    if m.confirm == "save" {
                        "确认重置进度并保存"
                    } else {
                        "保存草稿"
                    },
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
        } else if r.is_null() {
            head = head.child(hint(if m.directory {
                "全部 Spec".to_owned()
            } else {
                m.name(&m.scope)
            }));
            if !ro {
                head = head.child(button("create", "＋ 新建 Spec", true, cx, |a, cx| {
                    a.edit_change(Value::Null, cx)
                }));
                if !m.directory && !m.scope.is_null() {
                    head = head.child(button("attach", "关联已有", false, cx, |a, _| {
                        a.specs.picker = "attach"
                    }))
                }
                if !m.directory && matches!(text(&m.scope["kind"]), "module" | "domain") {
                    head = head.child(button("import", "旧记录", false, cx, |a, _| {
                        let q =
                            format!("legacy={}", encode_path_segment(&a.specs.scope.to_string()));
                        a.spec_request("legacy", q, Value::Null)
                    }));
                }
            }
            if !m.legacy.is_null() {
                body = body.child(hint(
                    "旧版预览 · 选择后整理为草稿，原文件保留。已导入版本自动隐藏。",
                ));
                for (i, v) in list(&m.legacy).iter().enumerate() {
                    if list(&m.index["list"])
                        .iter()
                        .any(|r| r["source"] == v["source"])
                    {
                        continue;
                    }
                    let old = v.clone();
                    body = body.child(row().child(button(
                        format!("legacy-{i}"),
                        text(&v["label"]).to_owned(),
                        false,
                        cx,
                        move |a, cx| a.edit_change(old.clone(), cx),
                    )));
                }
            }
            for item in list(&m.index["list"])
                .iter()
                .filter(|v| m.directory || associated(v, &m.scope))
            {
                let id = text(&item["id"]).to_owned();
                body = body.child(
                    row()
                        .mt(px(6.))
                        .child(button(
                            format!("item-{id}"),
                            text(&item["title"]).to_owned(),
                            false,
                            cx,
                            move |a, _| a.select_spec(&id, a.specs.directory),
                        ))
                        .child(hint(stage(item))),
                );
            }
        } else {
            let d = &r["definition"];
            head = head.child(hint(format!("{}   v{}", stage(r), r["revision"])));
            if m.evidence.is_none() {
                for key in documents::enabled(d).chain(["history"]) {
                    let name = if key == "history" {
                        "历史版本".into()
                    } else {
                        m.title(key)
                    };
                    head = head.child(button(key, name, m.tab == key, cx, move |a, _| {
                        a.specs.tab = key;
                        a.specs.confirm.clear()
                    }));
                }
            }
            body = body.child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text(&d["title"]).to_owned()),
            );
            for node in nodes(d) {
                body = body.child(hint(format!(
                    "{} · {}",
                    role_label(text(&node["role"])),
                    m.name(&node["scope"])
                )));
            }
            if let Some((k, e)) = &m.evidence {
                body = body
                    .child(hint(format!(
                        "{k} 人工验证证据 · 填写检查方法、实际结果和证据位置"
                    )))
                    .child(e.clone())
                    .child(
                        row()
                            .child(button("ev-close", "取消", false, cx, |a, _| {
                                a.specs.evidence = None
                            }))
                            .child(button("ev-save", "保存证据", true, cx, |a, cx| {
                                a.apply_change("progress", cx)
                            })),
                    );
            } else if m.tab == "history" {
                for v in list(&m.history) {
                    let rev = v["revision"].as_u64().unwrap_or_default();
                    body = body.child(row().mt(px(6.)).child(button(
                        format!("v{rev}"),
                        format!("v{rev}  {}  {}", stage(v), text(&v["title"])),
                        false,
                        cx,
                        move |a, _| {
                            let q = format!("id={}&rev={rev}", text(&a.specs.record["id"]));
                            a.spec_request("preview", q, Value::Null);
                        },
                    )));
                }
                if !m.preview.is_null() {
                    body = body
                        .child(hint(format!("历史快照 · v{}", m.preview["revision"])))
                        .child(hint(format!(
                            "{} 个关联节点",
                            nodes(&m.preview["definition"]).len()
                        )));
                    let past = &m.preview["definition"];
                    for (i, k) in documents::KEYS.into_iter().enumerate() {
                        let old = documents::body(past, k);
                        let now = documents::body(d, k);
                        if !old.is_empty() || !now.is_empty() {
                            body = body.child(hint(m.title(k))).child(
                                crate::ui::markdown::render_markdown(usize::MAX / (4 + i), old, cx),
                            );
                            if old != now {
                                body = body
                                    .child(hint("与当前版本比较"))
                                    .child(documents::difference(old, now))
                            }
                        }
                    }
                    body = body.child(documents::trace(&m.preview));
                    for (id, title) in lines(&m.preview, "T") {
                        let status = if list(&m.preview["done"]).iter().any(|v| v == id) {
                            "✓"
                        } else {
                            "□"
                        };
                        body = body.child(hint(format!("{status} {id}  {title}")));
                    }
                    for (id, title) in lines(&m.preview, "AC") {
                        body = body.child(hint(format!(
                            "{id} {title}  {}",
                            text(&m.preview["evidence"][id])
                        )));
                    }
                }
            } else {
                let mut actions = row().mt(px(12.)).mb(px(12.));
                if !ro {
                    let current = text(&r["stage"]);
                    if matches!(current, "draft" | "confirmed" | "running" | "review") {
                        actions =
                            actions.child(button("edit", "编辑定义", false, cx, |a, cx| {
                                a.edit_change(Value::Null, cx)
                            }));
                    }
                    let allowed: &[(&str, &str)] = match current {
                        "draft" => &[("confirm", "确认需求设计"), ("cancel", "取消开发")],
                        "confirmed" => &[("start", "开始手工执行"), ("cancel", "取消开发")],
                        "running" => &[("review", "提交验收"), ("cancel", "取消开发")],
                        "review" => &[
                            ("accept", "人工验收通过"),
                            ("return", "退回并清除证据"),
                            ("cancel", "取消开发"),
                        ],
                        "accepted" => &[("archive", "归档")],
                        _ => &[],
                    };
                    for &(key, name) in allowed {
                        actions = actions.child(button(
                            key,
                            if m.confirm == key {
                                format!("确认{}", name)
                            } else {
                                name.to_owned()
                            },
                            m.confirm == key,
                            cx,
                            move |a, cx| a.apply_change(key, cx),
                        ));
                    }
                }
                body = body.child(actions);
                if m.tab == "execution" {
                    body = body.child(hint("任务进度与人工验收"));
                    let active = !ro && matches!(text(&r["stage"]), "running" | "review");
                    if active && r["stage"] == "running" {
                        body=body.child(hint("完成全部任务后再提交验收。调整任务完成情况会清空本版证据，旧证据保留在历史版本。"));
                    }
                    for (id, title) in lines(r, "T") {
                        let checked = list(&r["done"]).iter().any(|k| k == id);
                        let name = format!("{}  {id}  {title}", if checked { "✓" } else { "□" });
                        if active && r["stage"] == "running" {
                            let key = id.to_owned();
                            body = body.child(row().mt(px(5.)).child(button(
                                key.clone(),
                                name,
                                checked,
                                cx,
                                move |a, cx| {
                                    let mut done = list(&a.specs.record["done"]).to_vec();
                                    if checked {
                                        done.retain(|v| v != &key)
                                    } else {
                                        done.push(json!(key))
                                    }
                                    let old = a.specs.record["done"].take();
                                    a.specs.record["done"] = json!(done);
                                    a.apply_change("progress", cx);
                                    a.specs.record["done"] = old;
                                },
                            )));
                        } else {
                            body = body.child(hint(name))
                        }
                    }
                    for (id, title) in lines(r, "AC") {
                        let proof = text(&r["evidence"][id]).to_owned();
                        body = body
                            .child(div().mt(px(8.)).child(format!("{id}  {title}")))
                            .child(hint(proof.clone()));
                        if active {
                            let key = id.to_owned();
                            body = body.child(button(
                                key.clone(),
                                "填写验证证据",
                                false,
                                cx,
                                move |a, cx| {
                                    a.specs.evidence = Some((
                                        key.clone(),
                                        cx.new(|cx| {
                                            Composer::document(proof.clone(), "验证结果", 150., cx)
                                        }),
                                    ));
                                },
                            ))
                        }
                    }
                }
                body = body.child(crate::ui::markdown::render_markdown(
                    usize::MAX / 3,
                    documents::body(d, m.tab),
                    cx,
                ));
            }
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
