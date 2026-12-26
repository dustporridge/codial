use super::*;
use crate::api::types::{ProjectFileContent, ProjectFileEntry};
use gpui::{ClipboardItem, ScrollHandle};

#[cfg(target_os = "macos")]
const MONO_FONT: &str = "Menlo";
#[cfg(target_os = "windows")]
const MONO_FONT: &str = "Consolas";
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
const MONO_FONT: &str = "monospace";

#[derive(Default)]
pub(super) struct CodeViewState {
    /// Projects toggled into source-code directory mode inside the left explorer.
    pub code_mode_projects: HashSet<String>,
    /// Cached directory listings keyed by `(project_id, dir_rel_path)`.
    pub dir_cache: HashMap<(String, String), Vec<ProjectFileEntry>>,
    /// In-flight directory listing requests.
    pub dir_loading: HashSet<(String, String)>,
    /// Directory load errors.
    pub dir_errors: HashMap<(String, String), String>,
    /// Expanded source directories keyed by `"code-dir:{project_id}:{rel_path}"`.
    pub expanded_dirs: HashSet<String>,
    /// Cached file contents keyed by `(project_id, rel_path)`.
    pub file_cache: HashMap<(String, String), ProjectFileContent>,
    /// In-flight file read requests.
    pub file_loading: HashSet<(String, String)>,
    /// File read errors.
    pub file_errors: HashMap<(String, String), String>,
    /// Scroll handles per code tab id.
    pub scroll_handles: HashMap<u64, ScrollHandle>,
    /// Currently active source file `(project_id, rel_path)`.
    pub active_file: Option<(String, String)>,
}

impl CodeViewState {
    pub fn reset_for_workspace(&mut self) {
        self.code_mode_projects.clear();
        self.dir_cache.clear();
        self.dir_loading.clear();
        self.dir_errors.clear();
        self.expanded_dirs.clear();
        self.file_cache.clear();
        self.file_loading.clear();
        self.file_errors.clear();
        self.scroll_handles.clear();
        self.active_file = None;
    }

    pub fn is_code_mode(&self, project_id: &str) -> bool {
        self.code_mode_projects.contains(project_id)
    }
}

pub(super) enum CodeViewMsg {
    DirLoaded {
        generation: u64,
        project_id: String,
        dir: String,
        result: Result<Vec<ProjectFileEntry>, String>,
    },
    FileLoaded {
        generation: u64,
        project_id: String,
        rel_path: String,
        result: Result<ProjectFileContent, String>,
    },
}

/// Crisp vector `</>` icon drawn with `PathBuilder` (14x14).
pub(super) fn code_toggle_icon(color: gpui::Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let cx = bounds.origin.x + bounds.size.width * 0.5;
            let cy = bounds.origin.y + bounds.size.height * 0.5;
            let mut p = PathBuilder::stroke(px(1.3));
            // `<`
            p.move_to(point(cx - px(2.5), cy - px(3.0)));
            p.line_to(point(cx - px(5.5), cy));
            p.line_to(point(cx - px(2.5), cy + px(3.0)));
            // `/`
            p.move_to(point(cx + px(1.0), cy - px(3.8)));
            p.line_to(point(cx - px(1.0), cy + px(3.8)));
            // `>`
            p.move_to(point(cx + px(2.5), cy - px(3.0)));
            p.line_to(point(cx + px(5.5), cy));
            p.line_to(point(cx + px(2.5), cy + px(3.0)));
            if let Ok(shape) = p.build() {
                window.paint_path(shape, color);
            }
        },
    )
    .w(px(14.0))
    .h(px(14.0))
}

impl CodialApp {
    pub(super) fn handle_code_view_msg(&mut self, msg: CodeViewMsg) {
        match msg {
            CodeViewMsg::DirLoaded {
                generation,
                project_id,
                dir,
                result,
            } => {
                if generation != self.generation {
                    return;
                }
                let key = (project_id, dir);
                self.code_view.dir_loading.remove(&key);
                match result {
                    Ok(entries) => {
                        self.code_view.dir_errors.remove(&key);
                        self.code_view.dir_cache.insert(key, entries);
                    }
                    Err(e) => {
                        self.code_view.dir_errors.insert(key, e);
                    }
                }
            }
            CodeViewMsg::FileLoaded {
                generation,
                project_id,
                rel_path,
                result,
            } => {
                if generation != self.generation {
                    return;
                }
                let key = (project_id, rel_path);
                self.code_view.file_loading.remove(&key);
                match result {
                    Ok(file) => {
                        self.code_view.file_errors.remove(&key);
                        self.code_view.file_cache.insert(key, file);
                    }
                    Err(e) => {
                        self.code_view.file_errors.insert(key, e);
                    }
                }
            }
        }
    }

