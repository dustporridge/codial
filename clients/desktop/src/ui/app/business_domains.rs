use super::agent::button;
use super::*;
use crate::api::types::{BusinessDomain, BusinessMember, Workbench};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, PartialEq)]
enum Page {
    #[default]
    Home,
    Canvas,
    Edit,
    Review,
}
#[derive(Default)]
pub(super) struct Browser {
    page: Page,
    pub active: Option<String>,
    pub outside: bool,
    pub extra: HashSet<String>,
    editor: Option<Editor>,
    deleting: Option<String>,
    busy: bool,
    notice: String,
}
struct Editor {
    id: String,
    rev: String,
    name: gpui::Entity<Composer>,
    desc: gpui::Entity<Composer>,
    expanded: HashSet<String>,
    // None means whole module, including future features.
    selected: BTreeMap<String, Option<BTreeSet<String>>>,
}
impl Browser {
    pub(super) fn editing(&self) -> bool {
        self.busy || self.editor.is_some()
    }
    pub fn sync(&mut self, g: Option<&Workbench>) {
        if let Some(g) = g {
            if self
                .active
                .as_ref()
                .is_some_and(|id| !g.business_domains.iter().any(|d| &d.id == id))
            {
                self.active = None;
                if self.page == Page::Canvas {
                    self.page = Page::Home;
                }
            }
            if self.page == Page::Review && g.pending.is_none() {
                self.page = Page::Home;
            }
        }
    }
    pub fn canvas(&self) -> bool {
        self.page == Page::Canvas
    }
    pub fn selected<'a>(&self, g: &'a Workbench) -> Option<&'a BusinessDomain> {
        g.business_domains
            .iter()
            .find(|d| Some(&d.id) == self.active.as_ref())
    }
    pub fn project(&self, g: &Workbench) -> Option<Workbench> {
        let domain = self.selected(g)?;
        let mut ids = HashSet::new();
        let mut members = HashSet::new();
        for member in &domain.members {
            if let Some(m) = g
                .modules
                .iter()
                .find(|m| m.id == member.module_id && m.project_id == member.project_id)
            {
                members.insert((&m.project_id, &m.id));
                ids.extend(
                    m.features
                        .iter()
                        .filter(|f| {
                            member.scope == "all"
                                || member.chain_ids.contains(&f.id)
                                || self.extra.contains(&m.id)
                        })
                        .map(|f| &f.id),
                );
            }
        }
        let mut visible = ids.clone();
        let edges = g
            .edges
            .iter()
            .filter(|e| {
                let (a, b) = (ids.contains(&e.from), ids.contains(&e.to));
                if self.outside && (a || b) {
                    visible.extend([&e.from, &e.to]);
                    true
                } else {
                    a && b
                }
            })
            .cloned()
            .collect();
        let modules: Vec<_> = g
            .modules
            .iter()
            .filter_map(|m| {
                if !members.contains(&(&m.project_id, &m.id))
                    && !m.features.iter().any(|f| visible.contains(&f.id))
                {
                    return None;
                }
                let mut m = m.clone();
                m.features.retain(|f| visible.contains(&f.id));
                (members.contains(&(&m.project_id, &m.id)) || !m.features.is_empty()).then_some(m)
            })
            .collect();
        let active_projects: HashSet<&str> =
            modules.iter().map(|m| m.project_id.as_str()).collect();
        let projects = g
            .projects
            .iter()
            .filter(|p| active_projects.contains(p.id.as_str()))
            .cloned()
            .collect();
        Some(Workbench {
            projects,
            modules,
            edges,
            ..Default::default()
        })
    }
}

fn col() -> gpui::Div {
    div().flex().flex_col().gap(px(9.)).flex_none().min_w_0()
}
fn row() -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .flex_none()
}
fn caption(t: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .text_color(Theme::text_secondary())
        .child(t.into())
}
fn title(t: impl Into<SharedString>) -> gpui::Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::text_primary())
        .child(t.into())
}
fn card() -> gpui::Div {
    col()
        .p(px(18.))
        .shadow_sm()
        .bg(Theme::bg_card())
        .border_1()
        .border_color(Theme::border())
        .rounded(px(10.))
}

