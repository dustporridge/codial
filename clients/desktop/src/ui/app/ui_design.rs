#![allow(dead_code)]
use super::*;
use crate::api::types::{UiDesignDetail, UiDesignPin, UiDesignSummary};
use gpui::StyledImage;

pub(super) const UI_LANE_W: f32 = 340.0;
pub(super) const UI_CARD_W: f32 = 296.0;
pub(super) const UI_CARD_H: f32 = 104.0;
pub(super) const UI_CARD_GAP: f32 = 14.0;

pub(super) enum ComponentShotEntry {
    Loading,
    Ready {
        image_path: std::path::PathBuf,
        url: String,
        framework: String,
    },
    Error(String),
}

pub(super) enum UiDesignMsg {
    ListLoaded(Result<Vec<UiDesignSummary>, String>),
    DetailLoaded(String, Result<UiDesignDetail, String>),
    Mutated(Result<UiDesignDetail, String>),
    Deleted(String, Result<(), String>),
    PinMutated(String, Result<UiDesignPin, String>),
    PinDeleted(String, Result<(), String>),
    ComponentPreviewReady(Result<serde_json::Value, String>),
    ComponentShotReady(String, Result<serde_json::Value, String>),
}

pub(super) struct UiDesignState {
    pub(super) show_lane: bool,
    pub(super) designs: Vec<UiDesignSummary>,
    pub(super) selected_id: Option<String>,
    pub(super) detail: Option<UiDesignDetail>,
    pub(super) creating: bool,
    pub(super) busy: bool,
    pub(super) preview_busy: bool,
    pub(super) preview_notice: Option<String>,
    pub(super) error: Option<String>,
    pub(super) mobile_preview: bool,
    pub(super) module_preview_open: bool,
    pub(super) props_editor_open: bool,
    pub(super) props_error: Option<String>,
    pub(super) shots: HashMap<String, ComponentShotEntry>,
    pub(super) props_input: gpui::Entity<Composer>,

    // Draft / edit fields
    pub(super) draft_kind: String,
    pub(super) draft_source: String,
    pub(super) draft_project_id: Option<String>,
    pub(super) draft_unit_id: Option<String>,
    pub(super) draft_unit_name: Option<String>,

    pub(super) title_input: gpui::Entity<Composer>,
    pub(super) url_input: gpui::Entity<Composer>,
    pub(super) pin_input: gpui::Entity<Composer>,
    pub(super) unit_filter: gpui::Entity<Composer>,
}

impl UiDesignState {
    pub(super) fn new(cx: &mut Context<CodialApp>) -> Self {
        let title_input = cx.new(|cx| Composer::field(String::new(), "页面或组件名称（如：订单列表页）…", 30.0, cx));
        let url_input = cx.new(|cx| Composer::field(String::new(), "可选：墨刀 / Figma / 蓝湖分享链接…", 30.0, cx));
        let pin_input = cx.new(|cx| Composer::field(String::new(), "添加一条 UI 修改批注…", 30.0, cx));
        let unit_filter = cx.new(|cx| Composer::field(String::new(), "筛选页面或组件…", 28.0, cx));
        let props_input = cx.new(|cx| {
            Composer::field(
                "{}".to_string(),
                "输入自定义 Props JSON，例如 {\"rows\": [{\"id\": 1, \"name\": \"任务A\"}]}",
                72.0,
                cx,
            )
        });
        Self {
            show_lane: true,
            designs: Vec::new(),
            selected_id: None,
            detail: None,
            creating: false,
            busy: false,
            preview_busy: false,
            preview_notice: None,
            error: None,
            mobile_preview: false,
            module_preview_open: true,
            props_editor_open: false,
            props_error: None,
            shots: HashMap::new(),
            props_input,
            draft_kind: "page".to_string(),
            draft_source: "prototype".to_string(),
            draft_project_id: None,
            draft_unit_id: None,
            draft_unit_name: None,
            title_input,
            url_input,
            pin_input,
            unit_filter,
        }
    }

    pub(super) fn reset_for_workspace(&mut self, cx: &mut Context<CodialApp>) {
        self.designs.clear();
        self.selected_id = None;
        self.detail = None;
        self.creating = false;
        self.busy = false;
        self.preview_busy = false;
        self.preview_notice = None;
        self.error = None;
        self.props_error = None;
        self.shots.clear();
        self.draft_project_id = None;
        self.draft_unit_id = None;
        self.draft_unit_name = None;
        self.title_input.update(cx, |c, cx| c.set(String::new(), cx));
        self.url_input.update(cx, |c, cx| c.set(String::new(), cx));
        self.pin_input.update(cx, |c, cx| c.set(String::new(), cx));
        self.unit_filter.update(cx, |c, cx| c.set(String::new(), cx));
    }

    pub(super) fn is_inspector_active(&self) -> bool {
        self.creating || self.selected_id.is_some()
    }
}

pub(super) fn source_label(src: &str) -> &'static str {
    match src {
        "external_link" => "外链",
        "image" => "截图",
        _ => "原型",
    }
}

pub(super) fn status_label(status: &str) -> &'static str {
    match status {
        "approved" => "已定稿",
        "synced" => "已同步",
        _ => "草稿",
    }
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        // Avoid `cmd /C start` which truncates `&` query separators in URLs.
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

pub(super) fn shot_cache_key(project_id: &str, file: &str, mobile: bool) -> String {
    format!("{project_id}:{file}:{}", if mobile { "m" } else { "d" })
}

pub(super) fn is_previewable_frontend_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    lower.ends_with(".vue") || lower.ends_with(".tsx") || lower.ends_with(".jsx")
}

impl CodialApp {
    pub(super) fn clear_ui_design_selection(&mut self) {
        self.ui_design.selected_id = None;
        self.ui_design.creating = false;
        self.ui_design.error = None;
    }

