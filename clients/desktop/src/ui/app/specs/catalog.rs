//! Workspace catalog. Scope keys are stable IDs, never display names or tree paths.
use crate::ui::components::{UiAction};
use super::*;

const ROLES: [(&str, &str); 3] = [
    ("core", "核心"),
    ("collaborator", "协作"),
    ("reference", "参考"),
];

pub(super) fn role_label(value: &str) -> &'static str {
    ROLES
        .iter()
        .find(|p| p.0 == value)
        .map(|p| p.1)
        .unwrap_or("未关联")
}

pub(super) fn nodes(item: &Value) -> Vec<Value> {
    if let Some(links) = item["associations"].as_array() {
        return links.clone();
    }
    let mut links = Vec::new();
    if item["owner"]["scope"].is_object() {
        links.push(json!({"scope":item["owner"]["scope"],"role":"core"}));
    }
    links.extend(
        list(&item["impacts"])
            .iter()
            .map(|t| json!({"scope":t["scope"],"role":"collaborator"})),
    );
    links
}
pub(super) fn role<'a>(item: &'a Value, scope: &Value) -> Option<&'a str> {
    if scope.is_null() {
        return None;
    }
    if item["associations"].is_array() {
        return list(&item["associations"])
            .iter()
            .find(|t| t["scope"] == *scope)
            .and_then(|t| t["role"].as_str());
    }
    if item["owner"]["scope"] == *scope {
        return Some("core");
    }
    list(&item["impacts"])
        .iter()
        .any(|t| t["scope"] == *scope)
        .then_some("collaborator")
}
pub(super) fn associated(item: &Value, scope: &Value) -> bool {
    role(item, scope).is_some()
}

fn toggle(nodes: &mut Vec<Value>, scope: &Value, role: &str) {
    if let Some(i) = nodes.iter().position(|n| n["scope"] == *scope) {
        if nodes[i]["role"] == role {
            nodes.remove(i);
        } else {
            nodes[i]["role"] = json!(role);
        }
    } else {
        nodes.push(json!({"scope":scope,"role":role}))
    }
}

fn group(item: &Value) -> usize {
    match text(&item["stage"]) {
        "done" => 1,
        "archived" => 2,
        _ => 0,
    }
}

impl Manager {
    pub(in crate::ui::app) fn editing(&self) -> bool {
        self.writing
            || self.editor.is_some()
            || self.form.is_some()
            || self.associations.is_some()
    }
    pub(super) fn sync_summary(&mut self, r: &Value) {
        let Some(rows) = self.index["list"].as_array_mut() else {
            return;
        };
        let d = &r["definition"];
        if let Some(old) = rows.iter().find(|s| s["id"] == r["id"])
            && old["revision"].as_u64() >= r["revision"].as_u64()
        {
            return;
        }
        rows.retain(|s| s["id"] != r["id"]);
        let total_tasks = lines(r, "T").count();
        rows.push(json!({"id":r["id"],"stage":r["stage"],"updated":r["updated"],"revision":r["revision"],"title":d["title"],"associations":nodes(d),"source":r["source"],"done":list(&r["done"]).len(),"totalTasks":total_tasks}));
        rows.sort_by_key(|s| std::cmp::Reverse(s["updated"].as_i64().unwrap_or_default()));
    }