impl CodialApp {
    pub(super) fn open_domain_home(&mut self) {
        if !self.domains.busy && self.domains.editor.is_none() {
            self.domains.page = Page::Home;
            self.domains.deleting = None;
            self.domains.notice.clear();
        }
    }
    pub(super) fn enter_workbench_domain(&mut self, id: Option<String>) {
        let owner = id.as_ref().and_then(|did| self.facts.workbench.as_ref()?.workbenches.iter()
            .find(|b| b.domain_ids.contains(did)).map(|b| b.id.clone()))
            .or_else(|| self.boards.active.clone());
        if let Some(board) = owner {
            self.open_board(&board, id);
        }
    }
    pub(super) fn enter_domain(&mut self, id: Option<String>, tab: u64) {
        let changed = self.domains.active != id;
        self.domains.page = Page::Canvas;
        if changed {
            self.domains.active = id;
            self.domains.extra.clear();
            self.domains.outside = false;
            self.board = Default::default();
            self.board.mode = self.canvas_prefs.canvas_mode;
            self.canvas_viewports.remove(&tab);
        }
        self.sync_selection();
    }
    fn edit_domain(&mut self, domain: &BusinessDomain, cx: &mut Context<Self>) {
        let Some(g) = self.boards.view.as_ref() else {
            return;
        };
        let id = if domain.id.is_empty() {
            format!(
                "wd-{:x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )
        } else {
            domain.id.clone()
        };
        let mut editor = Editor {
            id,
            rev: g.revision.clone(),
            name: cx.new(|cx| Composer::field(domain.name.clone(), "业务域名称", 38., cx)),
            desc: cx.new(|cx| Composer::field(domain.summary.clone(), "职责说明（可选）", 64., cx)),
            expanded: HashSet::new(),
            selected: Default::default(),
        };
        for member in &domain.members {
            let Some(m) = g
                .modules
                .iter()
                .find(|m| m.id == member.module_id && m.project_id == member.project_id)
            else {
                continue;
            };
            let selection = if member.scope == "all" {
                None
            } else {
                editor.expanded.insert(m.id.clone());
                let ids: BTreeSet<_> = member
                    .chain_ids
                    .iter()
                    .filter(|id| m.features.iter().any(|f| &f.id == *id))
                    .cloned()
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                Some(ids)
            };
            editor.selected.insert(m.id.clone(), selection);
        }
        self.domains.notice.clear();
        self.domains.deleting = None;
        self.domains.editor = Some(editor);
        self.domains.page = Page::Edit;
    }
    fn save_domain(&mut self, cx: &mut Context<Self>) {
        let (Some(e), Some(g)) = (self.domains.editor.as_ref(), self.boards.view.as_ref())
        else {
            return;
        };
        let name = e.name.read(cx).text.trim();
        if name.is_empty() || e.selected.is_empty() {
            self.domains.notice = "请填写名称并选择至少一个模块或功能".into();
            return;
        }
        let members: Vec<_> = g
            .modules
            .iter()
            .filter_map(|m| {
                let selected = e.selected.get(&m.id)?;
                Some(BusinessMember {
                    module_id: m.id.clone(),
                    project_id: m.project_id.clone(),
                    scope: if selected.is_some() {
                        "selected"
                    } else {
                        "all"
                    }
                    .into(),
                    role: "core".into(),
                    chain_ids: selected.iter().flatten().cloned().collect(),
                })
            })
            .collect();
        self.write_domain("save",json!({"revision":e.rev,"domain":{"id":e.id,"name":name,"summary":e.desc.read(cx).text.trim(),"members":members}}));
    }
    fn write_domain(&mut self, op: &'static str, mut body: Value) {
        let Some(id) = &self.boards.active else {return};
        body["workbenchId"] = json!(id);
        body["root"] = json!(self.workspace.as_ref().map(|w| &w.root));
        if self.domains.busy {
            return;
        }
        let Some(ws) = &self.workspace else { return };
        let root = ws.root.clone();
        let client = self.client.clone();
        let tx = self.tx.clone();
        self.domains.busy = true;
        self.domains.notice.clear();
        std::thread::spawn(move || {
            let result = client
                .post_json::<Value>(&format!("/api/business-domains/{op}"), &body)
                .map(|_| ())
                .map_err(|e| e.to_string());
            let _ = tx.send(AsyncMsg::DomainWrite(root, result));
        });
    }
    pub(super) fn domain_written(&mut self, root: String, result: Result<(), String>) {
        if self.workspace.as_ref().is_none_or(|w| w.root != root) {
            return;
        }
        self.domains.busy = false;
        match result {
            Ok(()) => {
                self.domains.editor = None;
                self.open_domain_home();
                self.domains.notice = "业务域已更新".into();
                self.trigger_refresh();
            }
            Err(error) => self.domains.notice = error,
        }
    }
    fn domain_form(&self, g: &Workbench, cx: &mut Context<Self>) -> gpui::Div {
        let Some(e) = self.domains.editor.as_ref() else {
            return col();
        };
        let mut form = col().child(
            row()
                .child(title("编辑业务域"))
                .child(div().flex_1())
                .child(button("cancel-domain", "取消", false, cx, |s, _| {
                    s.domains.editor = None;
                    s.open_domain_home();
                }))
                .when(e.rev == g.revision, |d| {
                    d.child(button(
                        "save-domain",
                        "保存业务域",
                        true,
                        cx,
                        |s, cx| s.save_domain(cx),
                    ))
                }),
        );
        if e.rev != g.revision {
            form = form.child(caption("工作台数据已更新，请取消后重新编辑。"));
        }
        form=form.child(card().child(e.name.clone()).child(e.desc.clone()))
        .child(caption(format!("已选 {} 个模块  ·  整个模块包含后续新增功能。逐项勾选只保存指定功能。保存时清理失效引用。",e.selected.len())));
        for p in &g.projects {
            let mut group = card().child(title(p.name.clone()));
            for m in g.modules.iter().filter(|m| m.project_id == p.id) {
                let key = m.id.clone();
                let open = e.expanded.contains(&key);
                let selection = e.selected.get(&key);
                let flag = match selection {
                    None => "□",
                    Some(None) => "✓",
                    Some(Some(_)) => "◩",
                };
                let id = key.clone();
                group = group.child(
                    row()
                        .child(button(
                            format!("fold-{id}"),
                            if open { "▾" } else { "▸" },
                            false,
                            cx,
                            move |s, _| {
                                if let Some(e) = &mut s.domains.editor
                                    && !e.expanded.remove(&id)
                                {
                                    e.expanded.insert(id.clone());
                                }
                            },
                        ))
                        .child(button(
                            format!("choose-{key}"),
                            format!("{flag}  {}", m.name),
                            selection.is_some(),
                            cx,
                            move |s, _| {
                                if let Some(e) = &mut s.domains.editor {
                                    if e.selected.contains_key(&key) {
                                        e.selected.remove(&key);
                                    } else {
                                        e.selected.insert(key.clone(), None);
                                    }
                                }
                            },
                        ))
                        .child(caption(match selection {
                            Some(Some(set)) => format!("已选 {} / {}", set.len(), m.features.len()),
                            Some(None) => "整个模块".into(),
                            None => format!("{} 个功能", m.features.len()),
                        })),
                );
                if open {
                    let mut choices = row().pl(px(36.));
                    for f in &m.features {
                        let key = m.id.clone();
                        let id = f.id.clone();
                        let selected = selection
                            .is_some_and(|v| v.as_ref().is_none_or(|set| set.contains(&id)));
                        choices = choices.child(button(
                            format!("feature-{id}"),
                            format!("{}  {}", if selected { "✓" } else { "□" }, f.name),
                            selected,
                            cx,
                            move |s, _| {
                                let Some(e) = &mut s.domains.editor else {
                                    return;
                                };
                                let mut set = match e.selected.remove(&key) {
                                    Some(None) => s
                                        .facts
                                        .workbench
                                        .as_ref()
                                        .and_then(|g| g.modules.iter().find(|m| m.id == key))
                                        .map(|m| m.features.iter().map(|f| f.id.clone()).collect())
                                        .unwrap_or_default(),
                                    Some(Some(ids)) => ids,
                                    None => BTreeSet::new(),
                                };
                                if !set.remove(&id) {
                                    set.insert(id.clone());
                                }
                                if !set.is_empty() {
                                    e.selected.insert(key.clone(), Some(set));
                                }
                            },
                        ));
                    }
                    group = group.child(choices);
                }
            }
            form = form.child(group);
        }
        form
    }
    fn domain_card(
        &self,
        g: &Workbench,
        d: &BusinessDomain,
        review: bool,
        readonly: bool,
        tab: u64,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut detail = col();
        let mut missing = 0;
        let mut projects = HashSet::new();
        let mut total = 0;
        for member in &d.members {
            let Some(m) = g
                .modules
                .iter()
                .find(|m| m.id == member.module_id && m.project_id == member.project_id)
            else {
                missing += 1;
                continue;
            };
            projects.insert(&m.project_id);
            let name = g
                .projects
                .iter()
                .find(|p| p.id == m.project_id)
                .map_or(&m.project_id, |p| &p.name);
            let description = if member.scope == "all" {
                total += m.features.len();
                format!("全部 {} 个功能", m.features.len())
            } else {
                let selected: Vec<_> = m
                    .features
                    .iter()
                    .filter(|f| member.chain_ids.contains(&f.id))
                    .map(|f| f.name.as_str())
                    .collect();
                total += selected.len();
                missing += member.chain_ids.len().saturating_sub(selected.len());
                selected.join("、")
            };
            let docs = m.id.clone();
            let active = !m.progress.is_null();
            detail = detail.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(Theme::bg_panel_header())
                    .child(
                        div()
                            .w(px(100.))
                            .truncate()
                            .text_color(Theme::accent_cyan())
                            .text_size(px(11.))
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(title(m.name.clone()))
                            .child(caption(description)),
                    )
                    .when(active, |v| {
                        v.child(
                            div()
                                .text_color(Theme::accent_green())
                                .text_size(px(11.))
                                .child(format!(
                                    "{}  {}/{}",
                                    if m.progress["status"] == "review" {
                                        "待验收"
                                    } else {
                                        "开发中"
                                    },
                                    m.progress["done"],
                                    m.progress["total"]
                                )),
                        )
                    })
                    .child(button(
                        format!("wd-doc-{:?}-{:?}", d.id, m.id),
                        "文档",
                        false,
                        cx,
                        move |a, _| a.show_docs(&docs, "module"),
                    )),
            );
        }
        let key = d.id.clone();
        let tag = if review {
            if g.business_domains.iter().any(|old| old.id == key) {
                "更新"
            } else {
                "新增"
            }
        } else if d.confirmed_by == "agent" {
            "Agent"
        } else {
            "人工确认"
        };
        let mut head = row()
            .child(
                div()
                    .w(px(4.))
                    .h(px(19.))
                    .rounded(px(2.))
                    .bg(Theme::accent_blue()),
            )
            .child(div().text_size(px(16.)).child(title(d.name.clone())))
            .child(
                div()
                    .rounded(px(10.))
                    .px(px(8.))
                    .py(px(3.))
                    .text_color(Theme::accent_purple())
                    .bg(Theme::accent_purple_dim())
                    .text_size(px(10.))
                    .child(tag),
            )
            .child(div().flex_1());
        if !review {
            let id = key.clone();
            head = head.child(button(
                format!("enter-{key}"),
                "进入泳道图",
                true,
                cx,
                move |s, _| s.enter_domain(Some(id.clone()), tab),
            ));
            if !readonly {
                let domain = d.clone();
                head = head.child(button(
                    format!("edit-{key}"),
                    "编辑",
                    false,
                    cx,
                    move |s, cx| s.edit_domain(&domain, cx),
                ));
                let id = key.clone();
                if self.domains.deleting.as_ref() == Some(&key) {
                    let rev = g.revision.clone();
                    head = head
                        .child(button(
                            format!("delete-{key}"),
                            "确认删除业务域",
                            false,
                            cx,
                            move |s, _| s.write_domain("delete", json!({"id":id,"revision":rev})),
                        ))
                        .child(button("cancel-delete", "取消", false, cx, |s, _| {
                            s.domains.deleting = None
                        }));
                } else {
                    head = head.child(button(
                        format!("delete-{key}"),
                        "删除",
                        false,
                        cx,
                        move |s, _| s.domains.deleting = Some(id.clone()),
                    ));
                }
            }
        }
        card()
            .child(head)
            .when(!d.summary.is_empty(), |v| {
                v.child(caption(d.summary.clone()))
            })
            .child(caption(format!(
                "{} 工程    ·    {} 模块    ·    {total} 功能",
                projects.len(),
                d.members.len()
            )))
            .when(!d.rationale.is_empty(), |v| {
                v.child(caption(format!("归纳依据   {}", d.rationale)))
            })
            .when(missing > 0, |v| {
                v.child(
                    div()
                        .text_color(Theme::accent_amber())
                        .child(format!("{missing} 项引用已失效，请编辑核对")),
                )
            })
            .child(detail)
    }
    pub(super) fn domain_page(
        &self,
        g: &Workbench,
        tab: u64,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let b = &self.domains;
        let readonly = self.health.as_ref().is_none_or(|h| h.read_only);
        let mut root = div()
            .id("business-domain-page")
            .size_full()
            .overflow_y_scroll()
            .bg(Theme::bg_app())
            .text_color(Theme::text_primary())
            .text_size(px(13.));
        let mut body = col().p(px(22.)).gap(px(15.));
        if b.busy {
            return root.child(body.child(title("正在更新业务域…")));
        }
        if !b.notice.is_empty() {
            body = body.child(caption(b.notice.clone()));
        }
        if b.page == Page::Edit && !readonly {
            return root.child(body.child(self.domain_form(g, cx)));
        }
        if b.page == Page::Review
            && let Some(draft) = &g.pending
        {
            let mut actions = row()
                .child(button("back", "‹ 业务域", false, cx, |s, _| {
                    s.open_domain_home()
                }))
                .child(title("审核 Agent 提案"))
                .child(div().flex_1());
            if !readonly {
                let id = draft.proposal_id.clone();
                actions =
                    actions.child(button("discard", "丢弃草案", false, cx, move |s, _| {
                        s.write_domain("discard", json!({"proposalId":id}))
                    }));
                if !draft.stale {
                    let id = draft.proposal_id.clone();
                    actions = actions.child(button(
                        "accept",
                        "确认并应用全部",
                        true,
                        cx,
                        move |s, _| s.write_domain("approve", json!({"proposalId":id})),
                    ));
                }
            }
            body = body.child(actions).child(caption(if draft.stale {
                "草案已过期，请重新规划。"
            } else {
                "确认后列出的业务域将受人工保护，未列出的业务域保持原状。"
            }));
            for d in &draft.domains {
                body = body.child(self.domain_card(g, d, true, true, tab, cx));
            }
            return root.child(body);
        }
        let mut actions = row()
            .child(div().text_size(px(19.)).child(title("业务域")))
            .child(caption(format!("{} 个业务域", g.business_domains.len())))
            .child(div().flex_1())
            .child(button(
                "all-domains",
                "全部模块",
                false,
                cx,
                move |s, _| s.enter_domain(None, tab),
            ));
        if !readonly {
            actions = actions
                .child(button(
                    "plan-domains",
                    "Agent 规划",
                    false,
                    cx,
                    |s, cx| {
                        s.domains.notice = match s.plan_business_domains(cx) {
                            Ok(()) => "已填入当前项目工作台规划提示，发送后可在这里审核提案。".into(),
                            Err(e) => e,
                        };
                    },
                ))
                .child(button(
                    "new-domain",
                    "＋ 新建业务域",
                    true,
                    cx,
                    |s, cx| s.edit_domain(&BusinessDomain::default(), cx),
                ));
        }
        let stats = [
            ("工程", g.projects.len(), Theme::accent_cyan()),
            ("业务模块", g.modules.len(), Theme::accent_blue()),
            (
                "功能链路",
                g.modules.iter().map(|m| m.features.len()).sum(),
                Theme::accent_purple(),
            ),
            (
                "进行中",
                g.modules.iter().filter(|m| !m.progress.is_null()).count(),
                Theme::accent_green(),
            ),
        ];
        let mut metrics = row().gap(px(10.));
        for (label, n, color) in stats {
            metrics = metrics.child(
                div()
                    .flex_1()
                    .min_w(px(100.))
                    .p(px(14.))
                    .rounded(px(9.))
                    .bg(Theme::bg_card())
                    .border_1()
                    .border_color(Theme::border())
                    .child(caption(label))
                    .child(
                        div()
                            .mt(px(5.))
                            .text_color(color)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(21.))
                            .child(n.to_string()),
                    ),
            );
        }
        body = body.child(actions).child(metrics);
        let impact = &self.facts.impact;
        if let Some(ids) = impact["affectedModules"]
            .as_array()
            .filter(|v| !v.is_empty())
        {
            let mut strip = row().child(caption("最近影响"));
            for m in g
                .modules
                .iter()
                .filter(|m| ids.iter().any(|v| v == &m.id))
                .take(6)
            {
                let id = m.id.clone();
                strip = strip.child(button(
                    format!("changed-{id}"),
                    m.name.clone(),
                    false,
                    cx,
                    move |a, _| a.show_docs(&id, "module"),
                ));
            }
            body = body.child(strip);
        }
        if let Some(draft) = &g.pending {
            body = body.child(
                card().child(
                    row()
                        .child(title(if draft.stale {
                            "Agent 提案已过期"
                        } else {
                            "Agent 提案待审核"
                        }))
                        .child(caption(format!("{} 个业务域", draft.domains.len())))
                        .child(button("preview", "查看提案", true, cx, |s, _| {
                            s.domains.page = Page::Review;
                            s.domains.notice.clear();
                        })),
                ),
            );
        }
        if g.business_domains.is_empty() {
            body=body.child(card().child(title("按业务目标组织跨工程功能")).child(caption("例如将前端登录、后端认证和用户模块的查询功能归入身份认证。选择全部模块可以直接浏览完整项目。")));
        }
        for d in &g.business_domains {
            body = body.child(self.domain_card(g, d, false, readonly, tab, cx));
        }
        root = root.child(body);
        root
    }
}