    pub(super) fn toggle_project_code_mode(&mut self, project_id: String) {
        let proj_key = format!("proj:{project_id}");
        if self.code_view.code_mode_projects.contains(&project_id) {
            self.code_view.code_mode_projects.remove(&project_id);
        } else {
            self.code_view.code_mode_projects.insert(project_id.clone());
            self.expanded_nodes.insert(proj_key);
            self.fetch_project_dir_if_needed(&project_id, "", false);
        }
    }

    pub(super) fn fetch_project_dir_if_needed(
        &mut self,
        project_id: &str,
        dir: &str,
        force: bool,
    ) {
        let key = (project_id.to_string(), dir.to_string());
        if !force
            && (self.code_view.dir_cache.contains_key(&key)
                || self.code_view.dir_loading.contains(&key))
        {
            return;
        }
        self.code_view.dir_loading.insert(key.clone());
        self.code_view.dir_errors.remove(&key);
        let client = self.client.clone();
        let tx = self.tx.clone();
        let generation = self.generation;
        let pid = project_id.to_string();
        let dir_s = dir.to_string();
        std::thread::spawn(move || {
            let result = client
                .project_files(&pid, &dir_s)
                .map(|r| r.entries)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::CodeView(CodeViewMsg::DirLoaded {
                generation,
                project_id: pid,
                dir: dir_s,
                result,
            }));
        });
    }

    pub(super) fn open_source_file(&mut self, project_id: String, rel_path: String, pin: bool) {
        let norm_path = rel_path
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_string();
        if norm_path.is_empty() {
            return;
        }
        let title = norm_path
            .rsplit('/')
            .next()
            .unwrap_or(norm_path.as_str())
            .to_string();
        self.code_view.active_file = Some((project_id.clone(), norm_path.clone()));
        if let Some(tab_id) =
            self.layout
                .open_code_tab(project_id.clone(), norm_path.clone(), title, pin)
        {
            self.code_view
                .scroll_handles
                .entry(tab_id)
                .or_insert_with(ScrollHandle::new);
        }
        self.fetch_source_file_if_needed(&project_id, &norm_path, false);
    }

    pub(super) fn fetch_source_file_if_needed(
        &mut self,
        project_id: &str,
        rel_path: &str,
        force: bool,
    ) {
        let key = (project_id.to_string(), rel_path.to_string());
        if !force
            && (self.code_view.file_cache.contains_key(&key)
                || self.code_view.file_loading.contains(&key))
        {
            return;
        }
        self.code_view.file_loading.insert(key.clone());
        self.code_view.file_errors.remove(&key);
        let client = self.client.clone();
        let tx = self.tx.clone();
        let generation = self.generation;
        let pid = project_id.to_string();
        let rp = rel_path.to_string();
        std::thread::spawn(move || {
            let result = client.project_file(&pid, &rp).map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::CodeView(CodeViewMsg::FileLoaded {
                generation,
                project_id: pid,
                rel_path: rp,
                result,
            }));
        });
    }

    /// Render the in-place source file tree under a project root in the left sidebar.
    pub(super) fn render_project_source_tree(
        &self,
        project_id: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut container = div().flex().flex_col();
        self.append_source_dir_rows(&mut container, project_id, "", 1, cx);
        container
    }

    fn append_source_dir_rows(
        &self,
        out: &mut gpui::Div,
        project_id: &str,
        dir: &str,
        depth: usize,
        cx: &mut Context<Self>,
    ) {
        let key = (project_id.to_string(), dir.to_string());
        let indent = 10.0 + (depth.saturating_sub(1) as f32) * 10.0;

        if self.code_view.dir_loading.contains(&key) {
            *out = std::mem::replace(out, div()).child(
                div()
                    .h(px(22.0))
                    .pl(px(indent + 12.0))
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .child(crate::tr!("code-loading-dir")),
            );
            return;
        }

        if let Some(err) = self.code_view.dir_errors.get(&key) {
            let pid = project_id.to_string();
            let dir_s = dir.to_string();
            *out = std::mem::replace(out, div()).child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "code-dir-err:{project_id}:{dir}"
                    ))))
                    .h(px(22.0))
                    .pl(px(indent + 12.0))
                    .pr(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(10.5))
                    .text_color(Theme::accent_red())
                    .cursor_pointer()
                    .tooltip(tree::tooltip(format!("{err}\n{}", crate::tr!("common-retry"))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fetch_project_dir_if_needed(&pid, &dir_s, true);
                        cx.notify();
                    }))
                    .child(crate::tr!("code-dir-retry-hint")),
            );
            return;
        }

        let Some(entries) = self.code_view.dir_cache.get(&key) else {
            return;
        };

        if entries.is_empty() {
            *out = std::mem::replace(out, div()).child(
                div()
                    .h(px(22.0))
                    .pl(px(indent + 12.0))
                    .flex()
                    .items_center()
                    .text_size(px(10.5))
                    .text_color(Theme::text_muted())
                    .child(crate::tr!("code-empty-dir")),
            );
            return;
        }

        for entry in entries {
            if entry.is_dir {
                let dir_key = format!("code-dir:{project_id}:{}", entry.path);
                let is_open = self.code_view.expanded_dirs.contains(&dir_key);
                let pid = project_id.to_string();
                let rel = entry.path.clone();
                let dir_key_click = dir_key.clone();
                let tip = entry.path.clone();

                *out = std::mem::replace(out, div()).child(
                    div()
                        .id(ElementId::Name(SharedString::from(dir_key.clone())))
                        .h(px(23.0))
                        .pl(px(indent))
                        .pr(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .tooltip(tree::tooltip(tip))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.code_view.expanded_dirs.contains(&dir_key_click) {
                                this.code_view.expanded_dirs.remove(&dir_key_click);
                            } else {
                                this.code_view.expanded_dirs.insert(dir_key_click.clone());
                                this.fetch_project_dir_if_needed(&pid, &rel, false);
                            }
                            cx.notify();
                        }))
                        .child(tree::chevron(is_open, Theme::text_muted()))
                        .child(folder_icon(is_open))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(Theme::text_primary())
                                .child(SharedString::from(entry.name.clone())),
                        ),
                );

                if is_open {
                    self.append_source_dir_rows(out, project_id, &entry.path, depth + 1, cx);
                }
            } else {
                let file_id = format!("code-file:{project_id}:{}", entry.path);
                let active = self.code_view.active_file.as_ref().is_some_and(|(p, f)| {
                    p == project_id && f == &entry.path
                });
                let pid = project_id.to_string();
                let rel = entry.path.clone();
                let tip = format!("{}\n单击预览 · 双击固定标签", entry.path);

                *out = std::mem::replace(out, div()).child(
                    div()
                        .id(ElementId::Name(SharedString::from(file_id)))
                        .h(px(23.0))
                        .pl(px(indent + 12.0))
                        .pr(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .cursor_pointer()
                        .when(active, |r| r.bg(Theme::bg_selected()))
                        .when(!active, |r| r.hover(|s| s.bg(Theme::bg_hover())))
                        .tooltip(tree::tooltip(tip))
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            let pin = ev.click_count() >= 2;
                            this.open_source_file(pid.clone(), rel.clone(), pin);
                            cx.notify();
                        }))
                        .child(file_icon(&entry.name))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(if active {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_secondary()
                                })
                                .child(SharedString::from(entry.name.clone())),
                        ),
                );
            }
        }
    }

    /// Render the center-area read-only Code Viewer tab.
    pub(super) fn render_code_tab(
        &self,
        tab_id: u64,
        project_id: &str,
        rel_path: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = (project_id.to_string(), rel_path.to_string());
        let project_name = self
            .tree
            .iter()
            .find(|p| p.project_id == project_id)
            .map(|p| p.project_name.clone())
            .unwrap_or_else(|| project_id.to_string());

        let file = self.code_view.file_cache.get(&key);
        let loading = self.code_view.file_loading.contains(&key);
        let err = self.code_view.file_errors.get(&key);

        let lang_label = file
            .map(|f| f.language.to_ascii_uppercase())
            .unwrap_or_else(|| {
                rel_path
                    .rsplit('.')
                    .next()
                    .unwrap_or("CODE")
                    .to_ascii_uppercase()
            });
        let meta_text = file
            .map(|f| {
                format!(
                    "{} · {}",
                    crate::tr!("code-lines-count", count = f.lines),
                    format_bytes(f.size)
                )
            })
            .unwrap_or_default();

        let copy_path_val = rel_path.to_string();
        let rel_path_for_copy = rel_path.to_string();
        let copy_content_val = file.map(|f| f.content.clone());
        let reload_pid = project_id.to_string();
        let reload_rel = rel_path.to_string();

        let header = div()
            .flex_none()
            .h(px(36.0))
            .px(px(12.0))
            .bg(Theme::bg_stage())
            .border_b_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_none()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(4.0))
                    .bg(Theme::bg_selected())
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::accent_blue())
                    .child(lang_label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(Theme::text_secondary())
                    .child(format!("{project_name} / {rel_path}")),
            )
            .when(!meta_text.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(10.5))
                        .text_color(Theme::text_muted())
                        .child(meta_text),
                )
            })
            .child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "code-copy-path-{tab_id}"
                    ))))
                    .flex_none()
                    .px(px(7.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text_secondary())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_path_val.clone()));
                        this.status_message = crate::tr!("code-copied-path", path = copy_path_val);
                        cx.notify();
                    }))
                    .child(crate::tr!("code-copy-path")),
            )
            .when_some(copy_content_val, |d, content| {
                d.child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "code-copy-src-{tab_id}"
                        ))))
                        .flex_none()
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_secondary())
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(content.clone()));
                            this.status_message = crate::tr!("code-copied-source", path = rel_path_for_copy);
                            cx.notify();
                        }))
                        .child(crate::tr!("code-copy-source")),
                )
            })
            .child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "code-reload-{tab_id}"
                    ))))
                    .flex_none()
                    .px(px(7.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text_secondary())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fetch_source_file_if_needed(&reload_pid, &reload_rel, true);
                        cx.notify();
                    }))
                    .child(format!("↻ {}", crate::tr!("common-refresh"))),
            );

        let body: AnyElement = if loading && file.is_none() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child(crate::tr!("code-loading-file"))
                .into_any_element()
        } else if let Some(msg) = err {
            let pid = project_id.to_string();
            let rp = rel_path.to_string();
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::accent_red())
                        .child(crate::tr!("code-file-load-failed", error = msg)),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "code-retry-{tab_id}"
                        ))))
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(Theme::bg_card())
                        .border_1()
                        .border_color(Theme::border())
                        .text_size(px(11.5))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fetch_source_file_if_needed(&pid, &rp, true);
                            cx.notify();
                        }))
                        .child(crate::tr!("common-retry")),
                )
                .into_any_element()
        } else if let Some(file) = file {
            if file.binary {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(Theme::text_muted())
                    .child(crate::tr!("code-binary-notice", size = format_bytes(file.size)))
                    .into_any_element()
            } else {
                let mut rows = div()
                    .flex()
                    .flex_col()
                    .py(px(8.0))
                    .min_w_full();

                if file.truncated {
                    rows = rows.child(
                        div()
                            .mx(px(12.0))
                            .mb(px(8.0))
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(Theme::accent_amber())
                            .text_size(px(11.0))
                            .text_color(Theme::accent_amber())
                            .child(crate::tr!(
                                "code-truncated-notice",
                                size = format_bytes(file.size)
                            )),
                    );
                }

                let lang = file.language.as_str();
                for (idx, line) in file.content.lines().enumerate() {
                    let line_no = idx + 1;
                    let tokens = highlight_line(line, lang);
                    let mut code_row = div()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .pl(px(12.0))
                        .pr(px(24.0))
                        .font_family(MONO_FONT)
                        .text_size(px(12.5))
                        .line_height(px(19.5));

                    if tokens.is_empty() {
                        code_row = code_row.child(" ");
                    } else {
                        for (text, color) in tokens {
                            code_row = code_row.child(div().text_color(color).child(text));
                        }
                    }

                    rows = rows.child(
                        div()
                            .flex()
                            .items_start()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(48.0))
                                    .pr(px(10.0))
                                    .text_right()
                                    .font_family(MONO_FONT)
                                    .text_size(px(11.5))
                                    .line_height(px(19.5))
                                    .text_color(Theme::text_muted())
                                    .border_r_1()
                                    .border_color(Theme::border())
                                    .child(format!("{line_no}")),
                            )
                            .child(code_row),
                    );
                }

                let mut scroll_box = div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "code-scroll-{tab_id}"
                    ))))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_scroll()
                    .bg(Theme::bg_stage())
                    .child(rows);
                if let Some(handle) = self.code_view.scroll_handles.get(&tab_id) {
                    scroll_box = scroll_box.track_scroll(handle);
                }
                scroll_box.into_any_element()
            }
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child("准备加载源码…")
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(Theme::bg_stage())
            .child(header)
            .child(body)
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

