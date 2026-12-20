use super::{agent::button, *};
use crate::api::encode_path_segment;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Manager {
    index: Value,
    scope: Value,
    record: Value,
    history: Value,
    legacy: Value,
    preview: Value,
    form: Option<Form>,
    busy: bool,
    message: String,
    picker: &'static str,
    tab: &'static str,
    evidence: Option<(String, gpui::Entity<Composer>)>,
    confirm: String,
}
struct Form {
    title: gpui::Entity<Composer>,
    spec: gpui::Entity<Composer>,
    execution: gpui::Entity<Composer>,
    owner: Value,
    impacts: Vec<Value>,
    source: Value,
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(6.))
}
fn hint(s: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .text_color(Theme::text_secondary())
        .child(s.into())
}
fn label(t: &Value) -> String {
    let kind = match text(&t["scope"]["kind"]) {
        "workspace" => "项目",
        "project" => "工程",
        "module" => "模块",
        "domain" => "业务域",
        _ => "范围",
    };
    format!("{} · {}", kind, text(&t["label"]))
}
fn stage(r: &Value) -> &'static str {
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
fn lines<'a>(v: &'a Value, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text(v).lines().filter_map(move |s| {
        let (id, body) = s.trim().strip_prefix("- ")?.split_once(' ')?;
        let n = id.strip_prefix(prefix)?;
        (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some((id, body))
    })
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
impl CodialApp {
    pub(super) fn open_specs(&mut self, scope: Value) {
        self.layout.show_specs();
        let m = &mut self.specs;
        if m.busy || m.form.is_some() || m.evidence.is_some() {
            return;
        }
        *m = Manager {
            scope,
            ..Default::default()
        };
        self.spec_request("index", String::new(), Value::Null)
    }
    fn spec_request(&mut self, op: &'static str, query: String, body: Value) {
        let m = &mut self.specs;
        if m.busy {
            return;
        }
        m.busy = true;
        m.message.clear();
        m.confirm.clear();
        let (tx, client, epoch) = (self.tx.clone(), self.client.clone(), self.agent_epoch);
        let workspace = text(&m.index["workspace"]).to_string();
        std::thread::spawn(move || {
            let res = if op == "write" {
                client.post_json("/api/specs", &body)
            } else if op == "index" {
                client.get_json("/api/specs")
            } else {
                client.get_json(&format!("/api/specs?workspace={workspace}&{query}"))
            };
            let _ = tx.send(AsyncMsg::Specs(
                epoch,
                op,
                res.map_err(|e| format!("{e:#}")),
            ));
        });
    }
    pub(super) fn specs_response(&mut self, epoch: u64, op: &str, res: Result<Value, String>) {
        if self.agent_epoch != epoch {
            return;
        }
        let m = &mut self.specs;
        m.busy = false;
        let v = match res {
            Ok(v) => v,
            Err(e) => {
                m.message = e;
                return;
            }
        };
        match op {
            "index" => m.index = v,
            "legacy" => m.legacy = v,
            "preview" => m.preview = v,
            "read" => {
                m.record = v["record"].clone();
                m.history = v["history"].clone();
                m.preview = Value::Null
            }
            "write" => {
                m.form = None;
                m.evidence = None;
                m.record = v;
                m.legacy = Value::Null;
                m.picker = "";
                let q = format!("id={}", text(&m.record["id"]));
                self.spec_request("read", q, Value::Null)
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
            "## 需求与目标\n\n## 验收标准\n- AC1 \n\n## 设计与影响\n\n## 风险与非目标\n"
        };
        let plan = if !new {
            text(&d["execution"])
        } else if !old.is_null() {
            text(&old["execution"])
        } else {
            "## 开发任务\n- T1 \n\n## 验证方案\n\n## 实际变更与遗留问题\n"
        };
        m.picker = "";
        m.tab = "spec";
        m.message.clear();
        m.form = Some(Form {
            title: field(text(&d["title"]), "变更标题", 42., cx),
            spec: field(spec, "需求设计", 330., cx),
            execution: field(plan, "开发验证", 330., cx),
            owner: if !new {
                d["owner"]["scope"].clone()
            } else if m.scope.is_null() {
                json!({"kind":"workspace"})
            } else {
                m.scope.clone()
            },
            impacts: list(&d["impacts"])
                .iter()
                .map(|t| t["scope"].clone())
                .collect(),
            source: old["source"].clone(),
        });
    }
    fn apply_change(&mut self, action: &str, cx: &mut Context<Self>) {
        let m = &mut self.specs;
        let r = &m.record;
        if matches!(action, "accept" | "archive" | "cancel" | "return")
            || action == "save" && r["stage"] != "draft"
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
            body["owner"] = f.owner.clone();
            body["impacts"] = json!(f.impacts);
            body["source"] = f.source.clone();
        }
        if let Some((k, e)) = &m.evidence {
            body["evidence"][k] = json!(e.read(cx).text)
        }
        self.spec_request("write", String::new(), body)
    }
    pub(super) fn specs_tab(&self, cx: &mut Context<Self>) -> gpui::Div {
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
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Spec 开发"));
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
        if m.form.is_none() && m.evidence.is_none() {
            head = head.child(button(
                "s-list",
                if r.is_null() {
                    "刷新"
                } else {
                    "返回列表"
                },
                false,
                cx,
                |a, _| a.open_specs(a.specs.scope.clone()),
            ));
        }
        if m.index.is_null() {
            return root.child(head).child(hint("刷新以载入工作区"));
        }
        if !m.picker.is_empty() {
            head = head.child(button("s-back", "完成选择", true, cx, |a, _| {
                a.specs.picker = ""
            }));
            if m.picker == "filter" {
                body = body.child(button("s-all", "全部记录", false, cx, |a, _| {
                    a.open_specs(Value::Null)
                }))
            }
            for (i, t) in list(&m.index["targets"]).iter().enumerate() {
                let s = t["scope"].clone();
                let selected = match &m.form {
                    Some(f) if m.picker == "impact" => f.impacts.contains(&s),
                    Some(f) => f.owner == s,
                    None => s == m.scope,
                };
                body = body.child(row().mt(px(5.)).child(button(
                    format!("pick-{i}"),
                    label(t),
                    selected,
                    cx,
                    move |a, _| {
                        let m = &mut a.specs;
                        if let Some(f) = &mut m.form {
                            if m.picker == "impact" {
                                if selected {
                                    f.impacts.retain(|v| v != &s)
                                } else if f.owner != s {
                                    f.impacts.push(s.clone())
                                }
                            } else {
                                f.owner = s.clone();
                                f.impacts.retain(|v| v != &s);
                                m.picker = ""
                            }
                        } else {
                            a.open_specs(s.clone())
                        }
                    },
                )));
            }
        } else if let Some(f) = &m.form {
            head = head
                .child(button("discard", "放弃编辑", false, cx, |a, _| {
                    a.specs.form = None;
                    a.specs.confirm.clear()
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
            body = body.child(f.title.clone()).child(
                row()
                    .mt(px(12.))
                    .child(button(
                        "owner",
                        format!("主归属   {}", m.name(&f.owner)),
                        false,
                        cx,
                        |a, _| a.specs.picker = "owner",
                    ))
                    .child(button("impact", "选择影响范围", false, cx, |a, _| {
                        a.specs.picker = "impact"
                    })),
            );
            for (i, s) in f.impacts.iter().enumerate() {
                body = body.child(button(
                    format!("remove-{i}"),
                    format!("{} ×", m.name(s)),
                    false,
                    cx,
                    move |a, _| {
                        if let Some(f) = &mut a.specs.form {
                            f.impacts.remove(i);
                        }
                    },
                ))
            }
            body = body
                .child(hint(
                    "验收标准和任务分别用独立行填写：- AC1 验收条件、- T1 任务内容。编号不可重复。",
                ))
                .child(hint("需求设计 · spec.md"))
                .child(f.spec.clone())
                .child(hint("开发验证 · execution.md"))
                .child(f.execution.clone());
        } else if r.is_null() {
            head = head.child(button("filter", m.name(&m.scope), false, cx, |a, _| {
                a.specs.picker = "filter"
            }));
            if !ro {
                head = head.child(button("create", "＋ 新建 Spec", true, cx, |a, cx| {
                    a.edit_change(Value::Null, cx)
                }));
                if matches!(text(&m.scope["kind"]), "module" | "domain") {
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
            let mut count = 0;
            for item in list(&m.index["list"]) {
                let own = item["owner"]["scope"] == m.scope;
                if !m.scope.is_null()
                    && !own
                    && !list(&item["impacts"]).iter().any(|t| t["scope"] == m.scope)
                {
                    continue;
                }
                count += 1;
                let id = text(&item["id"]).to_owned();
                let relation = if m.scope.is_null() || own {
                    "归属"
                } else {
                    "关联"
                };
                body = body.child(
                    div()
                        .mb(px(9.))
                        .p(px(10.))
                        .rounded(px(7.))
                        .bg(Theme::bg_card())
                        .child(
                            row()
                                .child(button(
                                    id.clone(),
                                    text(&item["title"]).to_owned(),
                                    false,
                                    cx,
                                    move |a, _| {
                                        a.specs.tab = "spec";
                                        a.spec_request("read", format!("id={id}"), Value::Null)
                                    },
                                ))
                                .child(hint(stage(item))),
                        )
                        .child(hint(format!(
                            "{relation}  ·  {}   /   已完成 {} 项任务   /   v{}",
                            label(&item["owner"]),
                            item["done"],
                            item["revision"]
                        ))),
                );
            }
            if count == 0 {
                body = body.child(hint("暂无开发记录。选择范围后可新建 Spec。"))
            }
        } else {
            let d = &r["definition"];
            head = head.child(hint(format!("{}   v{}", stage(r), r["revision"])));
            if m.evidence.is_none() {
                for (key, name) in [
                    ("spec", "需求设计"),
                    ("execution", "开发验证"),
                    ("history", "历史版本"),
                ] {
                    head = head.child(button(key, name, m.tab == key, cx, move |a, _| {
                        a.specs.tab = key;
                        a.specs.confirm.clear()
                    }));
                }
            }
            body = body
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text(&d["title"]).to_owned()),
                )
                .child(hint(format!(
                    "主归属  {}  ·  {}",
                    label(&d["owner"]),
                    text(&r["id"])
                )));
            for t in list(&d["impacts"]) {
                body = body.child(hint(format!("影响  {}", label(t))))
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
                        .child(hint(label(&m.preview["definition"]["owner"])))
                        .child(crate::ui::markdown::render_markdown(
                            usize::MAX / 4,
                            text(&m.preview["definition"]["spec"]),
                            cx,
                        ))
                        .child(crate::ui::markdown::render_markdown(
                            usize::MAX / 5,
                            text(&m.preview["definition"]["execution"]),
                            cx,
                        ));
                    for (id, title) in lines(&m.preview["definition"]["execution"], "T") {
                        let status = if list(&m.preview["done"]).iter().any(|v| v == id) {
                            "✓"
                        } else {
                            "□"
                        };
                        body = body.child(hint(format!("{status} {id}  {title}")));
                    }
                    for (id, title) in lines(&m.preview["definition"]["spec"], "AC") {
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
                    for (id, title) in lines(&d["execution"], "T") {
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
                    for (id, title) in lines(&d["spec"], "AC") {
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
                    text(&d[m.tab]),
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
        let md = json!("- T2 第二项\n- Type 说明\n- T1 第一项");
        assert_eq!(
            lines(&md, "T").collect::<Vec<_>>(),
            vec![("T2", "第二项"), ("T1", "第一项")]
        );
    }
}
