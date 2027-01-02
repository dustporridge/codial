//! One workspace root, one overview and a flat list of its projects.
use crate::ui::components::{Icon, glyph};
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
                        crate::i18n::t("directory-choose")
                    } else {
                        crate::i18n::t("directory-connecting")
                    }),
            );
        }
        let active = self.layout.workbench_active()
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

        let wb_badge = self.workspace_sync_badge();
        card = card.child(
            div()
                .id("workbench-overview")
                .flex()
                .items_center()
                .h(px(26.))
                .px(px(8.))
                .gap(px(6.))
                .cursor_pointer()
                .when(active, |r| r.bg(Theme::bg_selected()))
                .when(!active, |r| r.hover(|s| s.bg(Theme::bg_hover())))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.enter_workbench();
                    cx.notify();
                }))
                .child(glyph(Icon::Module, Theme::accent_purple()))
                .child(
                    div()
                        .id("workbench-overview-label")
                        .tooltip(tree::tooltip(wb_badge.tooltip()))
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
                        .child(crate::tr!("explorer-workbench")),
                )
                .when_some(wb_badge.label(), |r, label| {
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
                            .tooltip(tree::tooltip(wb_badge.tooltip()))
                            .child(label),
                    )
                }),
        );
        list.child(card)
    }

    pub(super) fn default_project_parent_dir(&self) -> String {
        if let Some(dir) = self
            .workspace
            .as_ref()
            .and_then(|w| w.default_project_dir.as_deref())
            .filter(|s| !s.trim().is_empty())
        {
            return dir.to_owned();
        }
        crate::foundation::default_projects_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub(super) fn open_directory_form(&mut self, mode: DirectoryMode, cx: &mut Context<Self>) {
        if self.directory_busy {
            return;
        }
        self.workspace_menu_open = false;
        self.project_context_menu = None;
        self.directory_mode = Some(mode);
        self.directory_error = None;
        self.directory_discovery = None;
        self.directory_selected.clear();
        let initial_path = if mode == DirectoryMode::Create {
            self.default_project_parent_dir()
        } else {
            String::new()
        };
        self.directory_path
            .update(cx, |c, cx| c.set(initial_path, cx));
        self.directory_name
            .update(cx, |c, cx| c.set(String::new(), cx));
        cx.notify();
    }

    pub(super) fn submit_single_import(&mut self, cx: &mut Context<Self>) {
        if self.directory_busy {
            return;
        }
        let path = self.directory_path.read(cx).text.trim().to_owned();
        let name = self.directory_name.read(cx).text.trim().to_owned();
        if !std::path::Path::new(&path).is_absolute() {
            self.directory_error = Some(crate::i18n::t("directory-missing-path"));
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
            let result = client
                .add_project(&root, &path, Some(&name), None, false)
                .map(|_| ())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::DirectorySubmitted(result));
        });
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
        if mode == DirectoryMode::Workspace && name.is_empty() {
            self.directory_error = Some(crate::i18n::t("directory-missing-workspace-name"));
            return;
        }
        if mode == DirectoryMode::Create && name.is_empty() {
            self.directory_error = Some(crate::i18n::t("directory-missing-name"));
            return;
        }
        if mode != DirectoryMode::Workspace && !std::path::Path::new(&path).is_absolute() {
            self.directory_error = Some(crate::i18n::t("directory-missing-path"));
            return;
        }
        let root = self
            .workspace
            .as_ref()
            .map(|w| w.root.clone())
            .unwrap_or_default();

        if mode == DirectoryMode::Import {
            if let Some(disc) = self.directory_discovery.as_ref() {
                let items: Vec<BatchProjectItem> = disc
                    .candidates
                    .iter()
                    .filter(|c| !c.already_imported && self.directory_selected.contains(&c.path))
                    .map(|c| BatchProjectItem {
                        path: c.path.clone(),
                        name: Some(c.name.clone()),
                    })
                    .collect();
                if items.is_empty() {
                    self.directory_error =
                        Some(crate::i18n::t("directory-discover-select-at-least-one"));
                    return;
                }
                self.directory_busy = true;
                self.directory_error = None;
                let client = self.client.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let result = client
                        .add_projects_batch(&root, &items)
                        .map(|_| ())
                        .map_err(|e| format!("{e:#}"));
                    let _ = tx.send(AsyncMsg::DirectorySubmitted(result));
                });
                return;
            }
            self.directory_busy = true;
            self.directory_error = None;
            let client = self.client.clone();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let result = client
                    .discover_projects(&root, &path)
                    .map_err(|e| format!("{e:#}"));
                let _ = tx.send(AsyncMsg::ProjectsDiscovered(path, result));
            });
            return;
        }

        self.directory_busy = true;
        self.directory_error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = match mode {
                DirectoryMode::Workspace => client.create_workspace(&name),
                DirectoryMode::Create => client.add_project(&root, &name, None, Some(&path), true),
                DirectoryMode::Import => unreachable!(),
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
        let discovery = if mode == DirectoryMode::Import {
            self.directory_discovery.as_ref()
        } else {
            None
        };
        let selected_count = discovery.map_or(0, |d| {
            d.candidates
                .iter()
                .filter(|c| !c.already_imported && self.directory_selected.contains(&c.path))
                .count()
        });
        let preview_path = if mode == DirectoryMode::Create {
            let parent = self.directory_path.read(cx).text.trim().to_owned();
            let leaf = self.directory_name.read(cx).text.trim().to_owned();
            if parent.is_empty() {
                String::new()
            } else if leaf.is_empty() {
                parent
            } else {
                std::path::Path::new(&parent)
                    .join(&leaf)
                    .to_string_lossy()
                    .into_owned()
            }
        } else {
            String::new()
        };
        let (title, submit, hint) = match mode {
            DirectoryMode::Workspace => (
                crate::i18n::t("directory-new-workspace"),
                crate::i18n::t("directory-create-workspace"),
                crate::i18n::t("directory-managed-workspace-help"),
            ),
            DirectoryMode::Import => (
                crate::i18n::t("directory-add"),
                if discovery.is_some() {
                    crate::tr!("directory-discover-import-selected", count = selected_count)
                } else {
                    crate::i18n::t("directory-scan")
                },
                if let Some(d) = discovery {
                    crate::tr!("directory-discover-summary", count = d.candidates.len())
                } else {
                    crate::i18n::t("directory-import-help")
                },
            ),
            DirectoryMode::Create => (
                crate::i18n::t("directory-add"),
                crate::i18n::t("directory-create"),
                if preview_path.is_empty() {
                    crate::i18n::t("directory-create-default-help")
                } else {
                    crate::tr!("directory-create-preview", path = preview_path)
                },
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
        let modal_w = if discovery.is_some() { px(580.) } else { px(448.) };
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
                    s.directory_discovery = None;
                    s.directory_selected.clear();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("directory-form")
                    .w(modal_w)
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
                    .when(!workspace && discovery.is_none(), |d| {
                        d.child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(button(
                                    "import-tab",
                                    crate::i18n::t("directory-import"),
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
                                    crate::i18n::t("directory-new"),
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
                    .when_some(discovery, |d, disc| {
                        let mut list = div()
                            .id("directory-discover-list")
                            .max_h(px(300.))
                            .overflow_y_scroll()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_card())
                            .flex()
                            .flex_col();
                        for (idx, item) in disc.candidates.iter().enumerate() {
                            let path_key = item.path.clone();
                            let checked = !item.already_imported
                                && self.directory_selected.contains(&item.path);
                            let imported = item.already_imported;
                            let is_lib = item.kind == "library";
                            let stacks_label = item.stacks.join(", ");
                            list = list.child(
                                div()
                                    .id(("discover-row", idx))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(10.))
                                    .py(px(6.))
                                    .border_b_1()
                                    .border_color(Theme::border())
                                    .when(!imported, |r| {
                                        r.cursor_pointer()
                                            .hover(|s| s.bg(Theme::bg_hover()))
                                            .on_click(cx.listener(move |s, _, _, cx| {
                                                if s.directory_busy {
                                                    return;
                                                }
                                                if !s.directory_selected.remove(&path_key) {
                                                    s.directory_selected.insert(path_key.clone());
                                                }
                                                s.directory_error = None;
                                                cx.notify();
                                            }))
                                    })
                                    .when(imported, |r| r.opacity(0.55))
                                    .child(glyph(
                                        if checked {
                                            Icon::Checked
                                        } else {
                                            Icon::Circle
                                        },
                                        if checked {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_muted()
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .truncate()
                                                    .child(item.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(Theme::text_muted())
                                                    .truncate()
                                                    .child(item.relative_path.clone()),
                                            ),
                                    )
                                    .when(!stacks_label.is_empty(), |r| {
                                        r.child(
                                            div()
                                                .flex_none()
                                                .px(px(5.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(Theme::bg_hover())
                                                .text_size(px(10.))
                                                .text_color(Theme::text_secondary())
                                                .child(stacks_label),
                                        )
                                    })
                                    .when(is_lib, |r| {
                                        r.child(
                                            div()
                                                .flex_none()
                                                .px(px(5.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(Theme::bg_hover())
                                                .text_size(px(10.))
                                                .text_color(Theme::text_muted())
                                                .child(crate::i18n::t("directory-discover-library")),
                                        )
                                    })
                                    .when(imported, |r| {
                                        r.child(
                                            div()
                                                .flex_none()
                                                .px(px(5.))
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(Theme::bg_hover())
                                                .text_size(px(10.))
                                                .text_color(Theme::text_muted())
                                                .child(crate::i18n::t("directory-discover-imported")),
                                        )
                                    }),
                            );
                        }
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .child(button(
                                            "discover-select-all",
                                            crate::i18n::t("directory-discover-select-all"),
                                            false,
                                            cx,
                                            |s, cx| {
                                                if let Some(d) = s.directory_discovery.as_ref() {
                                                    s.directory_selected = d
                                                        .candidates
                                                        .iter()
                                                        .filter(|c| !c.already_imported)
                                                        .map(|c| c.path.clone())
                                                        .collect();
                                                    s.directory_error = None;
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .child(button(
                                            "discover-select-rec",
                                            crate::i18n::t("directory-discover-select-recommended"),
                                            false,
                                            cx,
                                            |s, cx| {
                                                if let Some(d) = s.directory_discovery.as_ref() {
                                                    s.directory_selected = d
                                                        .candidates
                                                        .iter()
                                                        .filter(|c| {
                                                            c.recommended && !c.already_imported
                                                        })
                                                        .map(|c| c.path.clone())
                                                        .collect();
                                                    s.directory_error = None;
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .child(button(
                                            "discover-clear",
                                            crate::i18n::t("directory-discover-clear"),
                                            false,
                                            cx,
                                            |s, cx| {
                                                s.directory_selected.clear();
                                                cx.notify();
                                            },
                                        )),
                                )
                                .when(!busy, |row| {
                                    row.child(button(
                                        "discover-back",
                                        crate::i18n::t("directory-discover-back"),
                                        false,
                                        cx,
                                        |s, cx| {
                                            s.directory_discovery = None;
                                            s.directory_selected.clear();
                                            s.directory_error = None;
                                            cx.notify();
                                        },
                                    ))
                                }),
                        )
                        .child(list)
                    })
                    .when(discovery.is_none(), |d| {
                        d.when(!workspace, |d| {
                            d.child(if create {
                                crate::i18n::t("directory-parent-location")
                            } else {
                                crate::i18n::t("directory-project-path")
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(field(self.directory_path.clone()))
                                    .child(button(
                                        "browse-directory",
                                        crate::i18n::t("directory-browse"),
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
                            crate::i18n::t("directory-workspace-name")
                        } else if create {
                            crate::i18n::t("directory-folder-name")
                        } else {
                            crate::i18n::t("directory-project-name")
                        })
                        .child(div().flex().child(field(self.directory_name.clone())))
                    })
                    .when_some(self.directory_error.as_ref(), |d, e| {
                        d.child(div().text_color(Theme::accent_red()).child(e.clone()))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .pt(px(4.))
                            .child(
                                div().when(discovery.is_some() && !busy, |d| {
                                    d.child(button(
                                        "directory-import-single",
                                        crate::i18n::t("directory-discover-import-single"),
                                        false,
                                        cx,
                                        |s, cx| s.submit_single_import(cx),
                                    ))
                                }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .when(!busy, |d| {
                                        d.child(button(
                                            "directory-cancel",
                                            crate::i18n::t("directory-cancel"),
                                            false,
                                            cx,
                                            |s, _| {
                                                s.directory_mode = None;
                                                s.directory_discovery = None;
                                                s.directory_selected.clear();
                                            },
                                        ))
                                    })
                                    .child(button(
                                        "directory-submit",
                                        if busy {
                                            crate::i18n::t("directory-busy")
                                        } else {
                                            submit
                                        },
                                        true,
                                        cx,
                                        |s, cx| s.submit_directory(cx),
                                    )),
                            ),
                    ),
            )
    }
}