#[derive(Clone, Copy)]
enum FileGlyph {
    Code,
    Config,
    Markup,
    Doc,
    Plain,
}

fn classify_file_icon(name: &str) -> (FileGlyph, gpui::Rgba) {
    let lower = name.to_ascii_lowercase();
    if lower == "dockerfile" || lower.starts_with(".env") || lower.ends_with(".env") {
        return (FileGlyph::Config, Theme::text_muted());
    }
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "rs" => (FileGlyph::Code, Theme::accent_amber()),
        "ts" | "tsx" | "mts" | "cts" => (FileGlyph::Code, Theme::accent_blue()),
        "js" | "jsx" | "mjs" | "cjs" => (FileGlyph::Code, Theme::accent_amber()),
        "vue" => (FileGlyph::Code, Theme::accent_green()),
        "py" | "pyi" => (FileGlyph::Code, Theme::accent_cyan()),
        "java" | "kt" | "kts" => (FileGlyph::Code, Theme::accent_red()),
        "go" => (FileGlyph::Code, Theme::accent_cyan()),
        "c" | "h" | "cc" | "cpp" | "hpp" | "cs" => (FileGlyph::Code, Theme::accent_blue()),
        "sql" | "sh" | "bash" | "ps1" => (FileGlyph::Code, Theme::accent_purple()),
        "json" | "jsonc" | "toml" | "yaml" | "yml" | "properties" | "ini" => {
            (FileGlyph::Config, Theme::accent_purple())
        }
        "html" | "htm" | "xml" | "svg" => (FileGlyph::Markup, Theme::accent_amber()),
        "css" | "scss" | "sass" | "less" => (FileGlyph::Markup, Theme::accent_blue()),
        "md" | "markdown" | "txt" | "rst" => (FileGlyph::Doc, Theme::text_secondary()),
        _ => (FileGlyph::Plain, Theme::text_muted()),
    }
}