    pub(super) fn refresh_ui_designs(&mut self) {
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client.ui_designs().map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::ListLoaded(res)));
        });
    }

    pub(super) fn select_ui_design(&mut self, id: String, cx: &mut Context<Self>) {
        self.ui_design.creating = false;
        self.ui_design.selected_id = Some(id.clone());
        self.ui_design.error = None;
        self.board.clear_focus();
        self.inspected = None;
        self.selected_feature = None;
        if let Some(summary) = self.ui_design.designs.iter().find(|d| d.id == id).cloned() {
            self.ui_design.draft_kind = summary.kind.clone();
            self.ui_design.draft_source = summary.source_type.clone();
            self.ui_design.draft_project_id = summary.project_id.clone();
            self.ui_design.draft_unit_id = summary.target_unit_id.clone();
            self.ui_design.draft_unit_name = summary.target_unit_name.clone();
            let ext = summary.external_url.clone().unwrap_or_default();
            self.ui_design.url_input.update(cx, |c, cx| c.set(ext, cx));
        }
        self.layout.show_inspector();
        self.sidebar_collapsed = false;
        self.fetch_ui_design_detail(id);
    }

    pub(super) fn fetch_ui_design_detail(&mut self, id: String) {
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client.ui_design_detail(&id).map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::DetailLoaded(id, res)));
        });
    }

    pub(super) fn begin_create_ui_design(&mut self, cx: &mut Context<Self>) {
        self.ui_design.creating = true;
        self.ui_design.selected_id = None;
        self.ui_design.detail = None;
        self.ui_design.error = None;
        self.ui_design.draft_kind = "page".to_string();
        self.ui_design.draft_source = "prototype".to_string();
        // Default bind to first frontend-like project, otherwise first project
        let default_proj = self
            .tree
            .iter()
            .find(|p| {
                let lower = p.project_name.to_ascii_lowercase();
                lower.contains("front") || lower.contains("web") || lower.contains("ui") || lower.contains("client")
            })
            .or_else(|| self.tree.first())
            .map(|p| p.project_id.clone());
        self.ui_design.draft_project_id = default_proj;
        self.ui_design.draft_unit_id = None;
        self.ui_design.draft_unit_name = None;
        self.ui_design.title_input.update(cx, |c, cx| c.set(String::new(), cx));
        self.ui_design.url_input.update(cx, |c, cx| c.set(String::new(), cx));
        self.ui_design.unit_filter.update(cx, |c, cx| c.set(String::new(), cx));
        self.board.clear_focus();
        self.inspected = None;
        self.layout.show_inspector();
        self.sidebar_collapsed = false;
    }

    fn submit_create_ui_design(&mut self, cx: &mut Context<Self>) {
        let title = self.ui_design.title_input.read(cx).text.trim().to_string();
        if title.is_empty() {
            self.ui_design.error = Some("请输入页面或组件名称".to_string());
            return;
        }
        let external_url = self.ui_design.url_input.read(cx).text.trim().to_string();
        let body = serde_json::json!({
            "title": title,
            "kind": self.ui_design.draft_kind,
            "sourceType": self.ui_design.draft_source,
            "projectId": self.ui_design.draft_project_id,
            "targetUnitId": self.ui_design.draft_unit_id,
            "targetUnitName": self.ui_design.draft_unit_name,
            "externalUrl": (!external_url.is_empty()).then_some(external_url),
        });
        self.ui_design.busy = true;
        self.ui_design.error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client.create_ui_design(&body).map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::Mutated(res)));
        });
    }

    fn patch_ui_design(&mut self, id: String, body: serde_json::Value) {
        self.ui_design.busy = true;
        self.ui_design.error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .update_ui_design(&id, &body)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::Mutated(res)));
        });
    }

    fn delete_selected_ui_design(&mut self, id: String) {
        self.ui_design.busy = true;
        self.ui_design.error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .delete_ui_design(&id)
                .map(|_| ())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::Deleted(id, res)));
        });
    }

    fn submit_ui_pin(&mut self, design_id: String, cx: &mut Context<Self>) {
        let comment = self.ui_design.pin_input.read(cx).text.trim().to_string();
        if comment.is_empty() {
            return;
        }
        self.ui_design.pin_input.update(cx, |c, cx| c.set(String::new(), cx));
        let rev = self
            .ui_design
            .detail
            .as_ref()
            .map(|d| d.design.current_revision)
            .unwrap_or(0);
        let body = serde_json::json!({
            "revision": rev,
            "x": 50.0,
            "y": 50.0,
            "comment": comment,
        });
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .add_ui_pin(&design_id, &body)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::PinMutated(design_id, res)));
        });
    }

    fn toggle_ui_pin_resolved(&mut self, design_id: String, pin_id: String, next_resolved: bool) {
        let body = serde_json::json!({ "resolved": next_resolved });
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .update_ui_pin(&design_id, &pin_id, &body)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::PinMutated(design_id, res)));
        });
    }

    fn remove_ui_pin(&mut self, design_id: String, pin_id: String) {
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .delete_ui_pin(&design_id, &pin_id)
                .map(|_| ())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::PinDeleted(design_id, res)));
        });
    }

    fn launch_agent_for_ui_design(&mut self, design: &UiDesignSummary, cx: &mut Context<Self>) {
        let binding = match (design.project_id.as_deref(), design.target_unit_name.as_deref()) {
            (Some(p), Some(u)) => format!("工程 `{p}` 的组件/页面 `{u}`（unitId: `{}`）", design.target_unit_id.as_deref().unwrap_or("")),
            (Some(p), None) => format!("工程 `{p}`"),
            _ => "当前工作区".to_string(),
        };
        let pins_hint = if design.open_pin_count > 0 {
            format!("当前有 {} 条未解决画布批注，请先调用 `codial_ui_get(designId: \"{}\")` 读取现有原型和批注后再迭代。", design.open_pin_count, design.id)
        } else {
            format!("请先调用 `codial_ui_get(designId: \"{}\")` 查看当前设计上下文。", design.id)
        };
        let prompt = format!(
            "请为 UI 设计「{}」（designId: `{}`，绑定{}）生成或迭代可交互 HTML/CSS 原型。\n{}\n完成后调用 `codial_ui_save_revision(designId: \"{}\", html: \"...\", note: \"...\")` 保存新版本供我预览验收。",
            design.title, design.id, binding, pins_hint, design.id
        );
        self.composer.update(cx, |c, cx| c.set(prompt, cx));
        self.layout.show_agent();
        self.sidebar_collapsed = false;
        self.init_agent();
    }

    pub(super) fn handle_ui_design_msg(&mut self, msg: UiDesignMsg, cx: &mut Context<Self>) {
        match msg {
            UiDesignMsg::ListLoaded(Ok(list)) => {
                self.ui_design.designs = list;
                if let Some(sel) = self.ui_design.selected_id.clone() {
                    if !self.ui_design.designs.iter().any(|d| d.id == sel) {
                        self.ui_design.selected_id = None;
                        self.ui_design.detail = None;
                    }
                }
            }
            UiDesignMsg::ListLoaded(Err(e)) => {
                self.ui_design.error = Some(e);
            }
            UiDesignMsg::DetailLoaded(id, Ok(detail)) => {
                if self.ui_design.selected_id.as_deref() == Some(id.as_str()) {
                    let ext = detail.design.external_url.clone().unwrap_or_default();
                    self.ui_design.url_input.update(cx, |c, cx| c.set(ext, cx));
                    self.ui_design.detail = Some(detail);
                }
            }
            UiDesignMsg::DetailLoaded(_, Err(e)) => {
                self.ui_design.error = Some(e);
            }
            UiDesignMsg::Mutated(Ok(detail)) => {
                self.ui_design.busy = false;
                self.ui_design.creating = false;
                self.ui_design.error = None;
                let id = detail.design.id.clone();
                if let Some(slot) = self.ui_design.designs.iter_mut().find(|d| d.id == id) {
                    *slot = detail.design.clone();
                } else {
                    self.ui_design.designs.insert(0, detail.design.clone());
                }
                self.ui_design.selected_id = Some(id);
                let ext = detail.design.external_url.clone().unwrap_or_default();
                self.ui_design.url_input.update(cx, |c, cx| c.set(ext, cx));
                self.ui_design.detail = Some(detail);
            }
            UiDesignMsg::Mutated(Err(e)) => {
                self.ui_design.busy = false;
                self.ui_design.error = Some(e);
            }
            UiDesignMsg::Deleted(id, Ok(())) => {
                self.ui_design.busy = false;
                self.ui_design.designs.retain(|d| d.id != id);
                if self.ui_design.selected_id.as_deref() == Some(id.as_str()) {
                    self.ui_design.selected_id = None;
                    self.ui_design.detail = None;
                }
            }
            UiDesignMsg::Deleted(_, Err(e)) => {
                self.ui_design.busy = false;
                self.ui_design.error = Some(e);
            }
            UiDesignMsg::PinMutated(design_id, Ok(_))
            | UiDesignMsg::PinDeleted(design_id, Ok(())) => {
                self.refresh_ui_designs();
                if self.ui_design.selected_id.as_deref() == Some(design_id.as_str()) {
                    self.fetch_ui_design_detail(design_id);
                }
            }
            UiDesignMsg::PinMutated(_, Err(e)) | UiDesignMsg::PinDeleted(_, Err(e)) => {
                self.ui_design.error = Some(e);
            }
            UiDesignMsg::ComponentPreviewReady(Ok(val)) => {
                self.ui_design.preview_busy = false;
                self.ui_design.error = None;
                if let Some(url) = val["url"].as_str() {
                    let fw = val["framework"].as_str().unwrap_or("vite");
                    let port = val["port"].as_u64().unwrap_or(0);
                    self.ui_design.preview_notice =
                        Some(format!("单组件沙箱已就绪 ({fw} · :{port})"));
                    open_in_browser(url);
                }
            }
            UiDesignMsg::ComponentPreviewReady(Err(e)) => {
                self.ui_design.preview_busy = false;
                self.ui_design.preview_notice = None;
                self.ui_design.error = Some(e);
            }
            UiDesignMsg::ComponentShotReady(key, Ok(val)) => {
                if let Some(img_path) = val["imagePath"].as_str() {
                    let url = val["url"].as_str().unwrap_or_default().to_string();
                    let framework = val["framework"].as_str().unwrap_or("vite").to_string();
                    self.ui_design.shots.insert(
                        key,
                        ComponentShotEntry::Ready {
                            image_path: std::path::PathBuf::from(img_path),
                            url,
                            framework,
                        },
                    );
                } else {
                    self.ui_design.shots.insert(
                        key,
                        ComponentShotEntry::Error("服务端未返回有效预览图路径".to_string()),
                    );
                }
            }
            UiDesignMsg::ComponentShotReady(key, Err(e)) => {
                self.ui_design.shots.insert(key, ComponentShotEntry::Error(e));
            }
        }
    }

    pub(super) fn request_component_screenshot(
        &mut self,
        project_id: String,
        file: String,
        mobile: bool,
        refresh: bool,
    ) {
        let key = shot_cache_key(&project_id, &file, mobile);
        if !refresh && matches!(self.ui_design.shots.get(&key), Some(ComponentShotEntry::Loading | ComponentShotEntry::Ready { .. })) {
            return;
        }
        self.ui_design.shots.insert(key.clone(), ComponentShotEntry::Loading);
        let (width, height) = if mobile { (390, 640) } else { (960, 600) };
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .screenshot_component(&project_id, &file, width, height, refresh)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::ComponentShotReady(key, res)));
        });
    }

    pub(super) fn maybe_autoload_unit_preview(&mut self, unit_id: &str) {
        let base_id = unit_id.split('#').next().unwrap_or(unit_id);
        let Some((pid, file)) = self
            .facts
            .units
            .iter()
            .find(|u| u.id == base_id)
            .filter(|u| is_previewable_frontend_file(&u.file))
            .map(|u| (u.project_id.clone(), u.file.clone()))
        else {
            return;
        };
        let mobile = self.ui_design.mobile_preview;
        self.request_component_screenshot(pid, file, mobile, false);
    }

    pub(super) fn trigger_component_preview(&mut self, project_id: String, file: String) {
        if self.ui_design.preview_busy {
            return;
        }
        self.ui_design.preview_busy = true;
        self.ui_design.error = None;
        self.ui_design.preview_notice = Some("正在启动虚拟 Vite 单组件沙箱…".to_string());
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .preview_component(&project_id, &file)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::ComponentPreviewReady(res)));
        });
    }

    pub(super) fn launch_agent_for_component_design(
        &mut self,
        project_id: &str,
        unit_id: &str,
        unit_name: &str,
        file: &str,
        cx: &mut Context<Self>,
    ) {
        let prompt = format!(
            "请查看工程 `{project_id}` 中的前端组件 `{unit_name}`（文件：`{file}`，unitId：`{unit_id}`），结合我的要求进行 UI 设计或改版。修改完成后我将在单组件沙箱中实时预览效果："
        );
        self.composer.update(cx, |c, cx| c.set(prompt, cx));
        self.layout.show_agent();
        self.sidebar_collapsed = false;
        self.init_agent();
    }

    pub(super) fn render_component_preview_bar(
        &self,
        unit_id: &str,
        detail: Option<&crate::api::types::UnitDetail>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let unit = detail
            .and_then(|d| d.unit.as_ref())
            .or_else(|| self.facts.units.iter().find(|u| u.id == unit_id))?;
        if !is_previewable_frontend_file(&unit.file) {
            return None;
        }
        let pid = unit.project_id.clone();
        let file = unit.file.clone();
        let mobile = self.ui_design.mobile_preview;
        let key = shot_cache_key(&pid, &file, mobile);
        let shot = self.ui_design.shots.get(&key);

        let pid_refresh = pid.clone();
        let file_refresh = file.clone();
        let pid_props = pid.clone();
        let file_props = file.clone();
        let pid_vp = pid.clone();
        let file_vp = file.clone();
        let pid_ext = pid.clone();
        let file_ext = file.clone();
        let pid_agent = pid.clone();
        let uid_agent = unit.id.clone();
        let uname_agent = unit.display_name().to_string();
        let file_agent = file.clone();

        let preview_stage: AnyElement = match shot {
            Some(ComponentShotEntry::Ready { image_path, .. }) => div()
                .w_full()
                .h(px(210.))
                .rounded(px(6.))
                .overflow_hidden()
                .border_1()
                .border_color(Theme::border())
                .bg(gpui::rgb(0xffffff))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    gpui::img(image_path.clone())
                        .w_full()
                        .h_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .into_any_element(),
            Some(ComponentShotEntry::Loading) => div()
                .w_full()
                .h(px(140.))
                .rounded(px(6.))
                .border_1()
                .border_color(Theme::border())
                .bg(Theme::bg_card())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .text_color(Theme::text_muted())
                .child("正在虚拟 Vite 沙箱中渲染组件预览…")
                .into_any_element(),
            Some(ComponentShotEntry::Error(err)) => div()
                .w_full()
                .p(px(10.))
                .rounded(px(6.))
                .border_1()
                .border_color(Theme::accent_red())
                .bg(Theme::bg_card())
                .text_size(px(11.))
                .text_color(Theme::accent_red())
                .child(format!("预览渲染失败：{err}"))
                .into_any_element(),
            None => {
                let p_load = pid.clone();
                let f_load = file.clone();
                div()
                    .id("unit-inline-preview-trigger")
                    .w_full()
                    .h(px(110.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_card())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.5))
                    .text_color(Theme::accent_blue())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.request_component_screenshot(p_load.clone(), f_load.clone(), mobile, false);
                        cx.notify();
                    }))
                    .child("▶ 点击在当前面板内渲染组件预览")
                    .into_any_element()
            }
        };

        Some(
            div()
                .mx(px(12.))
                .mt(px(8.))
                .p(px(10.))
                .rounded(px(7.))
                .border_1()
                .border_color(Theme::border())
                .bg(Theme::bg_app())
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child("✦ 组件预览"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .id("unit-preview-props-toggle")
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(if self.ui_design.props_editor_open {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::border()
                                        })
                                        .cursor_pointer()
                                        .text_size(px(10.5))
                                        .text_color(if self.ui_design.props_editor_open {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_secondary()
                                        })
                                        .hover(|s| s.bg(Theme::bg_hover()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.ui_design.props_editor_open ^= true;
                                            this.ui_design.props_error = None;
                                            cx.notify();
                                        }))
                                        .child("⚙ Props"),
                                )
                                .child(
                                    div()
                                        .id("unit-preview-vp-toggle")
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(Theme::border())
                                        .cursor_pointer()
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_secondary())
                                        .hover(|s| s.bg(Theme::bg_hover()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.ui_design.mobile_preview ^= true;
                                            let next_m = this.ui_design.mobile_preview;
                                            this.request_component_screenshot(
                                                pid_vp.clone(),
                                                file_vp.clone(),
                                                next_m,
                                                false,
                                            );
                                            cx.notify();
                                        }))
                                        .child(if mobile { "Mobile" } else { "Desktop" }),
                                )
                                .child(
                                    div()
                                        .id("unit-preview-refresh-btn")
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(Theme::border())
                                        .cursor_pointer()
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_secondary())
                                        .hover(|s| s.bg(Theme::bg_hover()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let m = this.ui_design.mobile_preview;
                                            this.request_component_screenshot(
                                                pid_refresh.clone(),
                                                file_refresh.clone(),
                                                m,
                                                true,
                                            );
                                            cx.notify();
                                        }))
                                        .child("↻ 刷新"),
                                ),
                        ),
                )
                .child(preview_stage)
                .when(self.ui_design.props_editor_open, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .p(px(8.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_card())
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_secondary())
                                    .child("自定义 Props (JSON，保存后将覆盖自动推断的默认值)"),
                            )
                            .child(
                                div()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_app())
                                    .px(px(6.))
                                    .child(self.ui_design.props_input.clone()),
                            )
                            .when_some(self.ui_design.props_error.clone(), |box_el, err| {
                                box_el.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(Theme::accent_red())
                                        .child(err),
                                )
                            })
                            .child(
                                div()
                                    .id("unit-preview-save-props")
                                    .px(px(8.))
                                    .py(px(4.))
                                    .rounded(px(4.))
                                    .bg(Theme::bg_selected())
                                    .text_color(Theme::accent_blue())
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .flex()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let raw = this.ui_design.props_input.read(cx).text.trim().to_string();
                                        let parsed: Result<serde_json::Value, _> = if raw.is_empty() {
                                            Ok(serde_json::json!({}))
                                        } else {
                                            serde_json::from_str(&raw)
                                        };
                                        match parsed {
                                            Ok(val) if val.is_object() => {
                                                this.ui_design.props_error = None;
                                                let client = this.client.clone();
                                                let pid_c = pid_props.clone();
                                                let file_c = file_props.clone();
                                                let m = this.ui_design.mobile_preview;
                                                let tx = this.tx.clone();
                                                let key = shot_cache_key(&pid_c, &file_c, m);
                                                this.ui_design
                                                    .shots
                                                    .insert(key.clone(), ComponentShotEntry::Loading);
                                                let (w, h) = if m { (390, 640) } else { (960, 600) };
                                                std::thread::spawn(move || {
                                                    let res = client
                                                        .save_component_props(&pid_c, &file_c, &val)
                                                        .and_then(|_| {
                                                            client.screenshot_component(
                                                                &pid_c, &file_c, w, h, true,
                                                            )
                                                        })
                                                        .map_err(|e| format!("{e:#}"));
                                                    let _ = tx.send(AsyncMsg::UiDesign(
                                                        UiDesignMsg::ComponentShotReady(key, res),
                                                    ));
                                                });
                                            }
                                            Ok(_) => {
                                                this.ui_design.props_error =
                                                    Some("Props 必须是 JSON 对象（例如 {\"rows\": []}）".to_string());
                                            }
                                            Err(e) => {
                                                this.ui_design.props_error =
                                                    Some(format!("JSON 格式错误：{e}"));
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child("保存 Props 并重新渲染"),
                            ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .id("unit-component-agent-design-btn")
                                .flex_1()
                                .px(px(8.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .bg(Theme::accent_blue())
                                .text_color(gpui::rgb(0xffffff))
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .flex()
                                .justify_center()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.launch_agent_for_component_design(
                                        &pid_agent,
                                        &uid_agent,
                                        &uname_agent,
                                        &file_agent,
                                        cx,
                                    );
                                    cx.notify();
                                }))
                                .child("✦ Agent 设计 / 改版"),
                        )
                        .child(
                            div()
                                .id("unit-component-preview-btn")
                                .px(px(8.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .border_1()
                                .border_color(Theme::border())
                                .bg(Theme::bg_card())
                                .text_color(Theme::text_secondary())
                                .text_size(px(11.))
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.trigger_component_preview(pid_ext.clone(), file_ext.clone());
                                    cx.notify();
                                }))
                                .child("交互调试 ↗"),
                        ),
                ),
        )
    }

    pub(super) fn render_module_component_previews(
        &self,
        module: &crate::api::types::BusinessModule,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let mut unit_ids = HashSet::new();
        for cref in &module.chain_ids {
            if let Some(fc) = self
                .facts
                .functional_chains
                .iter()
                .find(|f| f.id == cref.chain_id && f.project_id == module.project_id)
            {
                unit_ids.insert(fc.anchor_unit_id.as_str());
                for uid in &fc.unit_ids {
                    unit_ids.insert(uid.as_str());
                }
            }
        }
        let mut components: Vec<&crate::api::types::CodeUnit> = self
            .facts
            .units
            .iter()
            .filter(|u| {
                u.project_id == module.project_id
                    && unit_ids.contains(u.id.as_str())
                    && is_previewable_frontend_file(&u.file)
            })
            .collect();
        components.sort_by(|a, b| a.display_name().cmp(b.display_name()));
        components.dedup_by(|a, b| a.id == b.id);
        if components.is_empty() {
            return None;
        }

        let open = self.ui_design.module_preview_open;
        let count = components.len();
        let batch_items: Vec<(String, String)> = components
            .iter()
            .take(6)
            .map(|u| (u.project_id.clone(), u.file.clone()))
            .collect();

        let mut list = div()
            .id(SharedString::from(format!("mod-comp-previews-{}", module.id)))
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_h(px(340.))
            .overflow_y_scroll();

        for u in components {
            let pid = u.project_id.clone();
            let file = u.file.clone();
            let uid = u.id.clone();
            let uname = u.display_name().to_string();
            let key = shot_cache_key(&pid, &file, false);
            let shot = self.ui_design.shots.get(&key);

            let pid_load = pid.clone();
            let file_load = file.clone();
            let pid_ref = pid.clone();
            let file_ref = file.clone();
            let uid_open = uid.clone();
            let uname_open = uname.clone();

            let thumb: AnyElement = match shot {
                Some(ComponentShotEntry::Ready { image_path, .. }) => div()
                    .w_full()
                    .h(px(120.))
                    .rounded(px(5.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(Theme::border())
                    .bg(gpui::rgb(0xffffff))
                    .child(
                        gpui::img(image_path.clone())
                            .w_full()
                            .h_full()
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .into_any_element(),
                Some(ComponentShotEntry::Loading) => div()
                    .w_full()
                    .h(px(64.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_card())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(Theme::text_muted())
                    .child("正在渲染预览…")
                    .into_any_element(),
                Some(ComponentShotEntry::Error(err)) => div()
                    .w_full()
                    .p(px(6.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(Theme::accent_red())
                    .text_size(px(10.5))
                    .text_color(Theme::accent_red())
                    .child(err.clone())
                    .into_any_element(),
                None => div()
                    .id(SharedString::from(format!("mod-comp-render-{uid}")))
                    .w_full()
                    .h(px(54.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_card())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(Theme::accent_blue())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.request_component_screenshot(
                            pid_load.clone(),
                            file_load.clone(),
                            false,
                            false,
                        );
                        cx.notify();
                    }))
                    .child("▶ 点击加载组件预览")
                    .into_any_element(),
            };

            list = list.child(
                div()
                    .p(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_app())
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(SharedString::from(format!("mod-comp-jump-{uid}")))
                                    .flex_1()
                                    .truncate()
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .hover(|s| s.text_color(Theme::accent_blue()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_node(uid_open.clone(), uname_open.clone());
                                        cx.notify();
                                    }))
                                    .child(uname),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("mod-comp-ref-{uid}")))
                                    .px(px(5.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.request_component_screenshot(
                                            pid_ref.clone(),
                                            file_ref.clone(),
                                            false,
                                            true,
                                        );
                                        cx.notify();
                                    }))
                                    .child("↻"),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(Theme::text_muted())
                            .child(file),
                    )
                    .child(thumb),
            );
        }

        Some(
            div()
                .flex_none()
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(Theme::border())
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("mod-comp-preview-toggle")
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ui_design.module_preview_open ^= true;
                                    cx.notify();
                                }))
                                .child(if open { "▾" } else { "▸" })
                                .child(format!("✦ 组件预览 ({count})")),
                        )
                        .when(open, |d| {
                            d.child(
                                div()
                                    .id("mod-comp-render-all")
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .bg(Theme::bg_selected())
                                    .text_color(Theme::accent_blue())
                                    .text_size(px(10.5))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        for (p, f) in &batch_items {
                                            this.request_component_screenshot(
                                                p.clone(),
                                                f.clone(),
                                                false,
                                                false,
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child("全部预览"),
                            )
                        }),
                )
                .when(open, |d| d.child(list)),
        )
    }

    fn candidate_units_for_project(&self, project_id: &str, filter: &str) -> Vec<(String, String, String)> {
        let q = filter.trim().to_ascii_lowercase();
        let mut items: Vec<(u8, String, String, String)> = self
            .facts
            .units
            .iter()
            .filter(|u| u.project_id == project_id)
            .filter_map(|u| {
                let name = u.display_name().to_string();
                let file = u.file.clone();
                if !q.is_empty()
                    && !name.to_ascii_lowercase().contains(&q)
                    && !file.to_ascii_lowercase().contains(&q)
                {
                    return None;
                }
                let lower_file = file.to_ascii_lowercase();
                let lower_kind = u.kind.to_ascii_lowercase();
                let priority = if lower_file.ends_with(".vue")
                    || lower_file.ends_with(".tsx")
                    || lower_file.ends_with(".jsx")
                    || lower_kind.contains("page")
                    || lower_kind.contains("component")
                    || lower_kind.contains("view")
                {
                    0
                } else {
                    1
                };
                Some((priority, u.id.clone(), name, file))
            })
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
        items
            .into_iter()
            .take(40)
            .map(|(_, id, name, file)| (id, name, file))
            .collect()
    }

    pub(super) fn render_ui_design_inspector(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.ui_design.creating {
            return self.render_ui_design_create_form(cx);
        }
        let Some(sel_id) = self.ui_design.selected_id.as_deref() else {
            return div().into_any_element();
        };
        let summary = self
            .ui_design
            .detail
            .as_ref()
            .filter(|d| d.design.id == sel_id)
            .map(|d| d.design.clone())
            .or_else(|| self.ui_design.designs.iter().find(|d| d.id == sel_id).cloned());
        let Some(design) = summary else {
            return specs::hint("正在加载 UI 设计详情…").p(px(12.)).into_any_element();
        };

        let detail = self
            .ui_design
            .detail
            .as_ref()
            .filter(|d| d.design.id == sel_id);
        let id = design.id.clone();
        let preview_url = self.client.ui_preview_url(&id);
        let design_for_agent = design.clone();
        let id_for_del = id.clone();
        let id_for_url = id.clone();
        let id_for_pin = id.clone();

        let status_chip = |value: &'static str, label: &'static str| {
            let active = design.status == value;
            let did = id.clone();
            div()
                .id(SharedString::from(format!("ui-status-{value}")))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(4.))
                .cursor_pointer()
                .text_size(px(11.))
                .when(active, |d| {
                    d.bg(Theme::bg_selected())
                        .text_color(Theme::accent_blue())
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.border_1()
                        .border_color(Theme::border())
                        .text_color(Theme::text_secondary())
                        .hover(|s| s.bg(Theme::bg_hover()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.patch_ui_design(did.clone(), serde_json::json!({ "status": value }));
                    cx.notify();
                }))
                .child(label)
        };

        let mut project_chips = div().flex().flex_wrap().gap(px(6.));
        {
            let did = id.clone();
            let active = design.project_id.is_none();
            project_chips = project_chips.child(
                div()
                    .id("ui-bind-proj-none")
                    .px(px(7.))
                    .py(px(3.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .when(active, |d| d.bg(Theme::bg_selected()).text_color(Theme::accent_blue()))
                    .when(!active, |d| {
                        d.border_1()
                            .border_color(Theme::border())
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.patch_ui_design(
                            did.clone(),
                            serde_json::json!({
                                "projectId": serde_json::Value::Null,
                                "targetUnitId": serde_json::Value::Null,
                                "targetUnitName": serde_json::Value::Null,
                            }),
                        );
                        cx.notify();
                    }))
                    .child("未绑定"),
            );
        }
        for p in &self.tree {
            let pid = p.project_id.clone();
            let pname = p.project_name.clone();
            let active = design.project_id.as_deref() == Some(pid.as_str());
            let did = id.clone();
            project_chips = project_chips.child(
                div()
                    .id(SharedString::from(format!("ui-bind-proj-{pid}")))
                    .px(px(7.))
                    .py(px(3.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .when(active, |d| {
                        d.bg(Theme::bg_selected())
                            .text_color(Theme::accent_blue())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.border_1()
                            .border_color(Theme::border())
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.patch_ui_design(
                            did.clone(),
                            serde_json::json!({
                                "projectId": pid,
                                "targetUnitId": serde_json::Value::Null,
                                "targetUnitName": serde_json::Value::Null,
                            }),
                        );
                        cx.notify();
                    }))
                    .child(pname),
            );
        }

        let unit_picker = if let Some(pid) = design.project_id.as_deref() {
            let filter_text = self.ui_design.unit_filter.read(cx).text.clone();
            let units = self.candidate_units_for_project(pid, &filter_text);
            let mut list = div()
                .id("ui-unit-picker-list")
                .flex()
                .flex_col()
                .gap(px(3.))
                .max_h(px(140.))
                .overflow_y_scroll();
            if units.is_empty() {
                list = list.child(
                    div()
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("该工程暂无可选页面/组件（可先扫描工程）"),
                );
            } else {
                for (uid, uname, ufile) in units {
                    let active = design.target_unit_id.as_deref() == Some(uid.as_str());
                    let did = id.clone();
                    let u_id = uid.clone();
                    let u_name = uname.clone();
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("ui-bind-unit-{uid}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .px(px(7.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .when(active, |d| {
                                d.bg(Theme::bg_selected())
                                    .text_color(Theme::accent_blue())
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!active, |d| {
                                d.text_color(Theme::text_primary())
                                    .hover(|s| s.bg(Theme::bg_hover()))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.patch_ui_design(
                                    did.clone(),
                                    serde_json::json!({
                                        "targetUnitId": u_id,
                                        "targetUnitName": u_name,
                                    }),
                                );
                                cx.notify();
                            }))
                            .child(div().truncate().child(uname))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(Theme::text_muted())
                                    .truncate()
                                    .max_w(px(120.))
                                    .child(ufile),
                            ),
                    );
                }
            }
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(Theme::text_secondary())
                            .child(format!(
                                "绑定页面 / 组件：{}",
                                design.target_unit_name.as_deref().unwrap_or("（未指定）")
                            )),
                    )
                    .child(
                        div()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_app())
                            .px(px(6.))
                            .child(self.ui_design.unit_filter.clone()),
                    )
                    .child(list),
            )
        } else {
            None
        };

        let mut pins_box = div().flex().flex_col().gap(px(6.));
        if let Some(d) = detail {
            if d.pins.is_empty() {
                pins_box = pins_box.child(
                    div()
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无批注，可在下方直接输入或打开交互预览页点击画面打点。"),
                );
            } else {
                for (idx, pin) in d.pins.iter().enumerate() {
                    let did = id.clone();
                    let pid = pin.id.clone();
                    let next_res = !pin.resolved;
                    let did2 = id.clone();
                    let pid2 = pin.id.clone();
                    pins_box = pins_box.child(
                        div()
                            .p(px(8.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_app())
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .child(format!("#{} · v{}", idx + 1, pin.revision))
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("ui-pin-res-{}", pin.id)))
                                                    .cursor_pointer()
                                                    .text_color(if pin.resolved {
                                                        Theme::accent_green()
                                                    } else {
                                                        Theme::accent_blue()
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.toggle_ui_pin_resolved(did.clone(), pid.clone(), next_res);
                                                        cx.notify();
                                                    }))
                                                    .child(if pin.resolved { "已解决" } else { "标记解决" }),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("ui-pin-del-{}", pin.id)))
                                                    .cursor_pointer()
                                                    .text_color(Theme::text_muted())
                                                    .hover(|s| s.text_color(Theme::accent_red()))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.remove_ui_pin(did2.clone(), pid2.clone());
                                                        cx.notify();
                                                    }))
                                                    .child("删除"),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(if pin.resolved {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .child(pin.comment.clone()),
                            ),
                    );
                }
            }
        }

        let mut rev_box = div().flex().flex_col().gap(px(4.));
        if let Some(d) = detail {
            if d.revisions.is_empty() {
                rev_box = rev_box.child(
                    div()
                        .text_size(px(11.))
                        .text_color(Theme::text_muted())
                        .child("暂无版本，点击上方「用 Agent 设计」即可生成 v1 原型。"),
                );
            } else {
                for rev in d.revisions.iter().take(6) {
                    let rev_url = format!("{preview_url}?version={}", rev.version);
                    rev_box = rev_box.child(
                        div()
                            .id(SharedString::from(format!("ui-rev-{}", rev.version)))
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Theme::border())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(move |_, _, _| open_in_browser(&rev_url))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_primary())
                                    .child(format!(
                                        "v{} · {}",
                                        rev.version,
                                        if rev.note.is_empty() {
                                            rev.created_by.as_str()
                                        } else {
                                            rev.note.as_str()
                                        }
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::accent_blue())
                                    .child("预览 ↗"),
                            ),
                    );
                }
            }
        }

        let preview_url_click = preview_url.clone();
        div()
            .id(SharedString::from(format!("ui-design-inspector-{}", design.id)))
            .size_full()
            .overflow_y_scroll()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .bg(Theme::bg_panel())
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(design.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(Theme::text_muted())
                                    .child(format!(
                                        "{} · {} · v{}",
                                        design.id,
                                        source_label(&design.source_type),
                                        design.current_revision
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("ui-design-delete-btn")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(Theme::text_muted())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::accent_red()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_selected_ui_design(id_for_del.clone());
                                cx.notify();
                            }))
                            .child("删除"),
                    ),
            )
            .when_some(self.ui_design.error.clone(), |d, err| {
                d.child(
                    div()
                        .p(px(8.))
                        .rounded(px(5.))
                        .bg(Theme::bg_app())
                        .border_1()
                        .border_color(Theme::accent_red())
                        .text_size(px(11.))
                        .text_color(Theme::accent_red())
                        .child(err),
                )
            })
            // Primary actions
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("ui-open-preview")
                            .flex_1()
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(6.))
                            .bg(Theme::accent_blue())
                            .text_color(gpui::rgb(0xffffff))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .flex()
                            .justify_center()
                            .on_click(move |_, _, _| open_in_browser(&preview_url_click))
                            .child("打开交互预览 ↗"),
                    )
                    .child(
                        div()
                            .id("ui-ask-agent")
                            .flex_1()
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_card())
                            .text_color(Theme::text_primary())
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .flex()
                            .justify_center()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.launch_agent_for_ui_design(&design_for_agent, cx);
                                cx.notify();
                            }))
                            .child("✦ 用 Agent 设计"),
                    ),
            )
            // Status row
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(Theme::text_secondary())
                            .child("状态"),
                    )
                    .child(status_chip("draft", "草稿"))
                    .child(status_chip("approved", "已定稿"))
                    .child(status_chip("synced", "已同步")),
            )
            // Binding section
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("绑定工程与页面/组件"),
                    )
                    .child(project_chips)
                    .when_some(unit_picker, |d, picker| d.child(picker)),
            )
            // External link (墨刀 / Figma)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("外部设计链接（墨刀 / Figma / 蓝湖）"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_app())
                                    .px(px(6.))
                                    .child(self.ui_design.url_input.clone()),
                            )
                            .child(
                                div()
                                    .id("ui-save-ext-url")
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(Theme::border())
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_primary())
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let url = this.ui_design.url_input.read(cx).text.trim().to_string();
                                        let body = if url.is_empty() {
                                            serde_json::json!({ "externalUrl": serde_json::Value::Null })
                                        } else {
                                            serde_json::json!({ "externalUrl": url, "sourceType": "external_link" })
                                        };
                                        this.patch_ui_design(id_for_url.clone(), body);
                                        cx.notify();
                                    }))
                                    .child("保存"),
                            ),
                    ),
            )
            // Revisions
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("版本历史"),
                    )
                    .child(rev_box),
            )
            // Pins
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(format!("修改批注 ({})", design.total_pin_count)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_app())
                                    .px(px(6.))
                                    .child(self.ui_design.pin_input.clone()),
                            )
                            .child(
                                div()
                                    .id("ui-add-pin-btn")
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .bg(Theme::bg_selected())
                                    .text_color(Theme::accent_blue())
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.submit_ui_pin(id_for_pin.clone(), cx);
                                        cx.notify();
                                    }))
                                    .child("添加"),
                            ),
                    )
                    .child(pins_box),
            )
            .into_any_element()
    }

    fn render_ui_design_create_form(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let kind_btn = |value: &'static str, label: &'static str| {
            let active = self.ui_design.draft_kind == value;
            div()
                .id(SharedString::from(format!("ui-new-kind-{value}")))
                .px(px(9.))
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .text_size(px(11.5))
                .when(active, |d| {
                    d.bg(Theme::bg_selected())
                        .text_color(Theme::accent_blue())
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.border_1()
                        .border_color(Theme::border())
                        .text_color(Theme::text_secondary())
                        .hover(|s| s.bg(Theme::bg_hover()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui_design.draft_kind = value.to_string();
                    cx.notify();
                }))
                .child(label)
        };

        let source_btn = |value: &'static str, label: &'static str| {
            let active = self.ui_design.draft_source == value;
            div()
                .id(SharedString::from(format!("ui-new-src-{value}")))
                .px(px(9.))
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .text_size(px(11.5))
                .when(active, |d| {
                    d.bg(Theme::bg_selected())
                        .text_color(Theme::accent_blue())
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.border_1()
                        .border_color(Theme::border())
                        .text_color(Theme::text_secondary())
                        .hover(|s| s.bg(Theme::bg_hover()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui_design.draft_source = value.to_string();
                    cx.notify();
                }))
                .child(label)
        };

        let mut proj_row = div().flex().flex_wrap().gap(px(6.));
        for p in &self.tree {
            let pid = p.project_id.clone();
            let pname = p.project_name.clone();
            let active = self.ui_design.draft_project_id.as_deref() == Some(pid.as_str());
            proj_row = proj_row.child(
                div()
                    .id(SharedString::from(format!("ui-new-proj-{pid}")))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .when(active, |d| {
                        d.bg(Theme::bg_selected())
                            .text_color(Theme::accent_blue())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.border_1()
                            .border_color(Theme::border())
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui_design.draft_project_id = Some(pid.clone());
                        this.ui_design.draft_unit_id = None;
                        this.ui_design.draft_unit_name = None;
                        cx.notify();
                    }))
                    .child(pname),
            );
        }

        let unit_picker = if let Some(pid) = self.ui_design.draft_project_id.as_deref() {
            let filter_text = self.ui_design.unit_filter.read(cx).text.clone();
            let units = self.candidate_units_for_project(pid, &filter_text);
            let mut list = div()
                .id("ui-new-unit-list")
                .flex()
                .flex_col()
                .gap(px(3.))
                .max_h(px(150.))
                .overflow_y_scroll();
            for (uid, uname, ufile) in units {
                let active = self.ui_design.draft_unit_id.as_deref() == Some(uid.as_str());
                let u_id = uid.clone();
                let u_name = uname.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("ui-new-unit-{uid}")))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(7.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .when(active, |d| {
                            d.bg(Theme::bg_selected())
                                .text_color(Theme::accent_blue())
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!active, |d| {
                            d.text_color(Theme::text_primary())
                                .hover(|s| s.bg(Theme::bg_hover()))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.ui_design.draft_unit_id.as_deref() == Some(u_id.as_str()) {
                                this.ui_design.draft_unit_id = None;
                                this.ui_design.draft_unit_name = None;
                            } else {
                                this.ui_design.draft_unit_id = Some(u_id.clone());
                                this.ui_design.draft_unit_name = Some(u_name.clone());
                                if this.ui_design.title_input.read(cx).text.trim().is_empty() {
                                    let auto_title = u_name.clone();
                                    this.ui_design.title_input.update(cx, |c, cx| c.set(auto_title, cx));
                                }
                            }
                            cx.notify();
                        }))
                        .child(div().truncate().child(uname))
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(Theme::text_muted())
                                .truncate()
                                .max_w(px(110.))
                                .child(ufile),
                        ),
                );
            }
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(Theme::text_secondary())
                            .child(format!(
                                "可选：绑定具体页面/组件 {}",
                                self.ui_design
                                    .draft_unit_name
                                    .as_deref()
                                    .map(|s| format!("（已选：{s}）"))
                                    .unwrap_or_default()
                            )),
                    )
                    .child(
                        div()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_app())
                            .px(px(6.))
                            .child(self.ui_design.unit_filter.clone()),
                    )
                    .child(list),
            )
        } else {
            None
        };

        div()
            .id("ui-design-create-form")
            .size_full()
            .overflow_y_scroll()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .bg(Theme::bg_panel())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("✦ 新建 UI 设计"),
                    )
                    .child(
                        div()
                            .id("ui-new-cancel")
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .hover(|s| s.text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ui_design.creating = false;
                                this.ui_design.error = None;
                                cx.notify();
                            }))
                            .child("取消"),
                    ),
            )
            .when_some(self.ui_design.error.clone(), |d, err| {
                d.child(
                    div()
                        .p(px(8.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(Theme::accent_red())
                        .text_size(px(11.))
                        .text_color(Theme::accent_red())
                        .child(err),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child("名称"))
                    .child(
                        div()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_app())
                            .px(px(6.))
                            .child(self.ui_design.title_input.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child("类型"))
                    .child(kind_btn("page", "页面"))
                    .child(kind_btn("component", "组件")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child("来源"))
                    .child(source_btn("prototype", "AI 原型"))
                    .child(source_btn("external_link", "墨刀/Figma 外链"))
                    .child(source_btn("image", "截图")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child("外部设计链接（可选）"))
                    .child(
                        div()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_app())
                            .px(px(6.))
                            .child(self.ui_design.url_input.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child("绑定工程"))
                    .child(proj_row),
            )
            .when_some(unit_picker, |d, picker| d.child(picker))
            .child(
                div()
                    .id("ui-new-submit")
                    .mt(px(4.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(Theme::accent_blue())
                    .text_color(gpui::rgb(0xffffff))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .flex()
                    .justify_center()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.submit_create_ui_design(cx);
                        cx.notify();
                    }))
                    .child(if self.ui_design.busy { "创建中…" } else { "创建并加入 UI 泳道" }),
            )
            .into_any_element()
    }
}
