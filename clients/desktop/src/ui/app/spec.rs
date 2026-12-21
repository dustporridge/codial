#![allow(dead_code)]
use super::agent::button;
use super::*;
use crate::api::encode_path_segment;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct SpecPanel {
    pub expanded: bool,
    pub(super) id: String,
    pub(super) project: String,
    pub(super) domain_id: String,
    kind: String,
    data: Value,
    pub(super) editor: Option<gpui::Entity<Composer>>,
    pub(super) busy: bool,
    serial: u64,
    message: String,
    confirm: bool,
}
fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn row() -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.))
}
fn note(t: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(11.))
        .text_color(Theme::text_muted())
        .child(t.into())
}
fn toggle(body: &str, line: usize) -> String {
    body.split('\n')
        .enumerate()
        .map(|(i, l)| {
            if i != line {
                l.to_string()
            } else if l.trim_start().starts_with("- [ ]") || l.trim_start().starts_with("* [ ]") {
                l.replacen("[ ]", "[x]", 1)
            } else {
                let mut result = l.to_owned();
                if let Some(pos) = l.find('[') {
                    result.replace_range(pos..pos + 3, "[ ]");
                }
                result
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn editable(v: &Value, k: &str) -> String {
    let doc = &v["docs"][k];
    let raw = s(doc, "content");
    if !matches!(k, "spec" | "dev") || doc["info"]["status"] == "active" {
        return raw.to_owned();
    }
    let other = &v["docs"][if k == "dev" { "spec" } else { "dev" }]["info"];
    let token = if other["status"] == "active" {
        s(other, "change").to_owned()
    } else {
        format!(
            "change-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        )
    };
    raw.lines()
        .map(|line| {
            if line.starts_with("status:") {
                "status: active".into()
            } else if line.starts_with("change:") {
                format!("change: {token}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
impl CodialApp {
    pub(super) fn show_docs(&mut self, id: &str, k: &str) {
        if self.notes.editor.is_some() || self.notes.busy {
            return;
        }
        if self.spec.editor.is_some() || self.spec.busy {
            self.spec.message = "请先完成当前文档的保存或取消编辑".into();
            return;
        }
        let Some(project_id) = self
            .facts
            .domains
            .domains
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.project_id.clone())
        else {
            return;
        };
        if k == "module" && !self.notes.legacy {
            self.show_note(json!({"kind":"module","projectId":project_id,"moduleId":id}));
            return;
        }
        self.notes.legacy = true;
        self.spec.expanded = true;
        self.open_bottom_panel(BottomPanelTab::Spec);
        self.specs.pane_mode = "nodes";
        self.spec.id = id.into();
        self.spec.project = project_id;
        self.spec.domain_id.clear();
        self.spec.kind = k.into();
        self.spec.data = Value::Null;
        self.spec.confirm = false;
        self.request_doc("read", json!({}));
    }
    pub(super) fn show_domain_docs(&mut self, domain_id: &str, k: &str) {
        if self.notes.editor.is_some() || self.notes.busy {
            return;
        }
        if self.spec.editor.is_some() || self.spec.busy {
            self.spec.message = "请先完成当前文档的保存或取消编辑".into();
            return;
        }
        if !self
            .facts
            .workbench
            .as_ref()
            .is_some_and(|wb| wb.business_domains.iter().any(|d| d.id == domain_id))
        {
            return;
        }
        self.spec.expanded = true;
        self.open_bottom_panel(BottomPanelTab::Spec);
        self.specs.pane_mode = "nodes";
        self.notes.legacy = true;
        self.spec.id.clear();
        self.spec.project.clear();
        self.spec.domain_id = domain_id.into();
        self.spec.kind = k.into();
        self.spec.data = Value::Null;
        self.spec.confirm = false;
        self.request_doc("read", json!({}));
    }
    pub(super) fn refresh_docs(&mut self) {
        if (self.spec.id.is_empty() && self.spec.domain_id.is_empty())
            || self.spec.busy
            || self.spec.editor.is_some()
            || self.spec.confirm
        {
            return;
        }
        if !self.spec.domain_id.is_empty() {
            if !self.facts.workbench.as_ref().is_some_and(|wb| {
                wb.business_domains
                    .iter()
                    .any(|d| d.id == self.spec.domain_id)
            }) {
                self.spec = Default::default();
                return;
            }
        } else if !self
            .facts
            .domains
            .domains
            .iter()
            .any(|m| m.id == self.spec.id)
        {
            self.spec = Default::default();
            return;
        }
        self.request_doc("read", json!({}));
    }
    fn request_doc(&mut self, op: &'static str, mut args: Value) {
        let p = &mut self.spec;
        if p.busy {
            return;
        }
        p.serial += 1;
        p.busy = true;
        p.message.clear();
        let tag = (self.agent_epoch, p.serial);
        let (tx, client) = (self.tx.clone(), self.client.clone());
        let path = if !p.domain_id.is_empty() {
            args["domainId"] = json!(p.domain_id);
            format!("/api/spec?domainId={}", encode_path_segment(&p.domain_id))
        } else {
            args["projectId"] = json!(p.project);
            args["moduleId"] = json!(p.id);
            format!(
                "/api/spec?projectId={}&moduleId={}",
                encode_path_segment(&p.project),
                encode_path_segment(&p.id)
            )
        };
        std::thread::spawn(move || {
            let r = match op {
                "read" => client.get_json(&path),
                "finish" => client.post_json("/api/spec/finish", &args),
                _ => client.post_json("/api/spec", &args),
            }
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::Document(tag, op, r));
        });
    }
    pub(super) fn doc_response(&mut self, tag: (u64, u64), op: &str, r: Result<Value, String>) {
        let p = &mut self.spec;
        if tag != (self.agent_epoch, p.serial) {
            return;
        }
        p.busy = false;
        match r {
            Ok(v) => {
                p.data = v;
                p.editor = None;
                p.confirm = false;
                if op != "read" {
                    self.trigger_refresh();
                }
            }
            Err(e) => {
                p.message = e;
                p.confirm = false;
            }
        }
    }
    fn save_doc(&mut self, content: String) {
        let k = &self.spec.kind;
        self.request_doc(
            "write",
            json!({"kind":k,"revision":self.spec.data["docs"][k]["revision"],"content":content}),
        );
    }
    pub(super) fn legacy_documents(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = &self.spec;
        let mut root = div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(Theme::bg_panel())
            .text_size(px(12.))
            .text_color(Theme::text_primary());
        if p.id.is_empty() && p.domain_id.is_empty() {
            let mut list = div()
                .id("doc-picker")
                .size_full()
                .p(px(14.))
                .overflow_y_scroll()
                .child(
                    row()
                        .child(note("选择业务域（需求与开发）或模块（档案）"))
                        .child(button("close-legacy-docs", "收起", false, cx, |a, _| {
                            a.spec.expanded = false;
                            a.bottom_panel_open = false;
                        })),
                );
            let domains = self
                .facts
                .workbench
                .as_ref()
                .map(|wb| wb.business_domains.as_slice())
                .unwrap_or(&[]);
            if !domains.is_empty() {
                list = list.child(div().mt(px(10.)).child(note("业务域（需求 + 开发）")));
                for d in domains {
                    let did = d.id.clone();
                    list = list.child(div().mt(px(6.)).child(button(
                        format!("open-domain-doc-{did}"),
                        format!("业务域  /  {}", d.name),
                        false,
                        cx,
                        move |a, _| a.show_domain_docs(&did, "domain"),
                    )));
                }
            }
            if !self.facts.domains.domains.is_empty() {
                list = list.child(div().mt(px(14.)).child(note("业务模块（模块档案）")));
                for m in &self.facts.domains.domains {
                    let id = m.id.clone();
                    list = list.child(div().mt(px(6.)).child(button(
                        format!("open-doc-{id}"),
                        format!("{}  /  {}", m.project_id, m.name),
                        false,
                        cx,
                        move |a, _| a.show_docs(&id, "module"),
                    )));
                }
            }
            return root.child(list);
        }
        let domain_mode = !p.domain_id.is_empty();
        let v = &p.data;
        let doc = &v["docs"][&p.kind];
        let meta = &doc["info"];
        let ro = self.health.as_ref().is_none_or(|h| h.read_only);
        let mut head = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(9.))
            .p(px(12.))
            .bg(Theme::bg_panel_header())
            .border_b_1()
            .border_color(Theme::border());
        let header_title = if domain_mode {
            format!("业务域  /  {}", s(&v["domain"], "name"))
        } else {
            format!("{}   /   {}", p.project, s(&v["module"], "name"))
        };
        head = head.child(
            row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(header_title),
                )
                .child(button("spec-size", "收起", false, cx, |a, _| {
                    if a.spec.editor.is_none() {
                        a.spec.expanded = false;
                        a.bottom_panel_open = false;
                    } else {
                        a.spec.message = "请先保存或取消编辑".into()
                    }
                })),
        );
        if p.editor.is_none() && !p.busy {
            let mut nav = row();
            let tabs: &[(&str, &str)] = if domain_mode {
                &[
                    ("domain", "业务域档案"),
                    ("spec", "需求"),
                    ("dev", "开发"),
                    ("project", "项目"),
                ]
            } else {
                &[
                    ("module", "模块档案"),
                    ("spec", "需求"),
                    ("dev", "开发"),
                    ("engineering", "工程"),
                    ("project", "项目"),
                ]
            };
            for &(k, label) in tabs {
                nav = nav.child(button(
                    format!("doc-{k}"),
                    label,
                    p.kind == k,
                    cx,
                    move |a, _| {
                        a.spec.kind = k.into();
                        a.spec.confirm = false;
                        a.spec.message.clear();
                    },
                ));
            }
            nav = nav.child(button(
                "archive-picker",
                "切换档案",
                false,
                cx,
                |a, _| {
                    a.spec.id.clear();
                    a.spec.domain_id.clear();
                },
            ));
            head = head.child(nav);
        }
        if !p.message.is_empty() {
            head = head.child(
                div()
                    .text_color(Theme::accent_amber())
                    .child(p.message.clone()),
            );
        }
        if p.busy && p.data.is_null() {
            return root.child(head).child(note("正在读取文档…"));
        }
        if p.editor.is_some() {
            head = head.child(row().child(note("Markdown")).when(!p.busy, |d| {
                d.child(button("cancel-spec", "取消", false, cx, |a, _| {
                    a.spec.editor = None;
                    a.refresh_docs();
                }))
                .child(button("save-spec", "保存", true, cx, |a, cx| {
                    if let Some(e) = &a.spec.editor {
                        let text = e.read(cx).text.clone();
                        a.save_doc(text);
                    }
                }))
            }));
        } else if !p.busy {
            let mut actions = row().child(button("spec-refresh", "刷新", false, cx, |a, _| {
                a.refresh_docs()
            }));
            if !ro && !doc.is_null() {
                actions = actions.child(button(
                    "doc-edit",
                    if meta["status"] == "idle" {
                        "开始变更"
                    } else {
                        "编辑"
                    },
                    false,
                    cx,
                    |a, cx| {
                        let text = editable(&a.spec.data, &a.spec.kind);
                        let height = if a.bottom_panel_maximized {
                            480.
                        } else {
                            (a.bottom_panel_height - 120.).max(140.)
                        };
                        a.spec.editor =
                            Some(cx.new(|cx| Composer::field(text, "Markdown", height, cx)));
                    },
                ));
                if v["progress"]["verified"] == true {
                    actions=actions.child(button("doc-finish",if p.confirm{"确认验收归档"}else{"验收归档"},true,cx,|a,_|{
                    if !a.spec.confirm{a.spec.confirm=true;return;}
                    let d=&a.spec.data["docs"];
                    a.request_doc("finish",json!({"revisions":{"spec":d["spec"]["revision"],"dev":d["dev"]["revision"]}}));
                }));
                }
            }
            head = head.child(actions);
        }
        let mut body = div()
            .id(SharedString::from(format!(
                "doc-scroll-{}-{}-{}",
                p.domain_id, p.id, p.kind
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(14.));
        if let Some(editor) = &p.editor {
            body = body.child(editor.clone());
        } else if !doc.is_null() {
            let raw = s(doc, "content");
            let md = if matches!(p.kind.as_str(), "spec" | "dev") {
                let active = meta["status"] == "active";
                let label = if active {
                    format!("进行中  ·  {} / {}", meta["done"], meta["total"])
                } else if !s(meta, "completedAt").is_empty() {
                    format!(
                        "空闲  ·  上次完成 {}",
                        s(meta, "completedAt").chars().take(8).collect::<String>()
                    )
                } else {
                    "空闲  ·  尚未开始".into()
                };
                body = body.child(
                    div()
                        .mb(px(12.))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(6.))
                        .bg(Theme::bg_selected())
                        .text_color(Theme::accent_blue())
                        .child(label),
                );
                raw.splitn(3, "---").nth(2).unwrap_or(raw)
            } else {
                raw
            };
            body = body.child(crate::ui::markdown::render_markdown(usize::MAX / 2, md, cx));
            if meta["status"] == "active" && !ro && !p.busy {
                body = body.child(div().mt(px(14.)).mb(px(6.)).child(note("勾选后自动保存")));
                for task in meta["tasks"].as_array().into_iter().flatten() {
                    let i = task["line"].as_u64().unwrap_or_default() as usize;
                    let done = task["done"] == true;
                    body = body.child(div().mb(px(4.)).child(button(
                        format!("task-{i}"),
                        format!("{}  {}", if done { "✓" } else { "□" }, s(task, "title")),
                        done,
                        cx,
                        move |a, _| {
                            let doc = &a.spec.data["docs"][&a.spec.kind];
                            a.save_doc(toggle(s(doc, "content"), i));
                        },
                    )));
                }
            }
            body = body.child(div().mt(px(18.)).child(note(s(doc, "path").to_owned())));
        }
        root = root.child(head).child(body);
        if p.editor.is_none() && !v.is_null() {
            let mut foot = row()
                .p(px(10.))
                .border_t_1()
                .border_color(Theme::border())
                .child(note("Agent"));
            for (key, title) in [
                ("plan", "规划需求"),
                ("build", "执行开发"),
                ("verify", "核对验收"),
            ] {
                if ro && key != "verify" {
                    continue;
                }
                foot = foot.child(button(
                    format!("spec-agent-{key}"),
                    title,
                    key == "plan",
                    cx,
                    move |a, cx| {
                        if let Err(e) = a.spec_agent(key, cx) {
                            a.spec.message = e;
                        } else {
                            a.spec.expanded = false;
                        }
                    },
                ));
            }
            root = root.child(foot);
        }
        root
    }
}