/// Crisp 14x14 vector folder icon (JetBrains / Zed New UI style).
fn folder_icon(open: bool) -> impl IntoElement {
    let color = if open {
        Theme::accent_amber()
    } else {
        Theme::text_muted()
    };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = bounds.origin.x;
            let y = bounds.origin.y;
            let mut p = PathBuilder::stroke(px(1.2));
            if open {
                // Folder back + tab
                p.move_to(point(x + px(1.8), y + px(10.8)));
                p.line_to(point(x + px(1.8), y + px(3.2)));
                p.line_to(point(x + px(5.6), y + px(3.2)));
                p.line_to(point(x + px(6.8), y + px(4.6)));
                p.line_to(point(x + px(11.6), y + px(4.6)));
                p.line_to(point(x + px(11.6), y + px(6.2)));
                // Open front flap
                p.move_to(point(x + px(1.8), y + px(10.8)));
                p.line_to(point(x + px(3.3), y + px(6.4)));
                p.line_to(point(x + px(12.6), y + px(6.4)));
                p.line_to(point(x + px(11.1), y + px(10.8)));
                p.line_to(point(x + px(1.8), y + px(10.8)));
            } else {
                p.move_to(point(x + px(1.8), y + px(3.2)));
                p.line_to(point(x + px(5.6), y + px(3.2)));
                p.line_to(point(x + px(6.8), y + px(4.6)));
                p.line_to(point(x + px(12.2), y + px(4.6)));
                p.line_to(point(x + px(12.2), y + px(10.8)));
                p.line_to(point(x + px(1.8), y + px(10.8)));
                p.line_to(point(x + px(1.8), y + px(3.2)));
            }
            if let Ok(shape) = p.build() {
                window.paint_path(shape, color);
            }
        },
    )
    .flex_none()
    .w(px(14.0))
    .h(px(14.0))
}

