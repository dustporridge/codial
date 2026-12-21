//! Shared navigation, Markdown access and review primitives.
pub(super) mod markdown;
use super::{
    agent::button,
    specs::{hint, label, list, row, text},
    *,
};
use serde_json::{Value, json};
pub(super) const KEYS: [&str; 7] = [
    "spec",
    "execution",
    "ui",
    "api",
    "data",
    "architecture",
    "deployment",
];
pub(super) fn key(s: &str) -> Option<&'static str> {
    KEYS.into_iter().find(|k| *k == s)
}
pub(super) fn body<'a>(d: &'a Value, k: &str) -> &'a str {
    text(if matches!(k, "spec" | "execution") {
        &d[k]
    } else {
        &d["supplements"][k]
    })
}
pub(super) fn enabled(d: &Value) -> impl Iterator<Item = &'static str> + '_ {
    KEYS.into_iter()
        .filter(move |k| matches!(*k, "spec" | "execution") || d["supplements"][*k].is_string())
}
impl specs::Manager {
    pub(super) fn metadata(&self, k: &str) -> &Value {
        list(&self.index["documentTypes"])
            .iter()
            .find(|d| d["key"] == k)
            .unwrap_or(&Value::Null)
    }
    pub(super) fn title(&self, k: &str) -> String {
        self.metadata(k)["title"]
            .as_str()
            .unwrap_or(match k {
                "spec" => "需求",
                "execution" => "开发",
                _ => k,
            })
            .to_owned()
    }
}
pub(super) fn trace(r: &Value) -> gpui::Div {
    let t = &r["trace"];
    let mut v = div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child("需求 → 验收 → 任务 → 节点");
    if let Some(nodes) = t["nodes"].as_object() {
        for (id, n) in nodes {
            v = v.child(hint(format!("{id} · {}", label(n))))
        }
    }
    for k in ["errors", "gaps"] {
        for issue in list(&t[k]) {
            v = v.child(hint(text(issue).to_owned()).text_color(Theme::accent_amber()))
        }
    }
    for prefix in ["FR", "AC", "T"] {
        for (id, title) in specs::lines(r, prefix) {
            let refs = list(&t["links"][id])
                .iter()
                .map(text)
                .collect::<Vec<_>>()
                .join(" · ");
            let status = if prefix == "T" {
                if list(&r["done"]).iter().any(|v| v == id) {
                    "已完成"
                } else {
                    "未完成"
                }
            } else if prefix == "AC" {
                if text(&r["evidence"][id]).trim().is_empty() {
                    "待验证"
                } else {
                    "有证据"
                }
            } else {
                ""
            };
            v = v.child(
                row()
                    .child(format!("{id}  {title}"))
                    .child(hint(format!("{status}  {refs}"))),
            );
        }
    }
    v.child(hint(
        "用 - FR1 需求、- AC1 [FR1] 验收条件、- T1 [AC1] [N1] 任务 建立引用。",
    ))
}
pub(super) fn difference(before: &str, after: &str) -> gpui::Div {
    let (old, new) = markdown::changes(before, after);
    div()
        .child(hint("原文改动范围"))
        .child(
            div()
                .text_color(Theme::accent_amber())
                .child(old.to_owned()),
        )
        .child(hint("替换为"))
        .child(div().text_color(Theme::accent_blue()).child(new.to_owned()))
}
impl CodialApp {
    pub(super) fn preview_doc(&mut self, record: Value, key: &'static str, cx: &mut Context<Self>) {
        self.open_bottom_panel(BottomPanelTab::Spec);
        if self.specs.editing() || self.specs.busy {
            return;
        }
        if self
            .specs
            .entries()
            .iter()
            .any(|s| s["id"] == record["id"] && s["revision"] != record["revision"])
        {
            self.specs.message = "Spec 已变化，请重新推荐".into();
            return;
        }
        self.specs.record = record;
        self.specs.history = self.linked.history();
        self.specs.preview = Value::Null;
        self.specs.picker = "";
        self.specs.tab = "spec";
        self.specs.directory = true;
        self.specs.managing = false;
        self.edit_doc(key, cx)
    }
    pub(super) fn edit_doc(&mut self, k: &'static str, cx: &mut Context<Self>) {
        let m = &mut self.specs;
        let d = &m.record["definition"];
        let current = body(d, k);
        let initial = if current.is_empty() {
            text(&m.metadata(k)["template"])
        } else {
            current
        }
        .to_owned();
        m.editor = Some((
            k,
            cx.new(|cx| Composer::document(initial, "Markdown 正文", 330., cx)),
        ));
        m.message.clear();
        m.confirm.clear();
    }
    pub(super) fn doc_editor(
        &self,
        key: &'static str,
        input: &gpui::Entity<Composer>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let m = &self.specs;
        let d = &m.record["definition"];
        let mut bar = row().child(format!(
            "{} · {} · v{}",
            text(&d["title"]),
            m.title(key),
            m.record["revision"]
        ));
        if !m.busy {
            bar = bar
                .child(button("discard-doc", "取消", false, cx, |s, _| {
                    s.specs.editor = None;
                    s.specs.message.clear();
                    s.specs.confirm.clear()
                }))
                .child(button(
                    "save-doc",
                    if key == "spec" && m.record["stage"] == "confirmed" {
                        "保存并重新确认需求"
                    } else {
                        "保存文档"
                    },
                    true,
                    cx,
                    |s, cx| s.write_doc(false, cx),
                ));
            if d["supplements"][key].is_string() {
                bar = bar.child(button(
                    "remove-doc",
                    if m.confirm == "remove" {
                        "确认移除，保留历史"
                    } else {
                        "移除文档"
                    },
                    false,
                    cx,
                    |s, cx| s.write_doc(true, cx),
                ))
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(10.))
            .child(bar)
            .child(hint(m.message.clone()))
            .child(
                div()
                    .id("doc-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(input.clone())
                    .child(trace(&m.record)),
            )
    }
    fn write_doc(&mut self, remove: bool, cx: &mut Context<Self>) {
        let m = &mut self.specs;
        let Some((k, input)) = &m.editor else { return };
        if remove && m.confirm != "remove" {
            m.confirm = "remove".into();
            return;
        }
        let req = json!({"action":if remove{"removeDocument"}else{"document"},"document":k,"content":input.read(cx).text,"id":m.record["id"],"revision":m.record["revision"],"workspace":m.workspace()});
        self.spec_request("write", String::new(), req);
    }
}

#[test]
fn document_binding_never_treats_a_missing_supplement_as_requirements() {
    let d =
        json!({"spec":"req","execution":"plan","supplements":{"api":"contract","data":"schema"}});
    assert_eq!(
        enabled(&d).collect::<Vec<_>>(),
        ["spec", "execution", "api", "data"]
    );
    assert_eq!(body(&d, "api"), "contract");
    assert_eq!(body(&d, "ui"), "");
    assert!(key("../ui").is_none());
}