#[test]
fn filtering_keeps_lanes_and_one_hop_without_mutating_members() {
    let g:Workbench=serde_json::from_value(json!({
 "projects":[{"id":"web","name":"Web"},{"id":"api","name":"Backend"},{"id":"admin","name":"Admin"}],
 "modules":[
 {"id":"a","projectId":"admin","name":"Unrelated","entries":0,"exits":0,"features":[]},
 {"id":"a","projectId":"web","name":"Page","entries":1,"exits":1,"features":[{"id":"open","name":"Open"}]},
 {"id":"b","projectId":"api","name":"User","entries":1,"exits":1,"features":[{"id":"get","name":"Get"},{"id":"edit","name":"Edit"}]},
 {"id":"c","projectId":"api","name":"Order","entries":0,"exits":0,"features":[{"id":"list","name":"List"}]}],
 "edges":[{"from":"open","to":"get","label":"http","candidate":false},{"from":"get","to":"list","label":"call","candidate":false},{"from":"list","to":"edit","label":"call","candidate":false}],
 "businessDomains":[{"id":"identity","members":[{"projectId":"web","moduleId":"a","scope":"all"},{"projectId":"api","moduleId":"b","scope":"selected","chainIds":["get"]}]}]
 })).unwrap();
    let mut b = Browser {
        active: Some("identity".into()),
        ..Default::default()
    };
    let domain = b.project(&g).unwrap();
    assert_eq!(
        (
            domain.projects.len(),
            domain.modules.len(),
            domain.edges.len()
        ),
        (2, 2, 1)
    );
    assert!(domain.projects.iter().all(|p| p.id != "admin"));
    assert_eq!(domain.modules[1].features.len(), 1);
    b.outside = true;
    let deps = b.project(&g).unwrap();
    assert_eq!((deps.modules.len(), deps.edges.len()), (3, 2));
    assert_eq!(deps.modules[1].features.len(), 1);
    b.extra.insert("b".into());
    assert_eq!(b.project(&g).unwrap().modules[1].features.len(), 2);
    assert_eq!(g.business_domains[0].members[1].chain_ids, ["get"]);
    b.active = None;
    assert!(b.project(&g).is_none());
}