/// Crisp 14x14 vector file icon (folded page / braces / angle brackets + brand color).
fn file_icon(name: &str) -> impl IntoElement {
    let (glyph, color) = classify_file_icon(name);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = bounds.origin.x;
            let y = bounds.origin.y;
            let mut p = PathBuilder::stroke(px(1.2));
            match glyph {
                FileGlyph::Config => {
                    // Left `{`
                    p.move_to(point(x + px(5.4), y + px(2.6)));
                    p.line_to(point(x + px(4.0), y + px(3.8)));
                    p.line_to(point(x + px(4.0), y + px(6.0)));
                    p.line_to(point(x + px(2.6), y + px(7.0)));
                    p.line_to(point(x + px(4.0), y + px(8.0)));
                    p.line_to(point(x + px(4.0), y + px(10.2)));
                    p.line_to(point(x + px(5.4), y + px(11.4)));
                    // Right `}`
                    p.move_to(point(x + px(8.6), y + px(2.6)));
                    p.line_to(point(x + px(10.0), y + px(3.8)));
                    p.line_to(point(x + px(10.0), y + px(6.0)));
                    p.line_to(point(x + px(11.4), y + px(7.0)));
                    p.line_to(point(x + px(10.0), y + px(8.0)));
                    p.line_to(point(x + px(10.0), y + px(10.2)));
                    p.line_to(point(x + px(8.6), y + px(11.4)));
                }
                FileGlyph::Markup => {
                    // `< >`
                    p.move_to(point(x + px(5.4), y + px(3.8)));
                    p.line_to(point(x + px(2.2), y + px(7.0)));
                    p.line_to(point(x + px(5.4), y + px(10.2)));
                    p.move_to(point(x + px(8.6), y + px(3.8)));
                    p.line_to(point(x + px(11.8), y + px(7.0)));
                    p.line_to(point(x + px(8.6), y + px(10.2)));
                }
                FileGlyph::Code | FileGlyph::Doc | FileGlyph::Plain => {
                    // Folded-corner page outline
                    p.move_to(point(x + px(3.0), y + px(2.0)));
                    p.line_to(point(x + px(8.2), y + px(2.0)));
                    p.line_to(point(x + px(11.2), y + px(5.0)));
                    p.line_to(point(x + px(11.2), y + px(12.0)));
                    p.line_to(point(x + px(3.0), y + px(12.0)));
                    p.line_to(point(x + px(3.0), y + px(2.0)));
                    // Corner fold crease
                    p.move_to(point(x + px(8.0), y + px(2.2)));
                    p.line_to(point(x + px(8.0), y + px(5.2)));
                    p.line_to(point(x + px(11.0), y + px(5.2)));

                    if matches!(glyph, FileGlyph::Code) {
                        // Two short indented code lines
                        p.move_to(point(x + px(4.8), y + px(7.6)));
                        p.line_to(point(x + px(8.6), y + px(7.6)));
                        p.move_to(point(x + px(5.8), y + px(9.8)));
                        p.line_to(point(x + px(9.4), y + px(9.8)));
                    } else if matches!(glyph, FileGlyph::Doc) {
                        // Three clean text lines
                        p.move_to(point(x + px(4.6), y + px(6.8)));
                        p.line_to(point(x + px(9.4), y + px(6.8)));
                        p.move_to(point(x + px(4.6), y + px(8.6)));
                        p.line_to(point(x + px(9.4), y + px(8.6)));
                        p.move_to(point(x + px(4.6), y + px(10.4)));
                        p.line_to(point(x + px(7.6), y + px(10.4)));
                    }
                }
            }
            if let Ok(shape) = p.build() {
                window.paint_path(shape, color);
            }
        },
    )
    .flex_none()
    .w(px(14.0))
    .h(px(14.0))
}