    pub(in crate::ui::app) fn entries(&self) -> &[Value] {
        list(&self.index["list"])
    }
    pub(in crate::ui::app) fn workspace(&self) -> String {
        text(&self.index["workspace"]).to_owned()
    }
    pub(in crate::ui::app) fn linked_count(&self, r: &Value) -> usize {
        nodes(&r["definition"]).len()
    }
    pub(super) fn remember(&mut self, id: &str) {
        if !self.directory && !self.scope.is_null() {
            self.remembered
                .insert(self.scope.to_string(), id.to_owned());
        }
    }
}
impl CodialApp {
    pub(in crate::ui::app) fn candidate_nodes(&self, record: &Value) -> Vec<Value> {
        list(&self.specs.index["targets"])
            .iter()
            .filter(|t| !associated(&record["definition"], &t["scope"]))
            .take(160)
            .cloned()
            .collect()
    }
    pub(in crate::ui::app) fn preview_recommendation(
        &mut self,
        record: Value,
        history: Value,
        proposed: Vec<Value>,
    ) {
        self.focus_details();
        let m = &mut self.specs;
        if m.editing() {
            m.message = "请先完成当前编辑，再查看推荐".into();
            return;
        }
        if m.entries()
            .iter()
            .any(|v| v["id"] == record["id"] && v["revision"] != record["revision"])
        {
            m.message = "Spec 版本已变化，请刷新后重新推荐".into();
            return;
        }
        let mut links = nodes(&record["definition"]);
        for node in proposed {
            if !links.iter().any(|n| n["scope"] == node["scope"]) {
                links.push(node)
            }
        }
        m.serial += 1;
        m.busy = false;
        m.directory = true;
        m.managing = true;
        m.record = record;
        m.history = history;
        m.tab = "spec";
        m.message = "推荐仅供预览，保存关联后才生效".into();
        m.associations = Some(links);
        m.picker = "nodes";
    }
    fn focus_details(&mut self) {
        self.open_canvas_spec();
    }
    pub(in crate::ui::app) fn select_spec(&mut self, id: &str, directory: bool) {
        self.focus_details();
        let m = &mut self.specs;
        if m.editing() {
            m.message = "请先保存或取消当前修改".into();
            return;
        }
        m.directory = directory;
        m.managing = false;
        m.picker = "";
        m.tab = "spec";
        m.pane_mode = "docs";
        m.dropdown = "";
        m.record = Value::Null;
        m.busy = false;
        m.legacy = Value::Null;
        m.remember(id);
        self.spec_request(
            "read",
            format!("id={}", encode_path_segment(id)),
            Value::Null,
        )
    }
    #[allow(dead_code)]
    pub(in crate::ui::app) fn new_spec(
        &mut self,
        global: bool,
        chat: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.focus_details();
        let m = &mut self.specs;
        if m.editing() {
            m.message = "请先保存或取消当前修改".into();
            return;
        }
        if m.index.is_null() {
            return;
        }
        m.serial += 1;
        m.busy = false;
        m.directory = global;
        m.record = Value::Null;
        m.bind_after_save = chat;
        self.edit_change(Value::Null, cx)
    }
    #[allow(dead_code)]
    pub(super) fn bottom_spec_catalog(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;

        let mut list_body = div()
            .id("bottom-spec-catalog-all")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(6.))
            .py(px(6.));

