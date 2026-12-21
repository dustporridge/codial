//! Workspace catalog. Scope keys are stable IDs, never display names or tree paths.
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
        "accepted" => 1,
        "archived" | "cancelled" => 2,
        _ => 0,
    }
}

impl Manager {
    pub(in crate::ui::app) fn editing(&self) -> bool {
        self.writing
            || self.editor.is_some()
            || self.form.is_some()
            || self.evidence.is_some()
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
        rows.push(json!({"id":r["id"],"stage":r["stage"],"updated":r["updated"],"revision":r["revision"],"title":d["title"],"associations":nodes(d),"source":r["source"],"done":list(&r["done"]).len()}));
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
        self.open_bottom_panel(BottomPanelTab::Spec);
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
    pub(in crate::ui::app) fn spec_directory(&self, cx: &mut Context<Self>) -> gpui::Div {
        let m = &self.specs;
        let mut block = div()
            .flex_none()
            .w_full()
            .text_size(px(12.))
            .py(px(4.))
            .text_color(Theme::text_primary());
        let open = !self.expanded_nodes.contains("spec:closed");
        let mut head = row().px(px(8.)).child(
            div()
                .id("spec-folder")
                .flex_1()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!(
                    "{}  Spec  ({})",
                    if open { "▾" } else { "▸" },
                    m.entries().len()
                ))
                .on_click(cx.listener(|a, _, _, cx| {
                    a.toggle_expand("spec:closed".into());
                    cx.notify()
                })),
        );
        if !m.index.is_null() && self.health.as_ref().is_some_and(|h| !h.read_only) {
            head = head.child(button("spec-new", "＋", false, cx, |a, cx| {
                a.new_spec(true, None, cx)
            }))
        }
        head = head.child(button(
            "spec-search",
            if m.search.is_some() {
                "收起"
            } else {
                "搜索"
            },
            false,
            cx,
            |a, cx| {
                if a.specs.search.take().is_none() {
                    let input =
                        cx.new(|cx| Composer::field(String::new(), "标题或关联节点", 32., cx));
                    cx.observe(&input, |_, _, cx| cx.notify()).detach();
                    a.specs.search = Some(input);
                    a.expanded_nodes.remove("spec:closed");
                }
            },
        ));
        block = block.child(head);
        if !open {
            return block;
        }
        let mut query = String::new();
        if let Some(search) = &m.search {
            query = search.read(cx).text.trim().to_lowercase();
            block = block.child(div().mx(px(8.)).my(px(5.)).child(search.clone()))
        }
        if m.index.is_null() && !m.busy && self.connected {
            return block.child(button(
                "spec-refresh",
                "重新加载 Spec",
                false,
                cx,
                |a, _| a.spec_request("index", String::new(), Value::Null),
            ));
        }
        let mut sections: [Vec<&Value>; 3] = Default::default();
        for item in m.entries() {
            if query.is_empty()
                || text(&item["title"]).to_lowercase().contains(&query)
                || nodes(item)
                    .iter()
                    .any(|n| m.name(&n["scope"]).to_lowercase().contains(&query))
            {
                sections[group(item)].push(item);
            }
        }
        if sections.iter().all(Vec::is_empty) {
            return block.child(
                hint(if m.index.is_null() {
                    "尚未载入"
                } else if query.is_empty() {
                    "暂无 Spec"
                } else {
                    "无匹配记录"
                })
                .ml(px(24.))
                .mt(px(3.)),
            );
        }
        for (i, items) in sections.into_iter().enumerate() {
            if items.is_empty() {
                continue;
            }
            let key = format!("spec:group:{i}");
            let expanded = !query.is_empty() || self.expanded_nodes.contains(&key) == (i != 0);
            block = block.child(
                div()
                    .id(SharedString::from(key.clone()))
                    .pl(px(22.))
                    .py(px(4.))
                    .cursor_pointer()
                    .text_color(Theme::text_secondary())
                    .child(format!(
                        "{}  {} ({})",
                        if expanded { "▾" } else { "▸" },
                        ["进行中", "已完成", "已归档 / 取消"][i],
                        items.len()
                    ))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.toggle_expand(key.clone());
                        cx.notify()
                    })),
            );
            if expanded {
                for item in items {
                    let id = text(&item["id"]).to_owned();
                    block = block.child(
                        div()
                            .id(SharedString::from(format!("spec-tree-{id}")))
                            .pl(px(32.))
                            .pr(px(8.))
                            .py(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .cursor_pointer()
                            .when(item["id"] == m.record["id"], |d| {
                                d.bg(Theme::bg_selected()).text_color(Theme::accent_blue())
                            })
                            .hover(|d| d.bg(Theme::bg_hover()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(text(&item["title"]).to_owned()),
                            )
                            .child(hint(stage(item)).text_size(px(10.)))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                a.select_spec(&id, true);
                                cx.notify()
                            })),
                    )
                }
            }
        }
        block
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