fn is_keyword(word: &str, lang: &str) -> bool {
    match lang {
        "rust" => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "use"
                | "mod"
                | "match"
                | "if"
                | "else"
                | "for"
                | "while"
                | "loop"
                | "return"
                | "async"
                | "await"
                | "const"
                | "static"
                | "type"
                | "where"
                | "move"
                | "ref"
                | "self"
                | "Self"
                | "super"
                | "crate"
                | "true"
                | "false"
                | "in"
                | "as"
        ),
        "python" => matches!(
            word,
            "def" | "class"
                | "import"
                | "from"
                | "as"
                | "return"
                | "if"
                | "elif"
                | "else"
                | "for"
                | "while"
                | "in"
                | "try"
                | "except"
                | "finally"
                | "with"
                | "async"
                | "await"
                | "yield"
                | "lambda"
                | "pass"
                | "break"
                | "continue"
                | "and"
                | "or"
                | "not"
                | "is"
                | "None"
                | "True"
                | "False"
                | "raise"
        ),
        "java" | "kotlin" => matches!(
            word,
            "public" | "private"
                | "protected"
                | "class"
                | "interface"
                | "enum"
                | "record"
                | "extends"
                | "implements"
                | "package"
                | "import"
                | "return"
                | "if"
                | "else"
                | "for"
                | "while"
                | "switch"
                | "case"
                | "new"
                | "static"
                | "final"
                | "void"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "throws"
                | "this"
                | "super"
                | "true"
                | "false"
                | "null"
                | "fun"
                | "val"
                | "var"
        ),
        _ => matches!(
            word,
            "import" | "export"
                | "from"
                | "default"
                | "const"
                | "let"
                | "var"
                | "function"
                | "return"
                | "if"
                | "else"
                | "for"
                | "while"
                | "switch"
                | "case"
                | "break"
                | "continue"
                | "async"
                | "await"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "new"
                | "class"
                | "interface"
                | "type"
                | "extends"
                | "implements"
                | "true"
                | "false"
                | "null"
                | "undefined"
                | "this"
                | "of"
                | "in"
        ),
    }
}