        if m.index.is_null() && !m.busy && self.connected {
            list_body = list_body.child(button(
                "spec-refresh",
                "重新加载 Spec",
                false,
                cx,
                |a, _| a.spec_request("index", String::new(), Value::Null),
            ));
        } else {
            let mut sections: [Vec<&Value>; 3] = Default::default();
            for item in m.entries() {
                sections[group(item)].push(item);
            }
            if sections.iter().all(Vec::is_empty) {
                list_body = list_body.child(
                    hint(if m.index.is_null() {
                        "尚未载入"
                    } else {
                        "暂无 Spec"
                    })
                    .px(px(6.))
                    .py(px(6.)),
                );
            }
            for (i, items) in sections.into_iter().enumerate() {
                if items.is_empty() {
                    continue;
                }
                let key = format!("spec:group:{i}");
                let expanded = self.expanded_nodes.contains(&key) == (i != 0);
                list_body = list_body.child(
                    div()
                        .id(SharedString::from(key.clone()))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .py(px(3.))
                        .px(px(4.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::text_secondary())
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .child(tree::chevron(expanded, Theme::text_muted()))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(["进行中", "已完成", "已归档 / 取消"][i]),
                        )
                        .child(hint(items.len().to_string()).text_size(px(10.)))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.toggle_expand(key.clone());
                            cx.notify()
                        })),
                );
                if expanded {
                    for item in items {
                        let id = text(&item["id"]).to_owned();
                        let title = text(&item["title"]).to_owned();
                        let selected = item["id"] == m.record["id"];
                        list_body = list_body.child(
                            div()
                                .id(SharedString::from(format!("spec-tree-{id}")))
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .pl(px(16.))
                                .pr(px(6.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .tooltip(tree::tooltip(title.clone()))
                                .text_size(px(12.))
                                .when(selected, |d| {
                                    d.bg(Theme::bg_selected()).text_color(Theme::accent_blue())
                                })
                                .hover(|d| d.bg(Theme::bg_hover()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(title),
                                )
                                .child(hint(stage(item)).text_size(px(10.5)))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    a.select_spec(&id, true);
                                    cx.notify()
                                })),
                        );
                    }
                }
            }
        }

        div()
            .w(px(236.0))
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
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_secondary())
                            .child("Spec 列表"),
                    )
                    .child(button("spec-reload", UiAction::Refresh, false, cx, |a, _| {
                        a.spec_request("list", String::new(), Value::Null)
                    })),
            )
            .child(list_body)
    }

    pub(super) fn node_picker(
        &self,
        root: gpui::Div,
        mut head: gpui::Div,
        mut body: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let m = &self.specs;
        let attach = m.picker == "attach";
        head = head.child(button(
            "nodes-close",
            if m.form.is_some() {
                "完成选择"
            } else {
                "取消"
            },
            false,
            cx,
            |a, _| {
                a.specs.associations = None;
                a.specs.picker = "";
                a.specs.message.clear();
                if a.specs.form.is_none() && !a.specs.record.is_null() {
                    a.specs.managing = false
                }
            },
        ));
        if let Some(nodes) = &m.associations {
            let req = json!({"workspace":m.index["workspace"],"action":"associate","id":m.record["id"],"revision":m.record["revision"],"associations":nodes});
            head = head.child(button(
                "nodes-save",
                "保存关联",
                true,
                cx,
                move |a, _| a.spec_request("write", String::new(), req.clone()),
            ));
        }
        body = body.child(hint(if attach {
            "选择角色，将当前节点关联到已有 Spec"
        } else {
            "可选择多个核心节点。再次点击已选角色即可解除关联。"
        }));
        let selected = m
            .associations
            .as_deref()
            .or_else(|| m.form.as_ref().map(|f| f.nodes.as_slice()))
            .unwrap_or_default();
        for (i, n) in selected.iter().enumerate().filter(|(_, n)| {
            !list(&m.index["targets"])
                .iter()
                .any(|v| v["scope"] == n["scope"])
        }) {
            let scope = n["scope"].clone();
            body = body.child(row().child(hint(format!("已失效 · {scope}"))).child(button(
                format!("remove-lost-{i}"),
                "移除",
                false,
                cx,
                move |a, _| {
                    if let Some(set) = a
                        .specs
                        .associations
                        .as_mut()
                        .or_else(|| a.specs.form.as_mut().map(|f| &mut f.nodes))
                    {
                        set.retain(|v| v["scope"] != scope)
                    }
                },
            )));
        }
        let mut count = 0;
        let mut choices = list(&m.index[if attach { "list" } else { "targets" }])
            .iter()
            .enumerate()
            .collect::<Vec<_>>();
        if !attach {
            choices.sort_by_key(|(_, t)| !selected.iter().any(|n| n["scope"] == t["scope"]));
        }
        for (i, t) in choices {
            if attach && (associated(t, &m.scope) || group(t) == 2) {
                continue;
            }
            count += 1;
            let title = if attach {
                text(&t["title"]).to_owned()
            } else {
                label(t)
            };
            let mut options = row().mt(px(3.));
            for (key, name) in ROLES {
                let target = t.clone();
                let on = selected
                    .iter()
                    .any(|n| n["scope"] == t["scope"] && n["role"] == key);
                options = options.child(button(
                    format!("pick-{i}-{key}"),
                    name,
                    on,
                    cx,
                    move |a, _| {
                        let m = &mut a.specs;
                        if attach {
                            let mut links = nodes(&target);
                            toggle(&mut links, &m.scope, key);
                            let req = json!({
                                "action":"associate",
                                "workspace":m.index["workspace"],
                                "id":target["id"],
                                "revision":target["revision"],
                                "associations":links
                            });
                            a.spec_request("write", String::new(), req);
                        } else if let Some(f) = &mut m.form {
                            toggle(&mut f.nodes, &target["scope"], key)
                        } else if let Some(links) = &mut m.associations {
                            toggle(links, &target["scope"], key)
                        }
                    },
                ));
            }
            body = body.child(div().mt(px(12.)).child(title)).child(options);
        }
        if count == 0 {
            body = body.child(hint("暂无可关联的记录").mt(px(12.)))
        }
        root.child(head).child(body)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_row_per_spec_and_one_role_per_scope() {
        let scope = json!({"kind":"workspace"});
        let mut v = vec![];
        toggle(&mut v, &scope, "core");
        toggle(&mut v, &scope, "reference");
        assert_eq!(v.len(), 1);
        assert_eq!(role(&json!({"associations":v}), &scope), Some("reference"));
        toggle(&mut v, &scope, "reference");
        assert!(v.is_empty());
        let mut m = Manager {
            index: json!({"list":[]}),
            ..Default::default()
        };
        for revision in [1, 3, 2] {
            m.sync_summary(&json!({"id":"a","revision":revision,"definition":{"title":"test"}}))
        }
        assert_eq!(m.entries().len(), 1);
        assert_eq!(m.entries()[0]["revision"], 3);
    }
}
