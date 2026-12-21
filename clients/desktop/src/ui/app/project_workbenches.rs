//! Explorer state is independent from the workspace's shared analysis snapshot.
use super::agent::button;
use super::*;
use crate::api::types::{ProjectWorkbench, Workbench};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Boards {
    pub active: Option<String>,
    pub view: Option<Workbench>,
    opening: Option<String>,
    dialog: Option<Dialog>,
}
struct Dialog {
    name: gpui::Entity<Composer>,
    id: String,
    version: String,
    selected: HashSet<String>,
    error: String,
    busy: bool,
}

fn project(g: &Workbench, b: &ProjectWorkbench) -> Workbench {
    let ids: HashSet<_> = b.project_ids.iter().collect();
    let modules: Vec<_> = g
        .modules
        .iter()
        .filter(|m| ids.contains(&m.project_id))
        .cloned()
        .collect();
    let features: HashSet<_> = modules
        .iter()
        .flat_map(|m| m.features.iter().map(|f| &f.id))
        .collect();
    Workbench {
        revision: b.revision.clone(),
        pending: b.pending.clone(),
        business_domains: g
            .business_domains
            .iter()
            .filter(|d| b.domain_ids.contains(&d.id))
            .cloned()
            .collect(),
        projects: g
            .projects
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect(),
        edges: g
            .edges
            .iter()
            .filter(|e| features.contains(&e.from) && features.contains(&e.to))
            .cloned()
            .collect(),
        modules,
        ..Default::default()
    }
}