/// Lightweight single-line syntax highlighter using Codial theme tokens.
fn highlight_line(line: &str, lang: &str) -> Vec<(String, gpui::Rgba)> {
    let mut out: Vec<(String, gpui::Rgba)> = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    let push_tok = |out: &mut Vec<(String, gpui::Rgba)>, s: &str, color: gpui::Rgba| {
        if s.is_empty() {
            return;
        }
        if let Some((last_s, last_c)) = out.last_mut()
            && *last_c == color
        {
            last_s.push_str(s);
            return;
        }
        out.push((s.to_string(), color));
    };

    let comment_hash = matches!(lang, "python" | "toml" | "yaml" | "shell" | "powershell");

    while i < len {
        let b = bytes[i];
        // Line comments
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            push_tok(&mut out, &line[i..], Theme::text_muted());
            break;
        }
        if comment_hash && b == b'#' {
            push_tok(&mut out, &line[i..], Theme::text_muted());
            break;
        }
        // HTML / Vue comments
        if b == b'<' && line[i..].starts_with("<!--") {
            push_tok(&mut out, &line[i..], Theme::text_muted());
            break;
        }
        // Strings
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_tok(&mut out, &line[start..i], Theme::accent_green());
            continue;
        }
        // Decorators / annotations (@Service, #[derive])
        if b == b'@' && i + 1 < len && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_') {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            push_tok(&mut out, &line[start..i], Theme::accent_amber());
            continue;
        }
        // Numbers
        if b.is_ascii_digit() {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            push_tok(&mut out, &line[start..i], Theme::accent_amber());
            continue;
        }
        // Identifiers & keywords
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let color = if is_keyword(word, lang) {
                Theme::accent_purple()
            } else if word
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase())
                && word.chars().any(|c| c.is_ascii_lowercase())
            {
                Theme::accent_cyan()
            } else {
                Theme::text_primary()
            };
            push_tok(&mut out, word, color);
            continue;
        }
        // Copy UTF-8 char safely
        let ch = line[i..].chars().next().unwrap();
        let next = i + ch.len_utf8();
        push_tok(&mut out, &line[i..next], Theme::text_secondary());
        i = next;
    }

    out
}
