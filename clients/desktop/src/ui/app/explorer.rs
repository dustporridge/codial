//! One workspace root, one overview and a flat list of its projects.
use super::agent::button;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DirectoryMode {
    Workspace,
    Import,
    Create,
}

impl CodialApp {
    pub(super) fn has_workspace(&self) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|w| !w.root.is_empty() && w.workspace.is_some())
    }

    pub(super) fn can_add_project(&self) -> bool {
        self.has_workspace()
            && self.connected
            && !self.loading
            && self.health.as_ref().is_some_and(|h| !h.read_only)
    }

    pub(super) fn workbench_tree(&self, cx: &mut Context<Self>) -> gpui::Div {
        let list = div().flex_none().flex().flex_col();
        if !self.has_workspace() {
            return list.child(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child(if self.connected {
                        "请在上方选择工作区目录"
                    } else {
                        "等待连接本机服务端…"
                    }),
            );
        }
        let expanded = !self.expanded_nodes.contains("workbench:closed");
        let active = self.layout.workbench_active()
            && self.domains.active.is_none()
            && matches!(
                self.inspector_selection(),
                specs::inspector::Selection::Workspace
            );
        let mut card = div()
            .mx(px(6.))
            .mt(px(4.))
            .mb(px(6.))
            .py(px(2.))
            .rounded(px(6.))
            .bg(Theme::bg_card())
            .border_1()
            .border_color(if active {
                Theme::accent_blue()
            } else {
                Theme::border()
            })
            .flex()
            .flex_col()
            .overflow_hidden();

        let (wb_pending, wb_tip) = self.workspace_sync_badge();
        card = card.child(
            div()
                .flex()
                .items_center()
                .h(px(26.))
                .px(px(6.))
                .gap(px(4.))
                .when(active, |r| r.bg(Theme::bg_selected()))
                .when(!active, |r| r.hover(|s| s.bg(Theme::bg_hover())))
                .child(
                    div()
                        .id("workbench-toggle")
                        .w(px(16.))
                        .h(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.toggle_expand("workbench:closed".into());
                            cx.notify();
                        }))
                        .child(tree::chevron(expanded, Theme::accent_blue())),
                )
                .child(tree::icon("◈", Theme::accent_purple()))
                .child(
                    div()
                        .id("workbench-overview")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if active {
                            Theme::accent_blue()
                        } else {
                            Theme::text_primary()
                        })
                        .cursor_pointer()
                        .child("项目工作台")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.enter_workbench_domain(None);
                            cx.notify();
                        })),
                )
                .when(wb_pending > 0, |r| {
                    r.child(
                        div()
                            .id("workbench-pending-badge")
                            .flex_none()
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(99.))
                            .bg(Theme::accent_amber())
                            .text_size(px(9.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::primary_fg())
                            .tooltip(tree::tooltip(wb_tip.clone()))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.start_full_plan(cx);
                                cx.notify();
                            }))
                            .child(format!("{wb_pending}")),
                    )
                })
                .child(
                    div()
                        .id("workbench-detail")
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(3.))
                        .text_color(Theme::accent_blue())
                        .text_size(px(10.5))
                        .hover(|s| s.bg(Theme::bg_selected()))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child("详情")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.enter_workbench_domain(None);
                            cx.notify();
                        })),
                ),
        );
        if expanded {
            for d in self
                .facts
                .workbench
                .iter()
                .flat_map(|g| &g.business_domains)
            {
                let did = d.id.clone();
                let dom_open_key = format!("wb-dom-open:{did}");
                let dom_open = self.expanded_nodes.contains(&dom_open_key);
                let has_members = !d.members.is_empty();
                let selected =
                    self.domains.active.as_ref() == Some(&did) && self.layout.workbench_active();
                let toggle_key = dom_open_key.clone();
                let did_click = did.clone();
                card = card.child(
                    div()
                        .id(SharedString::from(format!("wb-dom:{did}")))
                        .flex()
                        .items_center()
                        .h(px(23.))
                        .pl(px(12.))
                        .pr(px(8.))
                        .gap(px(4.))
                        .text_size(px(11.5))
                        .cursor_pointer()
                        .tooltip(tree::tooltip(d.name.clone()))
                        .when(selected, |r| r.bg(Theme::bg_selected()))
                        .when(!selected, |r| r.hover(|s| s.bg(Theme::bg_hover())))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.enter_workbench_domain(Some(did_click.clone()));
                            cx.notify();
                        }))
                        .child(if has_members {
                            div()
                                .id(SharedString::from(format!("wb-dom-toggle:{did}")))
                                .w(px(14.))
                                .h(px(18.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.toggle_expand(toggle_key.clone());
                                    cx.notify();
                                }))
                                .child(tree::chevron(dom_open, Theme::text_muted()))
                                .into_any_element()
                        } else {
                            div().w(px(14.)).flex_none().into_any_element()
                        })
                        .child(tree::icon("◇", Theme::accent_purple()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(if selected {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_primary()
                                })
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
                if dom_open {
                    for mem in &d.members {
                        let mid = mem.module_id.clone();
                        let project = mem.project_id.clone();
                        let domain = d.id.clone();
                        let chosen = self.board.member_highlighted(&domain, &project, &mid);
                        let mname = self
                            .facts
                            .domains
                            .domains
                            .iter()
                            .find(|m| m.id == mem.module_id && m.project_id == mem.project_id)
                            .map(|m| m.name.clone())
                            .unwrap_or_else(|| mem.module_id.clone());
                        let tag = if mem.role == "support" {
                            "支撑"
                        } else {
                            "核心"
                        };
                        let tip = format!("{mname} ({} · {tag})", mem.project_id);
                        card = card.child(
                            div()
                                .id(SharedString::from(format!(
                                    "wb-dom-mem:{domain}:{project}:{mid}"
                                )))
                                .flex()
                                .items_center()
                                .h(px(22.))
                                .pl(px(30.))
                                .pr(px(8.))
                                .gap(px(4.))
                                .text_size(px(11.))
                                .cursor_pointer()
                                .tooltip(tree::tooltip(tip))
                                .when(chosen, |r| r.bg(Theme::bg_selected()))
                                .when(!chosen, |r| r.hover(|s| s.bg(Theme::bg_hover())))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if s.domains.active.as_deref() != Some(domain.as_str())
                                        || !s.layout.workbench_active()
                                    {
                                        s.enter_workbench_domain(Some(domain.clone()));
                                    }
                                    s.board.toggle_member(&domain, &project, &mid);
                                    cx.notify();
                                }))
                                .child(tree::icon("◆", Theme::accent_blue()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(if chosen {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_secondary()
                                        })
                                        .child(mname),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(9.5))
                                        .text_color(Theme::text_muted())
                                        .child(format!("{}·{tag}", mem.project_id)),
                                ),
                        );
                    }
                }
            }
        }
        list.child(card)
    }

    pub(super) fn open_directory_form(&mut self, mode: DirectoryMode, cx: &mut Context<Self>) {
        if self.directory_busy {
            return;
        }
        self.workspace_menu_open = false;
        self.project_context_menu = None;
        self.directory_mode = Some(mode);
        self.directory_error = None;
        self.directory_path
            .update(cx, |c, cx| c.set(String::new(), cx));
        self.directory_name
            .update(cx, |c, cx| c.set(String::new(), cx));
        cx.notify();
    }

    pub(super) fn submit_directory(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.directory_mode else {
            return;
        };
        if self.directory_busy {
            return;
        }
        let path = self.directory_path.read(cx).text.trim().to_owned();
        let name = self.directory_name.read(cx).text.trim().to_owned();
        if mode == DirectoryMode::Create && name.is_empty() {
            self.directory_error = Some("请输入工程目录名".into());
            return;
        }
        if mode != DirectoryMode::Create && !std::path::Path::new(&path).is_absolute() {
            self.directory_error = Some("请选择目录或输入完整的绝对路径".into());
            return;
        }
        let root = self
            .workspace
            .as_ref()
            .map(|w| w.root.clone())
            .unwrap_or_default();
        self.directory_busy = true;
        self.directory_error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = match mode {
                DirectoryMode::Workspace => client.open_workspace(&path, &name),
                DirectoryMode::Create => client.add_project(&root, &name, None, true),
                DirectoryMode::Import => client.add_project(&root, &path, Some(&name), false),
            }
            .map(|_| ())
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::DirectorySubmitted(result));
        });
    }

    pub(super) fn render_directory_form(
        &self,
        mode: DirectoryMode,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self.directory_busy;
        let (title, submit, hint) = match mode {
            DirectoryMode::Workspace => (
                "新建或打开工作区",
                "打开工作区",
                "所选目录即工作区根目录。已有工作区会直接打开，新目录将自动创建。".to_owned(),
            ),
            DirectoryMode::Import => (
                "添加工程",
                "导入并扫描",
                "引用已有目录，不移动源文件。导入后自动加入项目工作台。".to_owned(),
            ),
            DirectoryMode::Create => (
                "添加工程",
                "创建工程",
                format!(
                    "在 {} 下创建空工程目录，添加源码后即可扫描。",
                    self.workspace
                        .as_ref()
                        .map(|w| w.root.as_str())
                        .unwrap_or_default()
                ),
            ),
        };
        let workspace = mode == DirectoryMode::Workspace;
        let create = mode == DirectoryMode::Create;
        let field = |editor: gpui::Entity<Composer>| {
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(4.))
                .border_1()
                .border_color(Theme::border())
                .bg(Theme::bg_card())
                .child(editor)
        };
        div()
            .id("directory-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .on_click(cx.listener(|s, _, _, cx| {
                if !s.directory_busy {
                    s.directory_mode = None;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("directory-form")
                    .w(px(448.))
                    .p(px(18.))
                    .rounded(px(9.))
                    .bg(Theme::bg_popover())
                    .border_1()
                    .border_color(Theme::border_strong())
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .text_size(px(12.))
                    .text_color(Theme::text_primary())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(!workspace, |d| {
                        d.child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(button(
                                    "import-tab",
                                    "导入工程",
                                    !create,
                                    cx,
                                    |s, cx| {
                                        if s.directory_mode != Some(DirectoryMode::Import) {
                                            s.open_directory_form(DirectoryMode::Import, cx);
                                        }
                                    },
                                ))
                                .child(button(
                                    "create-tab",
                                    "新建工程",
                                    create,
                                    cx,
                                    |s, cx| {
                                        if s.directory_mode != Some(DirectoryMode::Create) {
                                            s.open_directory_form(DirectoryMode::Create, cx);
                                        }
                                    },
                                )),
                        )
                    })
                    .child(div().text_color(Theme::text_muted()).child(hint))
                    .when(!create, |d| {
                        d.child(if workspace {
                            "工作区根目录"
                        } else {
                            "工程目录"
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(field(self.directory_path.clone()))
                                .child(button(
                                    "browse-directory",
                                    "浏览…",
                                    false,
                                    cx,
                                    |s, _| {
                                        if !s.directory_busy {
                                            s.trigger_pick_directory();
                                        }
                                    },
                                )),
                        )
                    })
                    .child(if workspace {
                        "工作区名称（新建时可选）"
                    } else if create {
                        "工程目录名"
                    } else {
                        "工程名称（可选）"
                    })
                    .child(div().flex().child(field(self.directory_name.clone())))
                    .when_some(self.directory_error.as_ref(), |d, e| {
                        d.child(div().text_color(Theme::accent_red()).child(e.clone()))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .pt(px(4.))
                            .when(!busy, |d| {
                                d.child(button("directory-cancel", "取消", false, cx, |s, _| {
                                    s.directory_mode = None
                                }))
                            })
                            .child(button(
                                "directory-submit",
                                if busy { "处理中…" } else { submit },
                                true,
                                cx,
                                |s, cx| s.submit_directory(cx),
                            )),
                    ),
            )
    }
}