impl CodialApp {
    fn workbenches(&self) -> &[ProjectWorkbench] {
        self.facts
            .workbench
            .as_ref()
            .map(|g| g.workbenches.as_slice())
            .unwrap_or_default()
    }
    pub(super) fn active_board_name(&self) -> &str {
        self.workbenches()
            .iter()
            .find(|b| Some(&b.id) == self.boards.active.as_ref())
            .map(|b| b.name.as_str())
            .unwrap_or_default()
    }
    fn board_view(&self, id: &str) -> Option<Workbench> {
        let g = self.facts.workbench.as_ref()?;
        Some(project(g, g.workbenches.iter().find(|b| b.id == id)?))
    }
    pub(super) fn sync_workbenches(&mut self) {
        if let Some(id) = self.boards.opening.take() {
            self.boards.active = None;
            self.expanded_nodes.insert(format!("board:{id}"));
            self.open_board(&id, None);
        } else if let Some(id) = &self.boards.active {
            self.boards.view = self.board_view(id);
            if self.boards.view.is_none() {
                self.boards.active = None;
                self.domains = Default::default();
                self.board = Default::default();
            }
        }
        self.domains.sync(self.boards.view.as_ref());
        self.board.sync(self.boards.view.as_ref());
    }
    pub(super) fn open_board(&mut self, id: &str, domain: Option<String>) {
        if self.domains.editing() {
            self.status_message = "请先完成当前业务域编辑".into();
            self.layout.show_workbench();
            return;
        }
        if self.boards.active.as_deref() != Some(id) {
            let Some(view) = self.board_view(id) else {
                return;
            };
            self.boards.active = Some(id.into());
            self.boards.view = Some(view);
            self.domains = Default::default();
        }
        self.board = Default::default();
        self.board.mode = self.canvas_prefs.canvas_mode;
        self.layout.show_workbench();
        self.sidebar_collapsed = false;
        self.layout.show_inspector();
        let tab = self.layout.active_canvas().map(|(id, _)| id).unwrap_or(0);
        self.enter_domain(domain, tab);
        self.inspected = None;
        self.selected_feature = None;
        self.selected_node_id = None;
    }
    pub(super) fn explorer_group(
        &self,
        resources: bool,
        open: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (key, label, add) = if resources {
            ("resources:closed", "工程资源", "ws-add-project-btn")
        } else {
            ("workbenches:closed", "项目工作台", "new-workbench")
        };
        let writable = self
            .workspace
            .as_ref()
            .is_some_and(|w| w.workspace.is_some())
            && self.health.as_ref().is_some_and(|h| !h.read_only);
        tree::row(0)
            .child(
                div()
                    .id(key)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .child(tree::chevron(open, Theme::text_muted()))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(label),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.toggle_expand(key.to_owned());
                        cx.notify();
                    })),
            )
            .when(open && writable, |row| {
                row.child(
                    div()
                        .id(add)
                        .flex_none()
                        .w(px(22.))
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(15.))
                        .text_color(Theme::text_secondary())
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_selected()).text_color(Theme::accent_blue()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.workspace_menu_open = false;
                            s.project_context_menu = None;
                            if resources {
                                s.add_project_error = None;
                                s.add_project_modal_open = true;
                            } else {
                                s.edit_board(None, cx);
                            }
                            cx.notify();
                        }))
                        .child("＋"),
                )
            })
    }

    pub(super) fn workbench_tree(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut list = div().flex_none().flex().flex_col();
        if self.workbenches().is_empty() {
            return list.child(
                div()
                    .pl(px(tree::label_left(1)))
                    .py(px(6.))
                    .text_size(px(11.))
                    .text_color(Theme::text_muted())
                    .child("暂无项目工作台"),
            );
        }
        for b in self.workbenches() {
            let id = b.id.clone();
            let key = format!("board:{id}");
            let expanded = self.expanded_nodes.contains(&key);
            let active = self.boards.active.as_ref() == Some(&b.id);
            let selected = active
                && matches!(
                    self.inspector_selection(),
                    specs::inspector::Selection::Workbench(_)
                );
            let edit = id.clone();
            list = list.child(
                tree::row(1)
                    .when(selected, |r| r.bg(Theme::bg_selected()))
                    .child(
                        div()
                            .id(SharedString::from(key.clone()))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.toggle_expand(key.clone());
                                s.open_board(&id, None);
                                cx.notify();
                            }))
                            .child(tree::chevron(expanded, Theme::text_muted()))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(Theme::text_primary())
                                    .child(b.name.clone()),
                            ),
                    )
                    .when(self.health.as_ref().is_some_and(|h| !h.read_only), |row| {
                        row.child(
                            div()
                                .id(SharedString::from(format!("manage-{edit}")))
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(Theme::text_secondary())
                                .hover(|el| el.text_color(Theme::accent_blue()))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.edit_board(Some(&edit), cx);
                                    cx.notify();
                                }))
                                .child(format!("{} 工程 · 设置", b.project_ids.len())),
                        )
                    }),
            );
            if !expanded {
                continue;
            }
            for d in self
                .facts
                .workbench
                .iter()
                .flat_map(|g| &g.business_domains)
                .filter(|d| b.domain_ids.contains(&d.id))
            {
                let did = d.id.clone();
                let selected = active
                    && self.domains.active.as_ref() == Some(&did)
                    && self.layout.workbench_active();
                list = list.child(
                    tree::row(2)
                        .id(SharedString::from(format!("wb-dom:{did}")))
                        .cursor_pointer()
                        .when(selected, |r| r.bg(Theme::bg_selected()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.enter_workbench_domain(Some(did.clone()));
                            cx.notify();
                        }))
                        .child(tree::icon("◇", Theme::accent_blue()))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(Theme::text_primary())
                                .child(d.name.clone()),
                        )
                        .when(d.dirty, |r| {
                            r.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(Theme::accent_amber())
                                    .child("待复核"),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .child(d.members.len().to_string()),
                        ),
                );
            }
            let plan = b.id.clone();
            let id = b.id.clone();
            list = list.child(
                tree::row(2)
                    .id(SharedString::from(format!("domains-{id}")))
                    .cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open_board(&id, None);
                        s.open_domain_home();
                        cx.notify();
                    }))
                    .child(tree::icon("⚙", Theme::text_muted()))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(Theme::text_secondary())
                            .child(if b.pending.is_some() {
                                "管理业务域 · 有待审提案"
                            } else {
                                "管理 / 新建业务域"
                            }),
                    ),
            );
            if self.health.as_ref().is_some_and(|h| !h.read_only) && !b.project_ids.is_empty() {
                list = list.child(
                    tree::row(2)
                        .id(SharedString::from(format!("plan-{plan}")))
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.domains.editing() {
                                s.open_board(&plan, None);
                                s.start_full_plan(cx);
                            }
                            cx.notify();
                        }))
                        .child(tree::icon("✦", Theme::accent_blue()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(Theme::accent_blue())
                                .child("智能规划"),
                        ),
                );
            }
        }
        list
    }

    pub(super) fn edit_board(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        if self.domains.editing() {
            self.status_message = "请先完成当前业务域编辑".into();
            self.layout.show_workbench();
            return;
        }
        let b = self
            .workbenches()
            .iter()
            .find(|b| Some(b.id.as_str()) == id)
            .cloned()
            .unwrap_or_default();
        self.boards.dialog = Some(Dialog {
            id: b.id,
            version: b.version,
            name: cx.new(|cx| Composer::field(b.name, "工作台名称", 38., cx)),
            selected: b.project_ids.into_iter().collect(),
            error: String::new(),
            busy: false,
        });
    }

    fn save_workbench(&mut self, cx: &mut Context<Self>) {
        let (Some(w), Some(form)) = (&self.workspace, &mut self.boards.dialog) else {
            return;
        };
        if form.busy {
            return;
        }
        let name = form.name.read(cx).text.trim();
        if name.is_empty() {
            form.error = "请填写工作台名称".into();
            return;
        }
        let root = w.root.clone();
        let ids: Vec<_> = self
            .tree
            .iter()
            .filter(|p| form.selected.contains(&p.project_id))
            .map(|p| &p.project_id)
            .collect();
        let body =
            json!({"name":name,"root":root,"projectIds":ids,"id":form.id,"version":form.version});
        let client = self.client.clone();
        let tx = self.tx.clone();
        form.error.clear();
        form.busy = true;
        std::thread::spawn(move || {
            let result = client
                .post_json::<Value>("/api/workbenches", &body)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::WorkbenchSaved(root, result));
        });
    }
    pub(super) fn workbench_saved(&mut self, root: String, result: Result<Value, String>) {
        if self.workspace.as_ref().is_none_or(|w| w.root != root) {
            return;
        }
        let Some(form) = &mut self.boards.dialog else {
            return;
        };
        form.busy = false;
        match result {
            Ok(value) => {
                self.boards.opening = value["id"].as_str().map(str::to_owned);
                self.boards.dialog = None;
                self.trigger_refresh();
            }
            Err(e) => form.error = e,
        }
    }

    pub(super) fn workbench_dialog(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let f = self.boards.dialog.as_ref()?;
        let creating = f.id.is_empty();
        let mut choices = div()
            .id("board-resources")
            .flex()
            .flex_col()
            .max_h(px(250.))
            .overflow_y_scroll();
        for p in &self.tree {
            let id = p.project_id.clone();
            let checked = f.selected.contains(&id);
            choices = choices.child(
                div()
                    .id(SharedString::from(format!("choose-{id}")))
                    .cursor_pointer()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(29.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .gap(px(8.))
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(f) = &mut s.boards.dialog
                            && !f.busy
                            && !f.selected.remove(&id)
                        {
                            f.selected.insert(id.clone());
                        }
                        cx.notify();
                    }))
                    .child(div().text_color(Theme::accent_blue()).child(if checked {
                        "☑"
                    } else {
                        "□"
                    }))
                    .child(div().flex_1().truncate().child(p.project_name.clone())),
            );
        }
        let mut actions = div().flex().gap(px(8.)).justify_end();
        if f.busy {
            actions = actions.child("正在保存…");
        } else {
            actions = actions
                .child(button("cancel-board", "取消", false, cx, |s, _| {
                    s.boards.dialog = None
                }))
                .child(button(
                    "save-board",
                    if creating { "创建" } else { "保存" },
                    true,
                    cx,
                    |s, cx| s.save_workbench(cx),
                ));
        }
        Some(
            div()
                .id("board-overlay")
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000066))
                .child(
                    div()
                        .w(px(410.))
                        .p(px(18.))
                        .rounded(px(9.))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .text_size(px(12.))
                        .text_color(Theme::text_primary())
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if creating {
                                    "新建项目工作台"
                                } else {
                                    "项目工作台设置"
                                }),
                        )
                        .child(f.name.clone())
                        .child(div().text_color(Theme::text_secondary()).child(format!(
                            "工程资源 · 已选 {} 项，可稍后添加",
                            f.selected.len()
                        )))
                        .when(self.tree.is_empty(), |el| {
                            el.child("暂无工程资源，可先创建空工作台")
                        })
                        .child(choices)
                        .when(!f.error.is_empty(), |el| {
                            el.child(div().text_color(Theme::accent_red()).child(f.error.clone()))
                        })
                        .child(actions),
                )
                .into_any_element(),
        )
    }
}

#[test]
fn projecting_a_board_keeps_only_its_projects_domains_and_internal_edges() {
    let graph: Workbench=serde_json::from_value(json!({
        "projects":[{"id":"a","name":"one"},{"id":"b","name":"two"}],
        "modules":[{"id":"m","name":"mod","projectId":"a","entries":1,"exits":0,"features":[{"id":"f","name":"f"},{"id":"g","name":"g"}]}],
        "edges":[{"from":"f","to":"g","candidate":false,"label":"ok"},{"from":"g","to":"h","candidate":true,"label":"outside"}],
        "businessDomains":[{"id":"one"},{"id":"two"}],
        "workbenches":[{"id":"x","projectIds":["a"],"domainIds":["two"]},{"id":"y"}]
    })).unwrap();
    let x = project(&graph, &graph.workbenches[0]);
    assert_eq!(x.projects.len(), 1);
    assert_eq!(x.edges.len(), 1);
    assert_eq!(x.business_domains.len(), 1);
    assert_eq!(x.business_domains[0].id, "two");
    let y = project(&graph, &graph.workbenches[1]);
    assert!(
        y.projects.is_empty()
            && y.modules.is_empty()
            && y.edges.is_empty()
            && y.business_domains.is_empty()
    );
}
