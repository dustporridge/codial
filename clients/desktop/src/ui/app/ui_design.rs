#![allow(dead_code)]
use crate::ui::components::{Icon, glyph, icon, labeled};
use super::*;
use crate::api::types::{
    UiApiMockRule, UiComponentPreset, UiDesignDetail, UiDesignPin, UiDesignSummary,
    UiProjectMockConfig, UiSnapshot, UiSnapshotItem,
};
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

pub(super) enum LiveSandboxEntry {
    Loading,
    Ready { url: String, framework: String },
    Error(String),
}

#[derive(Debug, Clone)]
pub(super) struct ApiCallRecord {
    pub(super) method: String,
    pub(super) url: String,
    pub(super) status: u16,
    pub(super) mocked: bool,
    pub(super) ms: u64,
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
    ComponentLiveReady(String, Result<serde_json::Value, String>),
    ComponentPropsLoaded(String, Result<serde_json::Value, String>),
    WebViewEvent(String),
    PresetsLoaded(String, Result<Vec<UiComponentPreset>, String>),
    PresetSaved(Result<UiComponentPreset, String>),
    PresetDeleted(String, Result<(), String>),
    ProjectMockLoaded(Result<UiProjectMockConfig, String>),
    SnapshotsLoaded(Result<Vec<UiSnapshot>, String>),
    SnapshotSaved(Result<UiSnapshot, String>, bool),
    SnapshotDeleted(String, Result<(), String>),
}

#[derive(Debug, Clone)]
pub(super) struct DesignModeState {
    pub(super) project_ids: Vec<String>,
    pub(super) project_id: String,
    pub(super) project_name: String,
    pub(super) selected_module_id: Option<String>,
    pub(super) selected_unit_id: Option<String>,
    pub(super) prev_left_collapsed: bool,
    pub(super) prev_sidebar_width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StageResizeEdge {
    Left,
    Right,
    Bottom,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct StageResizeDrag {
    pub(super) edge: StageResizeEdge,
    pub(super) start_x: f32,
    pub(super) start_y: f32,
    pub(super) init_w: f32,
    pub(super) init_h: f32,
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
    pub(super) props_loaded_for: Option<String>,
    pub(super) lightbox: Option<(String, String, String)>,
    pub(super) design_mode: Option<DesignModeState>,
    pub(super) bottom_expanded_projects: HashSet<String>,
    pub(super) preview_zoom: f32,
    pub(super) shots: HashMap<String, ComponentShotEntry>,
    pub(super) live_urls: HashMap<String, LiveSandboxEntry>,
    pub(super) live_rev: u64,
    pub(super) webview: std::rc::Rc<std::cell::RefCell<crate::ui::webview::DesignWebView>>,
    pub(super) ipc_wired: bool,
    pub(super) viewport_preset: &'static str,
    pub(super) more_menu_open: bool,
    pub(super) edits_menu_open: bool,
    pub(super) reset_confirm_open: bool,
    pub(super) hover_highlight: bool,
    pub(super) stage_custom_width: Option<f32>,
    pub(super) stage_custom_height: Option<f32>,
    pub(super) stage_resizing: Option<StageResizeDrag>,
    pub(super) stage_last_size: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    pub(super) stage_outer_size: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    pub(super) stage_outer_bounds:
        std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub(super) dropdown_bounds:
        std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub(super) working_items: Vec<UiSnapshotItem>,
    pub(super) snapshots: Vec<UiSnapshot>,
    pub(super) snapshot_drawer_open: bool,
    pub(super) scenario_drawer_open: bool,
    pub(super) presets: Vec<UiComponentPreset>,
    pub(super) presets_loaded_for: Option<String>,
    pub(super) active_preset_id: Option<String>,
    pub(super) project_mock: Option<UiProjectMockConfig>,
    pub(super) api_calls: Vec<ApiCallRecord>,
    pub(super) props_input: gpui::Entity<Composer>,
    pub(super) preset_name_input: gpui::Entity<Composer>,
    pub(super) route_params_input: gpui::Entity<Composer>,
    pub(super) api_mocks_input: gpui::Entity<Composer>,
    pub(super) snapshot_title_input: gpui::Entity<Composer>,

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
        let title_input = cx.new(|cx| Composer::localized_field(String::new(), "uidesign-name-hint", 30.0, cx));
        let url_input = cx.new(|cx| Composer::localized_field(String::new(), "uidesign-link-hint", 30.0, cx));
        let pin_input = cx.new(|cx| Composer::localized_field(String::new(), "uidesign-pin-hint", 30.0, cx));
        let unit_filter = cx.new(|cx| Composer::localized_field(String::new(), "uidesign-filter-hint", 28.0, cx));
        let props_input = cx.new(|cx| {
            Composer::localized_field(
                "{}".to_string(),
                "uidesign-props-hint",
                64.0,
                cx,
            )
        });
        let preset_name_input =
            cx.new(|cx| Composer::localized_field(String::new(), "uidesign-scene-hint", 28.0, cx));
        let route_params_input = cx.new(|cx| {
            Composer::localized_field(
                "{}".to_string(),
                "uidesign-route-hint",
                32.0,
                cx,
            )
        });
        let api_mocks_input = cx.new(|cx| {
            Composer::localized_field(
                "[]".to_string(),
                "uidesign-api-hint",
                56.0,
                cx,
            )
        });
        let snapshot_title_input =
            cx.new(|cx| Composer::localized_field(String::new(), "uidesign-snapshot-hint", 28.0, cx));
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
            props_loaded_for: None,
            lightbox: None,
            design_mode: None,
            bottom_expanded_projects: HashSet::new(),
            preview_zoom: 1.0,
            shots: HashMap::new(),
            live_urls: HashMap::new(),
            live_rev: 0,
            webview: std::rc::Rc::new(std::cell::RefCell::new(
                crate::ui::webview::DesignWebView::default(),
            )),
            ipc_wired: false,
            viewport_preset: "desktop",
            more_menu_open: false,
            edits_menu_open: false,
            reset_confirm_open: false,
            hover_highlight: false,
            stage_custom_width: None,
            stage_custom_height: None,
            stage_resizing: None,
            stage_last_size: std::rc::Rc::new(std::cell::Cell::new((960.0, 640.0))),
            stage_outer_size: std::rc::Rc::new(std::cell::Cell::new((1200.0, 760.0))),
            stage_outer_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            dropdown_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            working_items: Vec::new(),
            snapshots: Vec::new(),
            snapshot_drawer_open: false,
            scenario_drawer_open: false,
            presets: Vec::new(),
            presets_loaded_for: None,
            active_preset_id: None,
            project_mock: None,
            api_calls: Vec::new(),
            props_input,
            preset_name_input,
            route_params_input,
            api_mocks_input,
            snapshot_title_input,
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
        self.props_loaded_for = None;
        self.lightbox = None;
        self.design_mode = None;
        self.bottom_expanded_projects.clear();
        self.preview_zoom = 1.0;
        self.shots.clear();
        self.live_urls.clear();
        self.webview.borrow_mut().hide();
        self.viewport_preset = "desktop";
        self.more_menu_open = false;
        self.edits_menu_open = false;
        self.reset_confirm_open = false;
        self.stage_custom_width = None;
        self.stage_custom_height = None;
        self.stage_resizing = None;
        self.working_items.clear();
        self.snapshots.clear();
        self.snapshot_drawer_open = false;
        self.scenario_drawer_open = false;
        self.presets.clear();
        self.presets_loaded_for = None;
        self.active_preset_id = None;
        self.project_mock = None;
        self.api_calls.clear();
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

pub(super) fn source_label(src: &str) -> String {
    match src {
        "external_link" => crate::i18n::t("uidesign-link"),
        "image" => crate::i18n::t("uidesign-image"),
        _ => crate::i18n::t("uidesign-prototype"),
    }
}

pub(super) fn status_label(status: &str) -> String {
    match status {
        "approved" => crate::i18n::t("uidesign-approved"),
        "synced" => crate::i18n::t("uidesign-synced"),
        _ => crate::i18n::t("uidesign-draft"),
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

fn device_toggle_icon(is_mobile: bool) -> gpui::Svg {
    glyph(if is_mobile { Icon::Mobile } else { Icon::Desktop }, Theme::text_secondary())
}

pub(super) fn shot_cache_key(project_id: &str, file: &str, mobile: bool) -> String {
    format!("{project_id}:{file}:{}", if mobile { "m" } else { "d" })
}

pub(super) fn is_previewable_frontend_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    lower.ends_with(".vue") || lower.ends_with(".tsx") || lower.ends_with(".jsx")
}

pub(super) fn is_ui_template_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    is_previewable_frontend_file(file)
        || lower.ends_with(".html")
        || lower.ends_with(".htm")
        || lower.ends_with(".jsp")
        || lower.ends_with(".ftl")
        || lower.ends_with(".ejs")
        || lower.ends_with(".hbs")
        || lower.ends_with(".svelte")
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
        self.open_canvas_inspector();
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
        self.open_canvas_inspector();
    }

    fn submit_create_ui_design(&mut self, cx: &mut Context<Self>) {
        let title = self.ui_design.title_input.read(cx).text.trim().to_string();
        if title.is_empty() {
            self.ui_design.error = Some(crate::i18n::t("uidesign-name-required"));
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
                        Some(crate::i18n::t_with("uidesign-sandbox-ready", &[
                            ("framework", fw.to_owned()), ("port", port.to_string()),
                        ]));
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
                        ComponentShotEntry::Error(crate::i18n::t("uidesign-invalid-image")),
                    );
                }
            }
            UiDesignMsg::ComponentShotReady(key, Err(e)) => {
                self.ui_design.shots.insert(key, ComponentShotEntry::Error(e));
            }
            UiDesignMsg::ComponentLiveReady(key, Ok(val)) => {
                if let Some(url) = val["url"].as_str() {
                    let framework = val["framework"].as_str().unwrap_or("vite").to_string();
                    self.ui_design.live_rev += 1;
                    let hover_q = if self.ui_design.hover_highlight {
                        "&hover=1"
                    } else {
                        ""
                    };
                    let embed_url =
                        format!("{url}&embed=1{hover_q}&_r={}", self.ui_design.live_rev);
                    self.ui_design.live_urls.insert(
                        key,
                        LiveSandboxEntry::Ready {
                            url: embed_url,
                            framework,
                        },
                    );
                } else {
                    self.ui_design.live_urls.insert(
                        key,
                        LiveSandboxEntry::Error(crate::i18n::t("uidesign-invalid-url")),
                    );
                }
            }
            UiDesignMsg::ComponentLiveReady(key, Err(e)) => {
                self.ui_design.live_urls.insert(key, LiveSandboxEntry::Error(e));
            }
            UiDesignMsg::ComponentPropsLoaded(target_key, Ok(val)) => {
                self.ui_design.props_loaded_for = Some(target_key);
                let eff = &val["effectiveProps"];
                let formatted = serde_json::to_string_pretty(eff)
                    .unwrap_or_else(|_| "{}".to_string());
                self.ui_design
                    .props_input
                    .update(cx, |c, cx| c.set(formatted, cx));
            }
            UiDesignMsg::ComponentPropsLoaded(_, Err(_)) => {}
            UiDesignMsg::WebViewEvent(raw) => {
                if let Ok(ev) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let kind = ev["type"].as_str().unwrap_or("");
                    let p = &ev["payload"];
                    match kind {
                        "codial:inspect"
                        | "codial:pin_added"
                        | "codial:text_edit"
                        | "codial:style_edit"
                        | "codial:component_edit" => {
                            let item = UiSnapshotItem {
                                id: p["id"]
                                    .as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| format!("it-{}", self.ui_design.working_items.len() + 1)),
                                kind: p["kind"].as_str().unwrap_or("inspect").to_string(),
                                selector: p["selector"].as_str().unwrap_or("").to_string(),
                                tag: p["tag"].as_str().unwrap_or("").to_string(),
                                source_hint: p["sourceHint"].as_str().unwrap_or("").to_string(),
                                x: p["x"].as_f64().unwrap_or(0.0),
                                y: p["y"].as_f64().unwrap_or(0.0),
                                comment: p["comment"].as_str().unwrap_or("").to_string(),
                                before_text: p["beforeText"].as_str().map(str::to_string),
                                after_text: p["afterText"].as_str().map(str::to_string),
                                style_before: (!p["styleBefore"].is_null())
                                    .then(|| p["styleBefore"].clone()),
                                style_after: (!p["styleAfter"].is_null())
                                    .then(|| p["styleAfter"].clone()),
                                computed_box: (!p["computedBox"].is_null())
                                    .then(|| p["computedBox"].clone()),
                                selected: true,
                                applied: false,
                            };
                            self.ui_design.working_items.push(item);
                        }
                        "codial:undone" => {
                            if let Some(id) = p["id"].as_str() {
                                self.ui_design.working_items.retain(|it| it.id != id);
                            } else {
                                self.ui_design.working_items.pop();
                            }
                        }
                        "codial:reset" => {
                            self.ui_design.working_items.clear();
                        }
                        "codial:api_call" => {
                            let rec = ApiCallRecord {
                                method: p["method"].as_str().unwrap_or("GET").to_string(),
                                url: p["url"].as_str().unwrap_or("").to_string(),
                                status: p["status"].as_u64().unwrap_or(0) as u16,
                                mocked: p["mocked"].as_bool().unwrap_or(false),
                                ms: p["ms"].as_u64().unwrap_or(0),
                            };
                            if !rec.url.is_empty() {
                                self.ui_design.api_calls.insert(0, rec);
                                if self.ui_design.api_calls.len() > 30 {
                                    self.ui_design.api_calls.truncate(30);
                                }
                            }
                        }
                        "codial:open_devtools" => {
                            self.ui_design.webview.borrow().open_devtools();
                        }
                        "codial:zoom" => {
                            if let Some(action) = p["action"].as_str() {
                                self.design_apply_zoom_action(action);
                            }
                        }
                        "codial:reload" => {
                            self.ui_design.webview.borrow().reload();
                            if let Some(dm) = self.ui_design.design_mode.clone() {
                                let comps = self.ui_components_for_scope(&dm.project_id, None);
                                let file = dm
                                    .selected_unit_id
                                    .as_deref()
                                    .and_then(|uid| comps.iter().find(|(id, _, _)| id == uid))
                                    .or_else(|| comps.first())
                                    .map(|(_, _, f)| f.clone());
                                if let Some(f) = file {
                                    self.request_live_sandbox(dm.project_id, f, true);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            UiDesignMsg::PresetsLoaded(key, Ok(list)) => {
                self.ui_design.presets_loaded_for = Some(key);
                self.ui_design.presets = list;
            }
            UiDesignMsg::PresetsLoaded(_, Err(_)) => {}
            UiDesignMsg::PresetSaved(Ok(saved)) => {
                self.ui_design.props_error = None;
                self.ui_design.active_preset_id = Some(saved.id.clone());
                if let Some(slot) = self.ui_design.presets.iter_mut().find(|p| p.id == saved.id) {
                    *slot = saved;
                } else {
                    self.ui_design.presets.insert(0, saved);
                }
                self.ui_design
                    .preset_name_input
                    .update(cx, |c, cx| c.set(String::new(), cx));
            }
            UiDesignMsg::PresetSaved(Err(e)) => {
                self.ui_design.props_error = Some(e);
            }
            UiDesignMsg::PresetDeleted(id, Ok(())) => {
                self.ui_design.presets.retain(|p| p.id != id);
                if self.ui_design.active_preset_id.as_deref() == Some(id.as_str()) {
                    self.ui_design.active_preset_id = None;
                }
            }
            UiDesignMsg::PresetDeleted(_, Err(e)) => {
                self.ui_design.props_error = Some(e);
            }
            UiDesignMsg::ProjectMockLoaded(Ok(cfg)) => {
                self.ui_design.project_mock = Some(cfg);
            }
            UiDesignMsg::ProjectMockLoaded(Err(_)) => {}
            UiDesignMsg::SnapshotsLoaded(Ok(list)) => {
                self.ui_design.snapshots = list;
            }
            UiDesignMsg::SnapshotsLoaded(Err(_)) => {}
            UiDesignMsg::SnapshotSaved(Ok(snap), attach_to_agent) => {
                self.ui_design.props_error = None;
                let selected_count = snap.items.iter().filter(|it| it.selected).count();
                let total_count = snap.items.len();
                let sid = snap.id.clone();
                let cname = snap.component_name.clone();
                let stitle = snap.title.clone();
                if let Some(slot) = self.ui_design.snapshots.iter_mut().find(|s| s.id == snap.id) {
                    *slot = snap;
                } else {
                    self.ui_design.snapshots.insert(0, snap);
                }
                self.ui_design
                    .snapshot_title_input
                    .update(cx, |c, cx| c.set(String::new(), cx));
                if attach_to_agent {
                    self.attach_ui_design_chip(sid, cname, stitle, selected_count, total_count);
                    self.layout.show_agent();
                    self.sidebar_collapsed = false;
                    self.init_agent();
                }
            }
            UiDesignMsg::SnapshotSaved(Err(e), _) => {
                self.ui_design.props_error = Some(e);
            }
            UiDesignMsg::SnapshotDeleted(id, Ok(())) => {
                self.ui_design.snapshots.retain(|s| s.id != id);
            }
            UiDesignMsg::SnapshotDeleted(_, Err(e)) => {
                self.ui_design.props_error = Some(e);
            }
        }
    }

    pub(super) fn ensure_webview_ipc_wired(&mut self) {
        if self.ui_design.ipc_wired {
            return;
        }
        let (ipc_tx, ipc_rx) = std::sync::mpsc::channel::<String>();
        self.ui_design.webview.borrow_mut().set_ipc_sender(ipc_tx);
        self.ui_design.ipc_wired = true;
        let app_tx = self.tx.clone();
        std::thread::spawn(move || {
            while let Ok(raw) = ipc_rx.recv() {
                if app_tx
                    .send(AsyncMsg::UiDesign(UiDesignMsg::WebViewEvent(raw)))
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    pub(super) fn design_undo(&mut self) {
        self.ui_design
            .webview
            .borrow()
            .eval("window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.undo()");
    }

    pub(super) fn design_reset_all(&mut self) {
        self.ui_design.working_items.clear();
        self.ui_design
            .webview
            .borrow()
            .eval("window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.resetAll()");
    }

    pub(super) fn design_remove_item(&mut self, id: &str) {
        self.ui_design.working_items.retain(|it| it.id != id);
        if let Ok(id_json) = serde_json::to_string(id) {
            self.ui_design.webview.borrow().eval(&format!(
                "window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.removeItem({id_json})"
            ));
        }
    }

    pub(super) fn design_apply_zoom_action(&mut self, action: &str) {
        let next = match action {
            "in" => (((self.ui_design.preview_zoom + 0.1) * 10.0).round() / 10.0).clamp(0.5, 2.0),
            "out" => (((self.ui_design.preview_zoom - 0.1) * 10.0).round() / 10.0).clamp(0.5, 2.0),
            "reset" => 1.0,
            _ => return,
        };
        if (next - self.ui_design.preview_zoom).abs() < f32::EPSILON && action != "reset" {
            return;
        }
        self.ui_design.preview_zoom = next;
        self.ui_design.webview.borrow_mut().set_zoom(next as f64);
    }

    pub(super) fn design_set_hover_highlight(&mut self, enabled: bool) {
        self.ui_design.hover_highlight = enabled;
        let arg = if enabled { "true" } else { "false" };
        self.ui_design.webview.borrow().eval(&format!(
            "window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.setHoverHighlight({arg})"
        ));
    }

    pub(super) fn design_has_mergeable_items(&self) -> bool {
        let mut seen = HashSet::new();
        for it in &self.ui_design.working_items {
            if it.selector.is_empty() {
                continue;
            }
            let key = (it.selector.as_str(), it.kind == "pin");
            if !seen.insert(key) {
                return true;
            }
        }
        false
    }

    pub(super) fn design_merge_same_element_items(&mut self) {
        let items = std::mem::take(&mut self.ui_design.working_items);
        if items.len() < 2 {
            self.ui_design.working_items = items;
            return;
        }
        let is_en = crate::i18n::lang_tag().starts_with("en");
        let mut merged: Vec<UiSnapshotItem> = Vec::with_capacity(items.len());
        let mut key_to_idx: HashMap<(String, bool), usize> = HashMap::new();
        let mut drop_ids_by_keep: HashMap<String, Vec<String>> = HashMap::new();

        for it in items {
            let is_pin = it.kind == "pin";
            let key = (it.selector.clone(), is_pin);
            if it.selector.is_empty() || !key_to_idx.contains_key(&key) {
                let idx = merged.len();
                if !it.selector.is_empty() {
                    key_to_idx.insert(key, idx);
                }
                merged.push(it);
                continue;
            }
            let idx = key_to_idx[&key];
            let target = &mut merged[idx];
            drop_ids_by_keep
                .entry(target.id.clone())
                .or_default()
                .push(it.id.clone());

            if is_pin {
                let c = it.comment.trim();
                if !c.is_empty() {
                    if target.comment.is_empty() {
                        target.comment = c.to_string();
                    } else if !target.comment.contains(c) {
                        target.comment.push_str(if is_en { "; " } else { "；" });
                        target.comment.push_str(c);
                    }
                }
            } else {
                // Merge text changes: keep earliest before_text, take latest after_text
                if let (Some(b), Some(a)) = (&it.before_text, &it.after_text) {
                    if target.before_text.is_none() {
                        target.before_text = Some(b.clone());
                    }
                    target.after_text = Some(a.clone());
                    if target.before_text == target.after_text {
                        target.before_text = None;
                        target.after_text = None;
                    }
                }
                // Merge style maps: keep earliest before per prop, latest after per prop
                if let Some(after_map) = it.style_after.as_ref().and_then(|v| v.as_object()) {
                    let before_map = it.style_before.as_ref().and_then(|v| v.as_object());
                    let tgt_before = target
                        .style_before
                        .get_or_insert_with(|| serde_json::json!({}));
                    let tgt_after = target
                        .style_after
                        .get_or_insert_with(|| serde_json::json!({}));
                    if let (Some(tb), Some(ta)) = (tgt_before.as_object_mut(), tgt_after.as_object_mut()) {
                        for (prop, a_val) in after_map {
                            if !tb.contains_key(prop) {
                                if let Some(b_val) = before_map.and_then(|m| m.get(prop)) {
                                    tb.insert(prop.clone(), b_val.clone());
                                }
                            }
                            ta.insert(prop.clone(), a_val.clone());
                            if tb.get(prop) == ta.get(prop) {
                                tb.remove(prop);
                                ta.remove(prop);
                            }
                        }
                    }
                }
                if it.computed_box.is_some() {
                    target.computed_box = it.computed_box;
                }
                // Rebuild summary comment and kind
                let has_styles = target
                    .style_after
                    .as_ref()
                    .and_then(|v| v.as_object())
                    .map(|m| !m.is_empty())
                    .unwrap_or(false);
                if !has_styles {
                    target.style_before = None;
                    target.style_after = None;
                }
                target.kind = if has_styles {
                    "component_edit".to_string()
                } else {
                    "text_edit".to_string()
                };
                let mut parts: Vec<String> = Vec::new();
                if let (Some(b), Some(a)) = (&target.before_text, &target.after_text) {
                    let b_s: String = b.chars().take(16).collect();
                    let a_s: String = a.chars().take(16).collect();
                    parts.push(if is_en {
                        format!("Text 「{b_s}」→「{a_s}」")
                    } else {
                        format!("文案「{b_s}」→「{a_s}」")
                    });
                }
                if let Some(ta) = target.style_after.as_ref().and_then(|v| v.as_object()) {
                    for (prop, val) in ta {
                        let v_str = val.as_str().map(str::to_string).unwrap_or_else(|| val.to_string());
                        let lbl = if is_en {
                            prop.as_str()
                        } else {
                            match prop.as_str() {
                                "width" => "宽",
                                "height" => "高",
                                "font-size" => "字号",
                                "font-weight" => "字重",
                                "color" => "字色",
                                "background-color" => "背景",
                                "border-width" => "边框宽",
                                "border-color" => "边框色",
                                "border-radius" => "圆角",
                                other => other,
                            }
                        };
                        parts.push(format!("{lbl} {v_str}"));
                    }
                }
                target.comment = parts.join(if is_en { ", " } else { "，" });
            }
        }

        let groups_json: Vec<serde_json::Value> = drop_ids_by_keep
            .into_iter()
            .filter_map(|(keep_id, drop_ids)| {
                let comment = merged
                    .iter()
                    .find(|m| m.id == keep_id)
                    .map(|m| m.comment.clone())
                    .unwrap_or_default();
                Some(serde_json::json!({
                    "keepId": keep_id,
                    "dropIds": drop_ids,
                    "comment": comment,
                }))
            })
            .collect();

        self.ui_design.working_items = merged;

        if !groups_json.is_empty() {
            if let Ok(payload) = serde_json::to_string(&groups_json) {
                self.ui_design.webview.borrow().eval(&format!(
                    "window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.mergeItems({payload})"
                ));
            }
        }
    }

    pub(super) fn design_highlight_item(&mut self, id: &str, selector: &str) {
        if let (Ok(id_json), Ok(sel_json)) = (
            serde_json::to_string(id),
            serde_json::to_string(selector),
        ) {
            self.ui_design.webview.borrow().eval(&format!(
                "window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.highlightItem({id_json}, {sel_json})"
            ));
        }
    }

    pub(super) fn refresh_ui_snapshots(&mut self) {
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .list_ui_snapshots(None, None)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::SnapshotsLoaded(res)));
        });
    }

    pub(super) fn load_component_presets_if_needed(&mut self, project_id: String, file: String) {
        let key = format!("{project_id}:{file}");
        if self.ui_design.presets_loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        let client = self.client.clone();
        let tx = self.tx.clone();
        let pid_m = project_id.clone();
        let client_m = self.client.clone();
        let tx_m = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .list_ui_presets(&project_id, &file)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::PresetsLoaded(key, res)));
        });
        std::thread::spawn(move || {
            let res = client_m
                .get_ui_project_mock(&pid_m)
                .map_err(|e| format!("{e:#}"));
            let _ = tx_m.send(AsyncMsg::UiDesign(UiDesignMsg::ProjectMockLoaded(res)));
        });
    }

    pub(super) fn sync_ui_design_locale(&self) {
        let lang = crate::i18n::lang_tag();
        let js = format!("window.__CODIAL_LANG__ = {lang:?};");
        self.ui_design.webview.borrow().eval(&js);
    }

    pub(super) fn apply_scenario_to_webview(
        &self,
        props: &serde_json::Value,
        route_params: &serde_json::Value,
        api_mocks: &[UiApiMockRule],
    ) {
        let mut merged_mocks: Vec<UiApiMockRule> = api_mocks.to_vec();
        if let Some(proj) = &self.ui_design.project_mock {
            for r in &proj.api_mocks {
                if !merged_mocks
                    .iter()
                    .any(|m| m.url_pattern == r.url_pattern && m.method == r.method)
                {
                    merged_mocks.push(r.clone());
                }
            }
        }
        let payload = serde_json::json!({
            "props": props,
            "routeParams": route_params,
            "apiMocks": merged_mocks,
        });
        if let Ok(raw) = serde_json::to_string(&payload) {
            let js = format!("window.__CODIAL_DESIGN__ && window.__CODIAL_DESIGN__.applyScenario({raw})");
            self.ui_design.webview.borrow().eval(&js);
        }
    }

    pub(super) fn save_working_snapshot(
        &mut self,
        project_id: String,
        file: String,
        component_name: String,
        attach_to_agent: bool,
        cx: &mut Context<Self>,
    ) {
        let custom_title = self
            .ui_design
            .snapshot_title_input
            .read(cx)
            .text
            .trim()
            .to_string();
        let title = if custom_title.is_empty() {
            crate::i18n::t_with("uidesign-default-snapshot", &[("number", (self.ui_design.snapshots.len() + 1).to_string())])
        } else {
            custom_title
        };
        let active_preset = self.ui_design.active_preset_id.as_deref().and_then(|id| {
            self.ui_design.presets.iter().find(|p| p.id == id)
        });
        let body = serde_json::json!({
            "projectId": project_id,
            "file": file,
            "componentName": component_name,
            "title": title,
            "presetId": active_preset.map(|p| p.id.clone()),
            "presetName": active_preset.map(|p| p.name.clone()),
            "viewport": self.ui_design.viewport_preset,
            "items": self.ui_design.working_items,
            "status": if attach_to_agent { "submitted" } else { "draft" },
        });
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .save_ui_snapshot(&body)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::SnapshotSaved(
                res,
                attach_to_agent,
            )));
        });
    }

    pub(super) fn compile_ui_snapshot_prompt(
        &self,
        snapshot_id: &str,
        extra_instruction: &str,
    ) -> String {
        let Some(snap) = self
            .ui_design
            .snapshots
            .iter()
            .find(|s| s.id == snapshot_id)
        else {
            return if extra_instruction.is_empty() {
                format!("请参照 UI 设计快照 {snapshot_id} 修改对应前端组件源码。")
            } else {
                format!("请参照 UI 设计快照 {snapshot_id} 修改对应前端组件源码。\n补充说明：{extra_instruction}")
            };
        };
        let selected: Vec<&UiSnapshotItem> =
            snap.items.iter().filter(|it| it.selected).collect();
        let mut out = format!(
            "请参照以下 UI 设计变更快照修改前端源码（保持现有工程样式体系和组件规范，不要写死无意义的内联样式）：\n\
             - 工程：`{}`\n\
             - 组件：`{}`（文件：`{}`）\n\
             - 快照：`{}`（ID：`{}`，视口：`{}`{}）\n\n\
             ### 勾选的变更项（共 {} 项）：\n",
            snap.project_id,
            snap.component_name,
            snap.file,
            snap.title,
            snap.id,
            snap.viewport,
            snap.preset_name
                .as_deref()
                .map(|n| format!("，场景预设：`{n}`"))
                .unwrap_or_default(),
            selected.len()
        );
        for (idx, it) in selected.iter().enumerate() {
            let kind_label = match it.kind.as_str() {
                "pin" => "画面批注",
                "text_edit" => "文案修改",
                "style_edit" | "component_edit" => "组件修改",
                _ => "元素拾取",
            };
            out.push_str(&format!(
                "{}. [{}] `<{}>` 选择器 `{}`",
                idx + 1,
                kind_label,
                it.tag,
                it.selector
            ));
            if !it.source_hint.is_empty() {
                out.push_str(&format!("（源码提示：`{}`）", it.source_hint));
            }
            out.push('\n');
            if let Some(box_v) = &it.computed_box {
                out.push_str(&format!(
                    "   - 盒模型：{}×{}，padding={}，margin={}，fontSize={}\n",
                    box_v["width"],
                    box_v["height"],
                    box_v["padding"].as_str().unwrap_or(""),
                    box_v["margin"].as_str().unwrap_or(""),
                    box_v["fontSize"].as_str().unwrap_or("")
                ));
            }
            if let (Some(before), Some(after)) = (&it.before_text, &it.after_text) {
                out.push_str(&format!("   - 文案变更：「{before}」 → 「{after}」\n"));
            }
            if let Some(after_map) = it.style_after.as_ref().and_then(|v| v.as_object()) {
                if !after_map.is_empty() {
                    let before_map = it.style_before.as_ref().and_then(|v| v.as_object());
                    out.push_str("   - 样式变更：\n");
                    for (prop, after_val) in after_map {
                        let a_str = after_val
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| after_val.to_string());
                        let b_str = before_map
                            .and_then(|m| m.get(prop))
                            .map(|v| {
                                v.as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| v.to_string())
                            })
                            .unwrap_or_default();
                        if b_str.is_empty() {
                            out.push_str(&format!("     - `{prop}`: `{a_str}`\n"));
                        } else {
                            out.push_str(&format!("     - `{prop}`: `{b_str}` → `{a_str}`\n"));
                        }
                    }
                }
            }
            if !it.comment.is_empty() {
                out.push_str(&format!("   - 修改要求：{}\n", it.comment));
            }
        }
        if !extra_instruction.is_empty() {
            out.push_str(&format!("\n### 补充说明：\n{extra_instruction}\n"));
        }
        out
    }

    pub(super) fn load_component_props_if_needed(&mut self, project_id: String, file: String) {
        let key = format!("{project_id}:{file}");
        if self.ui_design.props_loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .get_component_props(&project_id, &file)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::ComponentPropsLoaded(
                key, res,
            )));
        });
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
        self.ui_design.preview_notice = Some(crate::i18n::t("uidesign-starting-vite"));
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
        let pid_props_toggle = pid.clone();
        let file_props_toggle = file.clone();
        let pid_props_reset = pid.clone();
        let file_props_reset = file.clone();
        let pid_lb = pid.clone();
        let file_lb = file.clone();
        let title_lb = unit.display_name().to_string();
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
                .id("unit-inline-preview-img")
                .w_full()
                .h(px(210.))
                .rounded(px(6.))
                .overflow_hidden()
                .border_1()
                .border_color(Theme::border())
                .bg(gpui::rgb(0xffffff))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui_design.lightbox =
                        Some((pid_lb.clone(), file_lb.clone(), title_lb.clone()));
                    cx.notify();
                }))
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
                .child(crate::i18n::t("uidesign-rendering-vite"))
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
                .child(crate::i18n::t_with("uidesign-render-error", &[("value", err.to_string())]))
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
                    .child(labeled(Icon::Play, crate::i18n::t("uidesign-render-here")))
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
                                .child(labeled(Icon::Preview, crate::i18n::t("uidesign-preview-component"))),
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
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.ui_design.props_editor_open ^= true;
                                            this.ui_design.props_error = None;
                                            if this.ui_design.props_editor_open {
                                                this.load_component_props_if_needed(
                                                    pid_props_toggle.clone(),
                                                    file_props_toggle.clone(),
                                                );
                                            }
                                            cx.notify();
                                        }))
                                        .child(labeled(Icon::Settings, "Props")),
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
                                        .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("icon-device")))
                                        .child(device_toggle_icon(mobile)),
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
                                        .child(labeled(Icon::Refresh, crate::i18n::t("uidesign-refresh"))),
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
                                    .child(crate::i18n::t("uidesign-props-help")),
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
                                    .flex()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .id("unit-preview-save-props")
                                            .flex_1()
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
                                                            Some(crate::i18n::t("uidesign-invalid-props"));
                                                    }
                                                    Err(e) => {
                                                        this.ui_design.props_error =
                                                            Some(crate::i18n::t_with("uidesign-invalid-json", &[("value", e.to_string())]));
                                                    }
                                                }
                                                cx.notify();
                                            }))
                                            .child(crate::i18n::t("uidesign-save-render")),
                                    )
                                    .child(
                                        div()
                                            .id("unit-preview-reset-props")
                                            .px(px(8.))
                                            .py(px(4.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(Theme::border())
                                            .text_color(Theme::text_secondary())
                                            .text_size(px(11.))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(Theme::bg_hover()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.ui_design.props_error = None;
                                                this.ui_design.props_loaded_for = None;
                                                let client = this.client.clone();
                                                let pid_c = pid_props_reset.clone();
                                                let file_c = file_props_reset.clone();
                                                let m = this.ui_design.mobile_preview;
                                                let tx = this.tx.clone();
                                                let key = shot_cache_key(&pid_c, &file_c, m);
                                                let props_key = format!("{pid_c}:{file_c}");
                                                this.ui_design
                                                    .shots
                                                    .insert(key.clone(), ComponentShotEntry::Loading);
                                                let (w, h) = if m { (390, 640) } else { (960, 600) };
                                                std::thread::spawn(move || {
                                                    let _ = client.reset_component_props(&pid_c, &file_c);
                                                    let props_res = client
                                                        .get_component_props(&pid_c, &file_c)
                                                        .map_err(|e| format!("{e:#}"));
                                                    let _ = tx.send(AsyncMsg::UiDesign(
                                                        UiDesignMsg::ComponentPropsLoaded(
                                                            props_key, props_res,
                                                        ),
                                                    ));
                                                    let res = client
                                                        .screenshot_component(&pid_c, &file_c, w, h, true)
                                                        .map_err(|e| format!("{e:#}"));
                                                    let _ = tx.send(AsyncMsg::UiDesign(
                                                        UiDesignMsg::ComponentShotReady(key, res),
                                                    ));
                                                });
                                                cx.notify();
                                            }))
                                            .child(crate::i18n::t("uidesign-restore")),
                                    ),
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
                                .child(labeled(Icon::Sparkles, crate::i18n::t("uidesign-redesign"))),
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
                                .child(labeled(Icon::External, crate::i18n::t("uidesign-debug"))),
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
            let pid_lb = pid.clone();
            let file_lb = file.clone();
            let title_lb = uname.clone();
            let uid_open = uid.clone();
            let uname_open = uname.clone();

            let thumb: AnyElement = match shot {
                Some(ComponentShotEntry::Ready { image_path, .. }) => div()
                    .id(SharedString::from(format!("mod-comp-thumb-{uid}")))
                    .w_full()
                    .h(px(120.))
                    .rounded(px(5.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(Theme::border())
                    .bg(gpui::rgb(0xffffff))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui_design.lightbox =
                            Some((pid_lb.clone(), file_lb.clone(), title_lb.clone()));
                        cx.notify();
                    }))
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
                    .child(crate::i18n::t("uidesign-rendering"))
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
                    .child(labeled(Icon::Play, crate::i18n::t("uidesign-load-preview")))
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
                                    .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-refresh")))
                                    .child(icon(Icon::Refresh)),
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
                                .child(icon(if open { Icon::Down } else { Icon::Right }))
                                .child(labeled(Icon::Preview,crate::i18n::t_with("uidesign-previews", &[("value", count.to_string())]))),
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
                                    .child(crate::i18n::t("uidesign-preview-all")),
                            )
                        }),
                )
                .when(open, |d| d.child(list)),
        )
    }

    pub(super) fn request_live_sandbox(
        &mut self,
        project_id: String,
        file: String,
        force_refresh: bool,
    ) {
        let key = format!("{project_id}:{file}");
        if !force_refresh
            && matches!(
                self.ui_design.live_urls.get(&key),
                Some(LiveSandboxEntry::Loading | LiveSandboxEntry::Ready { .. })
            )
        {
            return;
        }
        self.ui_design
            .live_urls
            .insert(key.clone(), LiveSandboxEntry::Loading);
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .preview_component(&project_id, &file)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::UiDesign(UiDesignMsg::ComponentLiveReady(
                key, res,
            )));
        });
    }

    pub(super) fn select_design_module(&mut self, project_id: &str, module_id: &str) {
        let matches_dm = self.ui_design.design_mode.as_ref().is_some_and(|dm| {
            dm.project_id == project_id || dm.project_ids.iter().any(|p| p == project_id)
        });
        if !matches_dm {
            return;
        }
        let pname = self
            .tree
            .iter()
            .find(|p| p.project_id == project_id)
            .map(|p| p.project_name.clone())
            .unwrap_or_else(|| project_id.to_string());
        let comps = self.ui_components_for_scope(project_id, Some(module_id));
        let next_unit = comps.first().map(|(id, _, _)| id.clone());
        let next_file = comps.first().map(|(_, _, f)| f.clone());
        if let Some(dm) = &mut self.ui_design.design_mode {
            dm.project_id = project_id.to_string();
            dm.project_name = pname;
            dm.selected_module_id = Some(module_id.to_string());
            dm.selected_unit_id = next_unit;
        }
        self.ui_design.props_loaded_for = None;
        self.ui_design.props_error = None;
        if let Some(file) = next_file {
            if is_previewable_frontend_file(&file) {
                self.request_live_sandbox(project_id.to_string(), file, false);
            }
        }
    }

    fn select_design_unit(&mut self, unit_id: String, file: String) {
        let Some(pid) = self
            .ui_design
            .design_mode
            .as_ref()
            .map(|dm| dm.project_id.clone())
        else {
            return;
        };
        if let Some(dm) = &mut self.ui_design.design_mode {
            dm.selected_unit_id = Some(unit_id);
        }
        self.ui_design.props_loaded_for = None;
        self.ui_design.props_error = None;
        if self.ui_design.props_editor_open {
            self.load_component_props_if_needed(pid.clone(), file.clone());
        }
        if is_previewable_frontend_file(&file) {
            self.request_live_sandbox(pid, file, false);
        }
    }

    /// Collects UI components/templates for a project, scoped to `module_id` when provided.
    pub(super) fn ui_components_for_scope(
        &self,
        project_id: &str,
        module_id: Option<&str>,
    ) -> Vec<(String, String, String)> {
        let allowed_units: Option<HashSet<&str>> = module_id.and_then(|mid| {
            let m = self
                .facts
                .domains
                .domains
                .iter()
                .find(|m| m.project_id == project_id && m.id == mid)?;
            let mut set = HashSet::new();
            for cref in &m.chain_ids {
                if let Some(fc) = self
                    .facts
                    .functional_chains
                    .iter()
                    .find(|f| f.id == cref.chain_id && f.project_id == project_id)
                {
                    set.insert(fc.anchor_unit_id.as_str());
                    for uid in &fc.unit_ids {
                        set.insert(uid.as_str());
                    }
                }
            }
            Some(set)
        });

        let mut items: Vec<(u8, String, String, String)> = self
            .facts
            .units
            .iter()
            .filter(|u| u.project_id == project_id)
            .filter(|u| {
                allowed_units
                    .as_ref()
                    .is_none_or(|set| set.contains(u.id.as_str()))
            })
            .filter(|u| is_ui_template_file(&u.file))
            .map(|u| {
                let prio = if is_previewable_frontend_file(&u.file) { 0 } else { 1 };
                (prio, u.id.clone(), u.display_name().to_string(), u.file.clone())
            })
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
        items.dedup_by(|a, b| a.1 == b.1);
        items
            .into_iter()
            .map(|(_, id, name, file)| (id, name, file))
            .collect()
    }

    /// Lazily initializes `design_mode` for the bottom `UI-D` tab without
    /// altering `left_sidebar_collapsed`, `canvas_side_pane`, or drawer height.
    pub(super) fn ensure_bottom_ui_design_ready(&mut self) {
        self.ensure_webview_ipc_wired();
        self.refresh_ui_snapshots();
        if self.ui_design.design_mode.is_some() {
            return;
        }
        let ids: Vec<String> = self.tree.iter().map(|p| p.project_id.clone()).collect();
        let Some(active_pid) = ids
            .iter()
            .find(|pid| !self.ui_components_for_scope(pid, None).is_empty())
            .or_else(|| ids.first())
            .cloned()
        else {
            return;
        };
        let active_name = self
            .tree
            .iter()
            .find(|p| p.project_id == active_pid)
            .map(|p| p.project_name.clone())
            .unwrap_or_else(|| active_pid.clone());

        let proj_modules: Vec<String> = self
            .facts
            .domains
            .domains
            .iter()
            .filter(|m| m.project_id == active_pid)
            .map(|m| m.id.clone())
            .collect();
        let default_module = proj_modules
            .iter()
            .find(|mid| !self.ui_components_for_scope(&active_pid, Some(mid.as_str())).is_empty())
            .or_else(|| proj_modules.first())
            .cloned();

        let scoped = self.ui_components_for_scope(&active_pid, default_module.as_deref());
        let comps = if scoped.is_empty() && default_module.is_some() {
            self.ui_components_for_scope(&active_pid, None)
        } else {
            scoped
        };
        let first_unit = comps.first().map(|(id, _, _)| id.clone());
        let first_file = comps.first().map(|(_, _, f)| f.clone());

        self.ui_design.design_mode = Some(DesignModeState {
            project_ids: ids,
            project_id: active_pid.clone(),
            project_name: active_name,
            selected_module_id: default_module,
            selected_unit_id: first_unit,
            prev_left_collapsed: self.left_sidebar_collapsed,
            prev_sidebar_width: self.sidebar_width,
        });
        self.ui_design.props_loaded_for = None;
        self.ui_design.props_error = None;
        if let Some(file) = first_file {
            if is_previewable_frontend_file(&file) {
                self.request_live_sandbox(active_pid, file, false);
            }
        }
    }

    pub(super) fn select_bottom_ui_design_module(&mut self, project_id: &str, module_id: &str) {
        self.ensure_webview_ipc_wired();
        let pname = self
            .tree
            .iter()
            .find(|p| p.project_id == project_id)
            .map(|p| p.project_name.clone())
            .unwrap_or_else(|| project_id.to_string());
        let scoped = self.ui_components_for_scope(project_id, Some(module_id));
        let comps = if scoped.is_empty() {
            self.ui_components_for_scope(project_id, None)
        } else {
            scoped
        };
        let next_unit = comps.first().map(|(id, _, _)| id.clone());
        let next_file = comps.first().map(|(_, _, f)| f.clone());
        let all_ids: Vec<String> = self.tree.iter().map(|p| p.project_id.clone()).collect();
        match &mut self.ui_design.design_mode {
            Some(dm) => {
                dm.project_ids = all_ids;
                dm.project_id = project_id.to_string();
                dm.project_name = pname;
                dm.selected_module_id = Some(module_id.to_string());
                dm.selected_unit_id = next_unit;
            }
            None => {
                self.ui_design.design_mode = Some(DesignModeState {
                    project_ids: all_ids,
                    project_id: project_id.to_string(),
                    project_name: pname,
                    selected_module_id: Some(module_id.to_string()),
                    selected_unit_id: next_unit,
                    prev_left_collapsed: self.left_sidebar_collapsed,
                    prev_sidebar_width: self.sidebar_width,
                });
            }
        }
        self.ui_design.props_loaded_for = None;
        self.ui_design.props_error = None;
        self.ui_design.working_items.clear();
        self.ui_design.presets_loaded_for = None;
        self.ui_design.active_preset_id = None;
        if let Some(file) = next_file {
            if is_previewable_frontend_file(&file) {
                self.request_live_sandbox(project_id.to_string(), file, false);
            }
        }
    }

    pub(super) fn render_bottom_ui_design_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_row()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_design_pane_inner(cx)),
            )
            .child(self.render_bottom_right_resize_handle(cx))
            .child(self.render_bottom_ui_design_right_list(cx))
            .into_any_element()
    }

    fn render_design_action_dropdown(
        &self,
        pid: String,
        file: String,
        working_count: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let props_open = self.ui_design.props_editor_open;
        let hover_on = self.ui_design.hover_highlight;
        let hover_label = if crate::i18n::lang_tag().starts_with("en") {
            "Element highlight"
        } else {
            "元素高亮框"
        };
        let p_props = pid.clone();
        let f_props = file.clone();
        let p_ref = pid.clone();
        let f_ref = file.clone();
        let p_ext = pid;
        let f_ext = file;

        let item_base = |id: &'static str, active: bool, muted: bool| {
            div()
                .id(id)
                .w_full()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(4.))
                .bg(if active {
                    Theme::bg_selected()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_size(px(11.5))
                .text_color(if active {
                    Theme::accent_blue()
                } else if muted {
                    Theme::text_muted()
                } else {
                    Theme::text_primary()
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(Theme::bg_hover()))
        };

        let dd_bounds = self.ui_design.dropdown_bounds.clone();
        div()
            .id("design-action-dropdown")
            .absolute()
            .top(px(28.))
            .right(px(0.))
            .w(px(164.))
            .p(px(5.))
            .rounded(px(6.))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(2.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                canvas(
                    move |b, window, _| {
                        if dd_bounds.get() != Some(b) {
                            dd_bounds.set(Some(b));
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                item_base("design-menu-hover-highlight", hover_on, false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let next = !this.ui_design.hover_highlight;
                        this.design_set_hover_highlight(next);
                        cx.notify();
                    }))
                    .child(labeled(Icon::Target, hover_label))
                    .when(hover_on, |d| d.child(glyph(Icon::Check, Theme::accent_blue()))),
            )
            .child(
                item_base("design-menu-props", props_open, false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui_design.props_editor_open ^= true;
                        this.ui_design.props_error = None;
                        if this.ui_design.props_editor_open {
                            this.load_component_props_if_needed(
                                p_props.clone(),
                                f_props.clone(),
                            );
                            this.load_component_presets_if_needed(
                                p_props.clone(),
                                f_props.clone(),
                            );
                        }
                        cx.notify();
                    }))
                    .child(labeled(Icon::Mask, crate::tr!("uidesign-mock-panel")))
                    .when(props_open, |d| d.child(glyph(Icon::Check, Theme::accent_blue()))),
            )
            .child(
                item_base("design-menu-undo", false, working_count == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.ui_design.working_items.is_empty() {
                            this.design_undo();
                            cx.notify();
                        }
                    }))
                    .child(labeled(Icon::Undo, crate::tr!("icon-undo"))),
            )
            .child(
                item_base("design-menu-refresh", false, false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui_design.webview.borrow().reload();
                        this.request_live_sandbox(p_ref.clone(), f_ref.clone(), true);
                        cx.notify();
                    }))
                    .child(labeled(Icon::Refresh, crate::tr!("common-refresh"))),
            )
            .child(div().h(px(1.)).w_full().my(px(2.)).bg(Theme::border()))
            .child(
                item_base("design-more-devtools", false, false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ui_design.webview.borrow().open_devtools();
                        cx.notify();
                    }))
                    .child(labeled(Icon::Tools, "DevTools")),
            )
            .child(
                item_base("design-more-external", false, false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trigger_component_preview(p_ext.clone(), f_ext.clone());
                        cx.notify();
                    }))
                    .child(labeled(
                        Icon::External,
                        crate::i18n::t("uidesign-open-browser"),
                    )),
            )
            .child(div().h(px(1.)).w_full().my(px(2.)).bg(Theme::border()))
            .child(
                item_base("design-more-reset-all", false, working_count == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.ui_design.working_items.is_empty() {
                            this.ui_design.reset_confirm_open = true;
                            cx.notify();
                        }
                    }))
                    .child(labeled(Icon::Reset, crate::i18n::t("uidesign-reset-edits"))),
            )
    }

    fn render_design_edits_dropdown(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut list = div()
            .id("design-edits-scroll")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(240.))
            .overflow_y_scroll();

        let is_empty = self.ui_design.working_items.is_empty();
        let is_en = crate::i18n::lang_tag().starts_with("en");
        let can_merge = self.design_has_mergeable_items();
        let item_count = self.ui_design.working_items.len();

        let header_bar: Option<gpui::Div> = if is_empty {
            None
        } else {
            let count_text = if is_en {
                format!("{item_count} edits")
            } else {
                format!("共 {item_count} 项修改")
            };
            let merge_label = if is_en { "Merge" } else { "合并同元素" };
            let merge_tip = if can_merge {
                if is_en {
                    "Merge multiple edits on the same element"
                } else {
                    "将同一组件的多次修改合并为一条"
                }
            } else if is_en {
                "No duplicate edits on the same element"
            } else {
                "暂无同一组件的多次修改"
            };
            Some(
                div()
                    .w_full()
                    .px(px(6.))
                    .pb(px(5.))
                    .mb(px(3.))
                    .border_b_1()
                    .border_color(Theme::border())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(Theme::text_muted())
                            .child(count_text),
                    )
                    .child(
                        div()
                            .id("design-edits-merge-btn")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if can_merge {
                                Theme::accent_blue()
                            } else {
                                Theme::border()
                            })
                            .bg(if can_merge {
                                Theme::bg_selected()
                            } else {
                                gpui::rgba(0x00000000)
                            })
                            .text_size(px(10.5))
                            .text_color(if can_merge {
                                Theme::accent_blue()
                            } else {
                                Theme::text_muted()
                            })
                            .when(can_merge, |d| {
                                d.cursor_pointer().hover(|s| s.bg(Theme::bg_hover()))
                            })
                            .tooltip(crate::ui::tree_pane::tooltip(merge_tip))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if can_merge {
                                    this.design_merge_same_element_items();
                                    cx.notify();
                                }
                            }))
                            .child(merge_label),
                    ),
            )
        };

        if is_empty {
            let empty_text = if is_en {
                "No modifications yet"
            } else {
                "暂无修改操作"
            };
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(10.))
                    .flex()
                    .justify_center()
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child(empty_text),
            );
        } else {
            for (idx, it) in self.ui_design.working_items.iter().enumerate() {
                let it_id = it.id.clone();
                let it_id_del = it.id.clone();
                let it_selector = it.selector.clone();
                let row_group = SharedString::from(format!("design-edit-row-{idx}"));
                let seq_bg = match it.kind.as_str() {
                    "pin" => gpui::rgb(0x7c3aed),
                    "text_edit" | "style_edit" | "component_edit" => gpui::rgb(0x10b981),
                    _ => gpui::rgb(0x3b82f6),
                };
                let seq_badge = div()
                    .flex_none()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(seq_bg)
                    .text_color(gpui::rgb(0xffffff))
                    .text_size(px(9.5))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child((idx + 1).to_string());
                let summary = if matches!(it.kind.as_str(), "style_edit" | "component_edit")
                    && !it.comment.is_empty()
                {
                    it.comment.clone()
                } else if let (Some(b), Some(a)) = (&it.before_text, &it.after_text) {
                    format!(
                        "「{}」→「{}」",
                        b.chars().take(18).collect::<String>(),
                        a.chars().take(18).collect::<String>()
                    )
                } else if !it.comment.is_empty() {
                    it.comment.clone()
                } else {
                    it.selector.clone()
                };
                let tag_label = format!("<{}>", it.tag);
                list = list.child(
                    div()
                        .id(SharedString::from(format!("design-edit-item-{idx}")))
                        .group(row_group.clone())
                        .w_full()
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ui_design.edits_menu_open = false;
                            this.design_highlight_item(&it_id, &it_selector);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(seq_badge)
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_muted())
                                        .child(tag_label),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_primary())
                                        .child(summary),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("design-edit-del-{idx}")))
                                .invisible()
                                .group_hover(row_group, |s| s.visible())
                                .flex_none()
                                .w(px(20.))
                                .h(px(20.))
                                .rounded(px(3.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.))
                                .text_color(Theme::text_muted())
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(Theme::bg_card()).text_color(Theme::accent_red())
                                })
                                .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("icon-remove")))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.design_remove_item(&it_id_del);
                                    cx.notify();
                                }))
                                .child(icon(Icon::Delete)),
                        ),
                );
            }
        }

        let dd_bounds = self.ui_design.dropdown_bounds.clone();
        div()
            .id("design-edits-dropdown")
            .absolute()
            .top(px(28.))
            .right(px(0.))
            .w(px(if is_empty { 176. } else { 268. }))
            .p(px(5.))
            .rounded(px(6.))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::border_strong())
            .shadow_md()
            .flex()
            .flex_col()
            .gap(px(4.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                canvas(
                    move |b, window, _| {
                        if dd_bounds.get() != Some(b) {
                            dd_bounds.set(Some(b));
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when_some(header_bar, |d, h| d.child(h))
            .child(list)
    }

    pub(super) fn render_design_reset_confirm_modal(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.ui_design.reset_confirm_open {
            return None;
        }
        let count = self.ui_design.working_items.len();
        Some(
            div()
                .id("design-reset-confirm-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::rgba(0x00000077))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.ui_design.reset_confirm_open = false;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("design-reset-confirm-dialog")
                        .w(px(340.))
                        .p(px(16.))
                        .rounded(px(8.))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child("确认重置所有修改？"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(Theme::text_secondary())
                                .child(format!(
                                    "将清空当前组件的 {count} 项文本修改与批注，此操作不可撤销。"
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.))
                                .pt(px(4.))
                                .child(
                                    div()
                                        .id("design-reset-cancel-btn")
                                        .px(px(12.))
                                        .py(px(5.))
                                        .rounded(px(5.))
                                        .border_1()
                                        .border_color(Theme::border())
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(Theme::bg_hover())
                                                .text_color(Theme::text_primary())
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.ui_design.reset_confirm_open = false;
                                            cx.notify();
                                        }))
                                        .child("取消"),
                                )
                                .child(
                                    div()
                                        .id("design-reset-confirm-btn")
                                        .px(px(12.))
                                        .py(px(5.))
                                        .rounded(px(5.))
                                        .bg(Theme::accent_red())
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::rgb(0xffffff))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.ui_design.reset_confirm_open = false;
                                            this.design_reset_all();
                                            cx.notify();
                                        }))
                                        .child("确认重置"),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_bottom_ui_design_right_list(&self, cx: &mut Context<Self>) -> gpui::Div {
        let active_pid = self
            .ui_design
            .design_mode
            .as_ref()
            .map(|dm| dm.project_id.as_str());
        let active_mid = self
            .ui_design
            .design_mode
            .as_ref()
            .and_then(|dm| dm.selected_module_id.as_deref());

        let header = div()
            .h(px(28.0))
            .flex_none()
            .px(px(8.0))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel_header())
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_primary())
                    .child(icon(Icon::Module))
                    .child(crate::tr!("explorer-modules")),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child(self.tree.len().to_string()),
            );

        let mut scroll = div()
            .id("uid-bottom-ws-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py(px(4.0))
            .px(px(4.0))
            .flex()
            .flex_col()
            .gap(px(1.0));

        if self.tree.is_empty() {
            scroll = scroll.child(
                div()
                    .p(px(12.0))
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child("当前工作区暂无工程"),
            );
        } else {
            for proj in &self.tree {
                let pid = proj.project_id.clone();
                let open = self.ui_design.bottom_expanded_projects.contains(&pid);
                let mods: Vec<_> = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .filter(|m| m.project_id == pid)
                    .collect();
                let pid_toggle = pid.clone();
                scroll = scroll.child(
                    div()
                        .id(SharedString::from(format!("uid-ws-proj-{pid}")))
                        .h(px(24.0))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.ui_design.bottom_expanded_projects.remove(&pid_toggle) {
                                this.ui_design
                                    .bottom_expanded_projects
                                    .insert(pid_toggle.clone());
                            }
                            cx.notify();
                        }))
                        .child(tree::chevron(open, Theme::text_muted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child(SharedString::from(proj.project_name.clone())),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .child(mods.len().to_string()),
                        ),
                );
                if open {
                    if mods.is_empty() {
                        scroll = scroll.child(
                            div()
                                .pl(px(22.0))
                                .py(px(3.0))
                                .text_size(px(11.0))
                                .text_color(Theme::text_muted())
                                .child("暂无模块"),
                        );
                    } else {
                        for m in mods {
                            let mid = m.id.clone();
                            let mname = m.name.clone();
                            let pid_click = pid.clone();
                            let mid_click = mid.clone();
                            let selected =
                                active_pid == Some(pid.as_str()) && active_mid == Some(mid.as_str());
                            let comp_count = self.ui_components_for_scope(&pid, Some(&mid)).len();
                            scroll = scroll.child(
                                div()
                                    .id(SharedString::from(format!("uid-ws-mod-{pid}-{mid}")))
                                    .h(px(24.0))
                                    .pl(px(20.0))
                                    .pr(px(6.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .bg(if selected {
                                        Theme::bg_selected()
                                    } else {
                                        gpui::rgba(0x00000000)
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_bottom_ui_design_module(&pid_click, &mid_click);
                                        cx.notify();
                                    }))
                                    .child(glyph(
                                        Icon::Module,
                                        if selected {
                                            Theme::accent_purple()
                                        } else {
                                            Theme::text_muted()
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(11.5))
                                            .font_weight(if selected {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if selected {
                                                Theme::text_primary()
                                            } else {
                                                Theme::text_secondary()
                                            })
                                            .child(SharedString::from(mname)),
                                    )
                                    .when(comp_count > 0, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_size(px(9.5))
                                                .text_color(Theme::text_muted())
                                                .child(comp_count.to_string()),
                                        )
                                    }),
                            );
                        }
                    }
                }
            }
        }

        div()
            .w(px(self.bottom_right_list_width))
            .flex_none()
            .h_full()
            .min_h_0()
            .bg(Theme::bg_panel())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(scroll)
    }

    fn render_design_pane_inner(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(dm) = self.ui_design.design_mode.as_ref() else {
            return div()
                .size_full()
                .bg(Theme::bg_panel())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .text_color(Theme::text_muted())
                .child(crate::i18n::t("uidesign-enter-hint"))
                .into_any_element();
        };

        let pid = dm.project_id.clone();
        let pname = dm.project_name.clone();

        let scoped_comps = self.ui_components_for_scope(&pid, dm.selected_module_id.as_deref());
        let using_project_fallback = scoped_comps.is_empty() && dm.selected_module_id.is_some();
        let comps = if using_project_fallback {
            self.ui_components_for_scope(&pid, None)
        } else {
            scoped_comps
        };

        let active_comp = dm
            .selected_unit_id
            .as_deref()
            .and_then(|uid| comps.iter().find(|(id, _, _)| id == uid))
            .or_else(|| comps.first())
            .cloned();

        let vp_preset = self.ui_design.viewport_preset;
        let working_count = self.ui_design.working_items.len();
        let more_open = self.ui_design.more_menu_open;
        let is_mobile = vp_preset == "mobile";
        let preview_zoom = self.ui_design.preview_zoom;
        let zoom_pct = (preview_zoom * 100.0).round() as i32;

        // Top toolbar (compact)
        let mut toolbar = div()
            .flex_none()
            .h(px(36.))
            .px(px(10.))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_stage())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.));

        let mut left_info = div().flex().items_center().gap(px(6.)).min_w_0().child(
            div()
                .flex_none()
                .px(px(6.))
                .py(px(2.))
                .rounded(px(4.))
                .bg(Theme::accent_purple_dim())
                .text_color(Theme::accent_purple())
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(labeled(Icon::Design, pname.clone())),
        );
        if let Some((_, uname, ufile)) = &active_comp {
            left_info = left_info.child(
                div()
                    .id("design-pane-comp-name")
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_primary())
                    .truncate()
                    .tooltip(crate::ui::tree_pane::tooltip(ufile.clone()))
                    .child(format!("/ {uname}")),
            );
        }

        let mut right_actions = div().flex().items_center().gap(px(6.)).flex_none();
        if let Some((uid, uname, file)) = active_comp.clone() {
            let can_sandbox = is_previewable_frontend_file(&file);
            if can_sandbox {
                let any_tool_active =
                    more_open || self.ui_design.props_editor_open || self.ui_design.hover_highlight;
                right_actions = right_actions
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(1.))
                            .px(px(2.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_panel())
                            .child(
                                div()
                                    .id("design-pane-zoom-out")
                                    .w(px(20.))
                                    .h(px(20.))
                                    .rounded(px(3.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_color(Theme::text_secondary())
                                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                    .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("canvas-zoom-out")))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = ((this.ui_design.preview_zoom - 0.1) * 10.0)
                                            .round()
                                            / 10.0;
                                        let next = next.clamp(0.5, 2.0);
                                        this.ui_design.preview_zoom = next;
                                        this.ui_design.webview.borrow_mut().set_zoom(next as f64);
                                        cx.notify();
                                    }))
                                    .child(glyph(Icon::ZoomOut, Theme::text_secondary())),
                            )
                            .child(
                                div()
                                    .id("design-pane-zoom-reset")
                                    .px(px(4.))
                                    .h(px(20.))
                                    .rounded(px(3.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .text_color(if (preview_zoom - 1.0).abs() > 0.01 {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .tooltip(crate::ui::tree_pane::tooltip("点击重置为 100%"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.ui_design.preview_zoom = 1.0;
                                        this.ui_design.webview.borrow_mut().set_zoom(1.0);
                                        cx.notify();
                                    }))
                                    .child(format!("{zoom_pct}%")),
                            )
                            .child(
                                div()
                                    .id("design-pane-zoom-in")
                                    .w(px(20.))
                                    .h(px(20.))
                                    .rounded(px(3.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_color(Theme::text_secondary())
                                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                    .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("canvas-zoom-in")))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = ((this.ui_design.preview_zoom + 0.1) * 10.0)
                                            .round()
                                            / 10.0;
                                        let next = next.clamp(0.5, 2.0);
                                        this.ui_design.preview_zoom = next;
                                        this.ui_design.webview.borrow_mut().set_zoom(next as f64);
                                        cx.notify();
                                    }))
                                    .child(glyph(Icon::ZoomIn, Theme::text_secondary())),
                            ),
                    )
                    .child(
                        div()
                            .id("design-pane-device-btn")
                            .px(px(6.))
                            .h(px(24.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if is_mobile {
                                Theme::accent_blue()
                            } else {
                                Theme::border()
                            })
                            .bg(if is_mobile {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_panel()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(4.))
                            .text_size(px(11.))
                            .text_color(if is_mobile {
                                Theme::accent_blue()
                            } else {
                                Theme::text_secondary()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .tooltip(crate::ui::tree_pane::tooltip(if is_mobile {
                                "当前 Mobile，点击切换 Desktop"
                            } else {
                                "当前 Desktop，点击切换 Mobile"
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.ui_design.viewport_preset == "mobile" {
                                    this.ui_design.viewport_preset = "desktop";
                                    this.ui_design.mobile_preview = false;
                                } else {
                                    this.ui_design.viewport_preset = "mobile";
                                    this.ui_design.mobile_preview = true;
                                }
                                this.ui_design.stage_custom_width = None;
                                this.ui_design.stage_custom_height = None;
                                cx.notify();
                            }))
                            .child(device_toggle_icon(is_mobile)),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id("design-pane-more-btn")
                                    .px(px(8.))
                                    .h(px(24.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if any_tool_active {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::border()
                                    })
                                    .bg(if more_open {
                                        Theme::bg_selected()
                                    } else {
                                        Theme::bg_panel()
                                    })
                                    .text_size(px(11.))
                                    .text_color(if any_tool_active {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.ui_design.more_menu_open ^= true;
                                        if this.ui_design.more_menu_open {
                                            this.ui_design.edits_menu_open = false;
                                        }
                                        cx.notify();
                                    }))
                                    .child(if working_count > 0 {
                                        format!("操作 ({working_count})")
                                    } else {
                                        "操作".to_string()
                                    })
                                    .child(icon(if more_open { Icon::Up } else { Icon::Down })),
                            )
                            .when(more_open, |d| {
                                d.child(
                                    gpui::deferred(self.render_design_action_dropdown(
                                        pid.clone(),
                                        file.clone(),
                                        working_count,
                                        cx,
                                    ))
                                    .with_priority(10),
                                )
                            }),
                    );
            }
            let p_ag = pid.clone();
            let edits_open = self.ui_design.edits_menu_open;
            let split_btn_hover = gpui::Rgba {
                r: (Theme::accent_blue().r + 0.07).min(1.0),
                g: (Theme::accent_blue().g + 0.07).min(1.0),
                b: (Theme::accent_blue().b + 0.07).min(1.0),
                a: 1.0,
            };
            right_actions = right_actions.child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .bg(Theme::accent_blue())
                    .child(
                        div()
                            .id("design-pane-agent-btn")
                            .px(px(9.))
                            .h(px(24.))
                            .rounded_l(px(4.))
                            .when(!can_sandbox, |d| d.rounded_r(px(4.)))
                            .text_color(gpui::rgb(0xffffff))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(split_btn_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ui_design.edits_menu_open = false;
                                if !this.ui_design.working_items.is_empty() {
                                    this.save_working_snapshot(
                                        p_ag.clone(),
                                        file.clone(),
                                        uname.clone(),
                                        true,
                                        cx,
                                    );
                                } else {
                                    this.launch_agent_for_component_design(
                                        &p_ag, &uid, &uname, &file, cx,
                                    );
                                }
                                cx.notify();
                            }))
                            .child(labeled(
                                Icon::SendAgent,
                                if working_count > 0 {
                                    crate::tr!("uidesign-send-to-agent", count = working_count)
                                } else {
                                    "Agent".to_string()
                                },
                            )),
                    )
                    .when(can_sandbox, |d| {
                        d.child(div().w(px(1.)).h(px(14.)).bg(gpui::rgba(0xffffff44)))
                            .child(
                                div()
                                    .id("design-pane-edits-btn")
                                    .w(px(22.))
                                    .h(px(24.))
                                    .rounded_r(px(4.))
                                    .when(edits_open, |b| b.bg(split_btn_hover))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(10.5))
                                    .text_color(gpui::rgb(0xffffff))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(split_btn_hover))
                                    .tooltip(crate::ui::tree_pane::tooltip(format!(
                                        "查看修改列表 ({working_count})"
                                    )))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.ui_design.edits_menu_open ^= true;
                                        if this.ui_design.edits_menu_open {
                                            this.ui_design.more_menu_open = false;
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon(if edits_open { Icon::Up } else { Icon::Down })),
                            )
                    })
                    .when(can_sandbox && edits_open, |d| {
                        d.child(
                            gpui::deferred(self.render_design_edits_dropdown(cx))
                                .with_priority(10),
                        )
                    }),
            );
        }
        toolbar = toolbar.child(left_info).child(right_actions);

        // Optional inline Props editor bar
        let props_drawer: Option<gpui::Div> = if self.ui_design.props_editor_open {
            active_comp.as_ref().map(|(_, _, file)| {
                let p_save = pid.clone();
                let f_save = file.clone();
                let p_reset = pid.clone();
                let f_reset = file.clone();
                div()
                    .flex_none()
                    .px(px(14.))
                    .py(px(8.))
                    .border_b_1()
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
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(Theme::text_secondary())
                                    .child(crate::i18n::t("uidesign-props-info")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .id("design-pane-save-props")
                                            .px(px(9.))
                                            .py(px(3.))
                                            .rounded(px(4.))
                                            .bg(Theme::bg_selected())
                                            .text_color(Theme::accent_blue())
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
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
                                                        let pid_c = p_save.clone();
                                                        let file_c = f_save.clone();
                                                        let tx = this.tx.clone();
                                                        let key = format!("{pid_c}:{file_c}");
                                                        this.ui_design
                                                            .live_urls
                                                            .insert(key.clone(), LiveSandboxEntry::Loading);
                                                        std::thread::spawn(move || {
                                                            let res = client
                                                                .save_component_props(&pid_c, &file_c, &val)
                                                                .and_then(|_| {
                                                                    client.preview_component(&pid_c, &file_c)
                                                                })
                                                                .map_err(|e| format!("{e:#}"));
                                                            let _ = tx.send(AsyncMsg::UiDesign(
                                                                UiDesignMsg::ComponentLiveReady(key, res),
                                                            ));
                                                        });
                                                    }
                                                    Ok(_) => {
                                                        this.ui_design.props_error = Some(
                                                            crate::i18n::t("uidesign-invalid-props"),
                                                        );
                                                    }
                                                    Err(e) => {
                                                        this.ui_design.props_error =
                                                            Some(crate::i18n::t_with("uidesign-invalid-json", &[("value", e.to_string())]));
                                                    }
                                                }
                                                cx.notify();
                                            }))
                                            .child(crate::i18n::t("uidesign-save-render")),
                                    )
                                    .child(
                                        div()
                                            .id("design-pane-reset-props")
                                            .px(px(8.))
                                            .py(px(3.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(Theme::border())
                                            .text_color(Theme::text_secondary())
                                            .text_size(px(11.))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(Theme::bg_hover()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.ui_design.props_error = None;
                                                this.ui_design.props_loaded_for = None;
                                                let client = this.client.clone();
                                                let pid_c = p_reset.clone();
                                                let file_c = f_reset.clone();
                                                let tx = this.tx.clone();
                                                let key = format!("{pid_c}:{file_c}");
                                                let props_key = key.clone();
                                                this.ui_design
                                                    .live_urls
                                                    .insert(key.clone(), LiveSandboxEntry::Loading);
                                                std::thread::spawn(move || {
                                                    let _ = client.reset_component_props(&pid_c, &file_c);
                                                    let props_res = client
                                                        .get_component_props(&pid_c, &file_c)
                                                        .map_err(|e| format!("{e:#}"));
                                                    let _ = tx.send(AsyncMsg::UiDesign(
                                                        UiDesignMsg::ComponentPropsLoaded(
                                                            props_key, props_res,
                                                        ),
                                                    ));
                                                    let res = client
                                                        .preview_component(&pid_c, &file_c)
                                                        .map_err(|e| format!("{e:#}"));
                                                    let _ = tx.send(AsyncMsg::UiDesign(
                                                        UiDesignMsg::ComponentLiveReady(key, res),
                                                    ));
                                                });
                                                cx.notify();
                                            }))
                                            .child(crate::i18n::t("uidesign-restore")),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_panel())
                            .px(px(6.))
                            .child(self.ui_design.props_input.clone()),
                    )
                    .when_some(self.ui_design.props_error.clone(), |d, err| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(Theme::accent_red())
                                .child(err),
                        )
                    })
                    .child({
                        // Scenario presets + Route Params + API Mock + Live API calls
                        let p_preset = pid.clone();
                        let f_preset = file.clone();
                        let mut preset_row = div().flex().items_center().gap(px(6.)).flex_wrap();
                        for preset in &self.ui_design.presets {
                            let is_active = self.ui_design.active_preset_id.as_deref()
                                == Some(preset.id.as_str());
                            let pr_clone = preset.clone();
                            let pr_del = preset.id.clone();
                            preset_row = preset_row.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if is_active {
                                        Theme::accent_purple()
                                    } else {
                                        Theme::border()
                                    })
                                    .bg(if is_active {
                                        Theme::accent_purple_dim()
                                    } else {
                                        Theme::bg_panel()
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("preset-apply-{}", preset.id)))
                                            .text_size(px(11.))
                                            .text_color(Theme::text_primary())
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.ui_design.active_preset_id =
                                                    Some(pr_clone.id.clone());
                                                let props_str = serde_json::to_string_pretty(
                                                    &pr_clone.props,
                                                )
                                                .unwrap_or_else(|_| "{}".into());
                                                let route_str = serde_json::to_string_pretty(
                                                    &pr_clone.route_params,
                                                )
                                                .unwrap_or_else(|_| "{}".into());
                                                let mocks_str = serde_json::to_string_pretty(
                                                    &pr_clone.api_mocks,
                                                )
                                                .unwrap_or_else(|_| "[]".into());
                                                this.ui_design.props_input.update(cx, |c, cx| {
                                                    c.set(props_str, cx)
                                                });
                                                this.ui_design
                                                    .route_params_input
                                                    .update(cx, |c, cx| c.set(route_str, cx));
                                                this.ui_design
                                                    .api_mocks_input
                                                    .update(cx, |c, cx| c.set(mocks_str, cx));
                                                this.apply_scenario_to_webview(
                                                    &pr_clone.props,
                                                    &pr_clone.route_params,
                                                    &pr_clone.api_mocks,
                                                );
                                                cx.notify();
                                            }))
                                            .child(preset.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("preset-del-{}", preset.id)))
                                            .text_size(px(10.))
                                            .text_color(Theme::text_muted())
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::accent_red()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let client = this.client.clone();
                                                let tx = this.tx.clone();
                                                let id_c = pr_del.clone();
                                                std::thread::spawn(move || {
                                                    let res = client
                                                        .delete_ui_preset(&id_c)
                                                        .map_err(|e| format!("{e:#}"));
                                                    let _ = tx.send(AsyncMsg::UiDesign(
                                                        UiDesignMsg::PresetDeleted(id_c, res),
                                                    ));
                                                });
                                                cx.notify();
                                            }))
                                            .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("icon-remove"))).child(icon(Icon::Delete)),
                                    ),
                            );
                        }
                        let mut api_log_row = div().flex().items_center().gap(px(6.)).flex_wrap();
                        for (idx, call) in self.ui_design.api_calls.iter().take(6).enumerate() {
                            let url_for_mock = call.url.clone();
                            let method_for_mock = call.method.clone();
                            api_log_row = api_log_row.child(
                                div()
                                    .id(SharedString::from(format!("api-call-mock-{idx}")))
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if call.mocked {
                                        Theme::accent_purple()
                                    } else if call.status >= 400 || call.status == 0 {
                                        Theme::accent_red()
                                    } else {
                                        Theme::border()
                                    })
                                    .bg(Theme::bg_panel())
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_secondary())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let raw = this
                                            .ui_design
                                            .api_mocks_input
                                            .read(cx)
                                            .text
                                            .trim()
                                            .to_string();
                                        let mut rules: Vec<UiApiMockRule> =
                                            serde_json::from_str(&raw).unwrap_or_default();
                                        if !rules.iter().any(|r| r.url_pattern == url_for_mock) {
                                            rules.push(UiApiMockRule {
                                                method: method_for_mock.clone(),
                                                url_pattern: url_for_mock.clone(),
                                                status: 200,
                                                body: serde_json::json!({ "code": 0, "data": [] }),
                                                delay_ms: 0,
                                            });
                                        }
                                        if let Ok(pretty) = serde_json::to_string_pretty(&rules) {
                                            this.ui_design
                                                .api_mocks_input
                                                .update(cx, |c, cx| c.set(pretty, cx));
                                        }
                                        cx.notify();
                                    }))
                                    .child(format!(
                                        "{} {} [{}]{}",
                                        call.method,
                                        call.url.chars().take(36).collect::<String>(),
                                        call.status,
                                        if call.mocked { " Mock" } else { " +Mock" }
                                    )),
                            );
                        }
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .pt(px(4.))
                            .border_t_1()
                            .border_color(Theme::border())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(Theme::text_secondary())
                                                    .child(crate::i18n::t("uidesign-presets")),
                                            )
                                            .child(preset_row),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .w(px(170.))
                                                    .rounded(px(4.))
                                                    .border_1()
                                                    .border_color(Theme::border())
                                                    .bg(Theme::bg_panel())
                                                    .px(px(5.))
                                                    .child(self.ui_design.preset_name_input.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id("design-pane-apply-scenario")
                                                    .px(px(8.))
                                                    .py(px(3.))
                                                    .rounded(px(4.))
                                                    .border_1()
                                                    .border_color(Theme::accent_purple())
                                                    .text_size(px(11.))
                                                    .text_color(Theme::accent_purple())
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let props_v: serde_json::Value =
                                                            serde_json::from_str(
                                                                this.ui_design.props_input.read(cx).text.trim(),
                                                            )
                                                            .unwrap_or_else(|_| serde_json::json!({}));
                                                        let route_v: serde_json::Value =
                                                            serde_json::from_str(
                                                                this.ui_design.route_params_input.read(cx).text.trim(),
                                                            )
                                                            .unwrap_or_else(|_| serde_json::json!({}));
                                                        let mocks_v: Vec<UiApiMockRule> =
                                                            serde_json::from_str(
                                                                this.ui_design.api_mocks_input.read(cx).text.trim(),
                                                            )
                                                            .unwrap_or_default();
                                                        this.apply_scenario_to_webview(
                                                            &props_v, &route_v, &mocks_v,
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child(crate::i18n::t("uidesign-apply-live")),
                                            )
                                            .child(
                                                div()
                                                    .id("design-pane-save-preset")
                                                    .px(px(8.))
                                                    .py(px(3.))
                                                    .rounded(px(4.))
                                                    .bg(Theme::bg_selected())
                                                    .text_size(px(11.))
                                                    .text_color(Theme::accent_blue())
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let name = this
                                                            .ui_design
                                                            .preset_name_input
                                                            .read(cx)
                                                            .text
                                                            .trim()
                                                            .to_string();
                                                        if name.is_empty() {
                                                            this.ui_design.props_error =
                                                                Some(crate::i18n::t("uidesign-scene-required"));
                                                            cx.notify();
                                                            return;
                                                        }
                                                        let props_v: serde_json::Value =
                                                            serde_json::from_str(
                                                                this.ui_design.props_input.read(cx).text.trim(),
                                                            )
                                                            .unwrap_or_else(|_| serde_json::json!({}));
                                                        let route_v: serde_json::Value =
                                                            serde_json::from_str(
                                                                this.ui_design.route_params_input.read(cx).text.trim(),
                                                            )
                                                            .unwrap_or_else(|_| serde_json::json!({}));
                                                        let mocks_v: Vec<UiApiMockRule> =
                                                            serde_json::from_str(
                                                                this.ui_design.api_mocks_input.read(cx).text.trim(),
                                                            )
                                                            .unwrap_or_default();
                                                        let body = serde_json::json!({
                                                            "projectId": p_preset,
                                                            "file": f_preset,
                                                            "name": name,
                                                            "props": props_v,
                                                            "routeParams": route_v,
                                                            "apiMocks": mocks_v,
                                                        });
                                                        let client = this.client.clone();
                                                        let tx = this.tx.clone();
                                                        std::thread::spawn(move || {
                                                            let res = client
                                                                .save_ui_preset(&body)
                                                                .map_err(|e| format!("{e:#}"));
                                                            let _ = tx.send(AsyncMsg::UiDesign(
                                                                UiDesignMsg::PresetSaved(res),
                                                            ));
                                                        });
                                                        cx.notify();
                                                    }))
                                                    .child(crate::i18n::t("uidesign-save-preset")),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(Theme::border())
                                            .bg(Theme::bg_panel())
                                            .px(px(5.))
                                            .child(self.ui_design.route_params_input.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(Theme::border())
                                            .bg(Theme::bg_panel())
                                            .px(px(5.))
                                            .child(self.ui_design.api_mocks_input.clone()),
                                    ),
                            )
                            .when(!self.ui_design.api_calls.is_empty(), |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(Theme::text_muted())
                                                .child(crate::i18n::t("uidesign-api-preview")),
                                        )
                                        .child(api_log_row),
                                )
                            })
                    })
            })
        } else {
            None
        };

        // Main preview canvas (top ~80%)
        let main_stage: AnyElement = match active_comp.clone() {
            None => {
                self.ui_design.webview.borrow_mut().hide();
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .p(px(24.))
                    .text_size(px(12.5))
                    .text_color(Theme::text_muted())
                    .child(crate::i18n::t("uidesign-no-files"))
                    .child(crate::i18n::t("uidesign-switch-module"))
                    .into_any_element()
            }
            Some((_, uname, file)) if !is_previewable_frontend_file(&file) => {
                self.ui_design.webview.borrow_mut().hide();
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .p(px(24.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(format!("{uname}（{file}）")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(Theme::text_muted())
                            .child(crate::i18n::t("uidesign-template")),
                    )
                    .into_any_element()
            }
            Some((_, uname, file)) => {
                let key = format!("{pid}:{file}");
                let live = self.ui_design.live_urls.get(&key);
                let webview_err = self.ui_design.webview.borrow().error().map(str::to_string);
                if let Some(err) = webview_err {
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .p(px(20.))
                        .bg(Theme::bg_canvas())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(640.))
                                .p(px(14.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(Theme::accent_red())
                                .bg(Theme::bg_panel())
                                .text_size(px(12.))
                                .text_color(Theme::accent_red())
                                .child(err),
                        )
                        .into_any_element()
                } else {
                    match live {
                        Some(LiveSandboxEntry::Ready { url, .. }) => {
                            let sep = if url.contains('?') { '&' } else { '?' };
                            let target_url = format!("{url}{sep}lang={}", crate::i18n::lang_tag());
                            let wv_rc = self.ui_design.webview.clone();
                            let blocked = self.has_webview_occluding_overlay();
                            let is_resizing = self.ui_design.stage_resizing.is_some();
                            let custom_w = self.ui_design.stage_custom_width;
                            let custom_h = self.ui_design.stage_custom_height;
                            let last_sz_rc = self.ui_design.stage_last_size.clone();
                            let outer_sz_rc = self.ui_design.stage_outer_size.clone();
                            let outer_bounds_rc = self.ui_design.stage_outer_bounds.clone();
                            let (outer_w, outer_h) = outer_sz_rc.get();
                            let max_stage_w = (outer_w - 36.0).max(120.0);
                            let max_stage_h = (outer_h - 46.0).max(120.0);
                            let effective_w: Option<f32> = custom_w
                                .or(if is_mobile { Some(390.0) } else { None })
                                .map(|w| if outer_w > 80.0 { w.min(max_stage_w) } else { w });
                            let effective_h: Option<f32> = custom_h
                                .map(|h| if outer_h > 80.0 { h.min(max_stage_h) } else { h });
                            let (cur_w, cur_h) = last_sz_rc.get();
                            let disp_w = effective_w.unwrap_or(cur_w).round() as i32;
                            let disp_h = effective_h.unwrap_or(cur_h).round() as i32;

                            let start_resize = |edge: StageResizeEdge| {
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let (iw, ih) = this.ui_design.stage_last_size.get();
                                    let (ow, oh) = this.ui_design.stage_outer_size.get();
                                    let mw = (ow - 36.0).max(120.0);
                                    let mh = (oh - 46.0).max(120.0);
                                    let init_w = this
                                        .ui_design
                                        .stage_custom_width
                                        .or(if this.ui_design.viewport_preset == "mobile" {
                                            Some(390.0)
                                        } else {
                                            None
                                        })
                                        .map(|w| if ow > 80.0 { w.min(mw) } else { w })
                                        .unwrap_or(iw.max(120.0));
                                    let init_h = this
                                        .ui_design
                                        .stage_custom_height
                                        .map(|h| if oh > 80.0 { h.min(mh) } else { h })
                                        .unwrap_or(ih.max(120.0));
                                    this.ui_design.stage_resizing = Some(StageResizeDrag {
                                        edge,
                                        start_x: ev.position.x.into(),
                                        start_y: ev.position.y.into(),
                                        init_w,
                                        init_h,
                                    });
                                    cx.notify();
                                })
                            };

                            let preview_box = div()
                                .when_some(effective_w, |d, w| d.w(px(w)).flex_none())
                                .when(effective_w.is_none(), |d| d.flex_1().min_w_0())
                                .when_some(effective_h, |d, h| d.h(px(h)))
                                .when(effective_h.is_none(), |d| d.h_full())
                                .rounded(px(8.))
                                .overflow_hidden()
                                .border_1()
                                .border_color(if is_resizing {
                                    Theme::accent_blue()
                                } else {
                                    Theme::border()
                                })
                                .bg(gpui::rgb(0xffffff))
                                .child(if is_resizing {
                                    wv_rc.borrow_mut().hide();
                                    div()
                                        .size_full()
                                        .bg(Theme::bg_panel())
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(20.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(Theme::accent_blue())
                                                .child(format!("{disp_w} × {disp_h} px")),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child(crate::i18n::t("uidesign-resize")),
                                        )
                                        .into_any_element()
                                } else {
                                    let last_sz_c = last_sz_rc.clone();
                                    let outer_b_c = outer_bounds_rc.clone();
                                    let dd_b_c = self.ui_design.dropdown_bounds.clone();
                                    let dd_open = more_open || self.ui_design.edits_menu_open;
                                    if !dd_open {
                                        dd_b_c.set(None);
                                    }
                                    canvas(
                                        move |bounds, window, _| {
                                            let clamped = if let Some(ob) = outer_b_c.get() {
                                                let ox1: f32 = ob.origin.x.into();
                                                let oy1: f32 = ob.origin.y.into();
                                                let ox2 = ox1 + f32::from(ob.size.width);
                                                let oy2 = oy1 + f32::from(ob.size.height);
                                                let bx1 = f32::from(bounds.origin.x).max(ox1 + 8.0);
                                                let by1 = f32::from(bounds.origin.y).max(oy1 + 4.0);
                                                let bx2 = (f32::from(bounds.origin.x)
                                                    + f32::from(bounds.size.width))
                                                .min(ox2 - 8.0);
                                                let by2 = (f32::from(bounds.origin.y)
                                                    + f32::from(bounds.size.height))
                                                .min(oy2 - 4.0);
                                                gpui::Bounds {
                                                    origin: gpui::point(px(bx1), px(by1)),
                                                    size: gpui::size(
                                                        px((bx2 - bx1).max(0.0)),
                                                        px((by2 - by1).max(0.0)),
                                                    ),
                                                }
                                            } else {
                                                bounds
                                            };
                                            last_sz_c.set((
                                                clamped.size.width.into(),
                                                clamped.size.height.into(),
                                            ));
                                            if blocked {
                                                wv_rc.borrow_mut().hide();
                                            } else {
                                                let cutout = if dd_open { dd_b_c.get() } else { None };
                                                let mut wv = wv_rc.borrow_mut();
                                                wv.sync(window, &target_url, clamped, cutout);
                                                wv.set_zoom(preview_zoom as f64);
                                            }
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .size_full()
                                    .into_any_element()
                                });

                            let left_handle = div()
                                .id("design-stage-resize-left")
                                .w(px(10.))
                                .flex_none()
                                .cursor_col_resize()
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    start_resize(StageResizeEdge::Left),
                                )
                                .child(
                                    div()
                                        .w(px(3.))
                                        .h(px(36.))
                                        .rounded(px(2.))
                                        .bg(Theme::border()),
                                );

                            let right_handle = div()
                                .id("design-stage-resize-right")
                                .w(px(10.))
                                .flex_none()
                                .cursor_col_resize()
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    start_resize(StageResizeEdge::Right),
                                )
                                .child(
                                    div()
                                        .w(px(3.))
                                        .h(px(36.))
                                        .rounded(px(2.))
                                        .bg(Theme::border()),
                                );

                            let bottom_handle_row = div()
                                .h(px(10.))
                                .w_full()
                                .flex_none()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .id("design-stage-resize-bl")
                                        .w(px(14.))
                                        .h_full()
                                        .cursor_nesw_resize()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            start_resize(StageResizeEdge::BottomLeft),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("design-stage-resize-bottom")
                                        .flex_1()
                                        .h_full()
                                        .cursor_row_resize()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            start_resize(StageResizeEdge::Bottom),
                                        )
                                        .child(
                                            div()
                                                .w(px(40.))
                                                .h(px(3.))
                                                .rounded(px(2.))
                                                .bg(Theme::border()),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("design-stage-resize-br")
                                        .w(px(14.))
                                        .h_full()
                                        .cursor_nwse_resize()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            start_resize(StageResizeEdge::BottomRight),
                                        ),
                                );

                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_hidden()
                                .px(px(8.))
                                .pt(px(4.))
                                .pb(px(4.))
                                .bg(Theme::bg_stage())
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_start()
                                .child(
                                    canvas(
                                        move |bounds, _, _| {
                                            outer_bounds_rc.set(Some(bounds));
                                            outer_sz_rc.set((
                                                bounds.size.width.into(),
                                                bounds.size.height.into(),
                                            ));
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                                .child(
                                    div()
                                        .when_some(effective_w, |d, w| d.w(px(w + 20.0)))
                                        .when(effective_w.is_none(), |d| d.w_full())
                                        .when_some(effective_h, |d, h| d.h(px(h + 10.0)))
                                        .when(effective_h.is_none(), |d| d.flex_1().min_h_0())
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .child(
                                            div()
                                                .w_full()
                                                .when_some(effective_h, |d, h| d.h(px(h)))
                                                .when(effective_h.is_none(), |d| {
                                                    d.flex_1().min_h_0()
                                                })
                                                .flex()
                                                .items_stretch()
                                                .justify_center()
                                                .child(left_handle)
                                                .child(preview_box)
                                                .child(right_handle),
                                        )
                                        .child(bottom_handle_row),
                                )
                                .into_any_element()
                        }
                        Some(LiveSandboxEntry::Loading) => {
                            self.ui_design.webview.borrow_mut().hide();
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .bg(Theme::bg_stage())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.))
                                .text_color(Theme::text_muted())
                                .child(crate::i18n::t_with("uidesign-live-start", &[("value", uname.to_string())]))
                                .into_any_element()
                        }
                        Some(LiveSandboxEntry::Error(err)) => {
                            self.ui_design.webview.borrow_mut().hide();
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .p(px(20.))
                                .bg(Theme::bg_stage())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .max_w(px(640.))
                                        .p(px(14.))
                                        .rounded(px(8.))
                                        .border_1()
                                        .border_color(Theme::accent_red())
                                        .bg(Theme::bg_panel())
                                        .text_size(px(12.))
                                        .text_color(Theme::accent_red())
                                        .child(crate::i18n::t_with("uidesign-live-error", &[("value", err.to_string())])),
                                )
                                .into_any_element()
                        }
                        None => {
                            self.ui_design.webview.borrow_mut().hide();
                            let p_go = pid.clone();
                            let f_go = file.clone();
                            div()
                                .id("design-pane-stage-start")
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .bg(Theme::bg_stage())
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.request_live_sandbox(p_go.clone(), f_go.clone(), false);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .px(px(14.))
                                        .py(px(8.))
                                        .rounded(px(6.))
                                        .bg(Theme::bg_selected())
                                        .text_color(Theme::accent_blue())
                                        .text_size(px(12.5))
                                        .child(labeled(Icon::Play,crate::i18n::t_with("uidesign-live-preview", &[("value", uname.to_string())]))),
                                )
                                .into_any_element()
                        }
                    }
                }
            }
        };

        // Bottom component switcher strip (1 horizontal row)
        let active_uid = active_comp.as_ref().map(|(id, _, _)| id.as_str());
        let mut strip_row = div()
            .id("design-pane-component-strip")
            .flex()
            .items_center()
            .gap(px(8.))
            .overflow_x_scroll()
            .flex_1()
            .min_w_0();

        if comps.is_empty() {
            strip_row = strip_row.child(
                div()
                    .text_size(px(11.5))
                    .text_color(Theme::text_muted())
                    .child(crate::i18n::t("uidesign-no-options")),
            );
        } else {
            for (uid, uname, ufile) in comps {
                let selected = active_uid == Some(uid.as_str());
                let uid_c = uid.clone();
                let ufile_c = ufile.clone();
                let ext_tag = ufile
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_uppercase();
                strip_row = strip_row.child(
                    div()
                        .id(SharedString::from(format!("design-strip-{uid}")))
                        .flex_none()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if selected {
                            Theme::accent_blue()
                        } else {
                            Theme::border()
                        })
                        .bg(if selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_card()
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_design_unit(uid_c.clone(), ufile_c.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(if selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if selected {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_primary()
                                })
                                .child(uname),
                        )
                        .child(
                            div()
                                .px(px(4.))
                                .py(px(1.))
                                .rounded(px(3.))
                                .bg(Theme::bg_panel_header())
                                .text_size(px(9.5))
                                .text_color(Theme::text_muted())
                                .child(ext_tag),
                        ),
                );
            }
        }

        let bottom_strip = div()
            .flex_none()
            .h(px(52.))
            .px(px(14.))
            .border_t_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel())
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(Theme::text_secondary())
                    .child(if using_project_fallback {
                        crate::i18n::t("uidesign-project-components")
                    } else {
                        crate::i18n::t("uidesign-module-components")
                    }),
            )
            .child(strip_row);

        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(Theme::bg_panel())
            .child(toolbar)
            .when_some(props_drawer, |d, drawer| d.child(drawer))
            .child(main_stage)
            .child(bottom_strip)
            .into_any_element()
    }

    pub(super) fn render_preview_lightbox(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (pid, file, title) = self.ui_design.lightbox.as_ref()?.clone();
        let mobile = self.ui_design.mobile_preview;
        let key = shot_cache_key(&pid, &file, mobile);
        let shot = self.ui_design.shots.get(&key);

        let pid_vp = pid.clone();
        let file_vp = file.clone();
        let pid_ref = pid.clone();
        let file_ref = file.clone();
        let pid_ext = pid.clone();
        let file_ext = file.clone();

        let body: AnyElement = match shot {
            Some(ComponentShotEntry::Ready { image_path, .. }) => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(px(8.))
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
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(Theme::text_muted())
                .child(crate::i18n::t("uidesign-hd-preview"))
                .into_any_element(),
            Some(ComponentShotEntry::Error(err)) => div()
                .p(px(14.))
                .rounded(px(8.))
                .border_1()
                .border_color(Theme::accent_red())
                .text_size(px(12.))
                .text_color(Theme::accent_red())
                .child(err.clone())
                .into_any_element(),
            None => div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(Theme::text_muted())
                .child(crate::i18n::t("uidesign-no-image"))
                .into_any_element(),
        };

        Some(
            div()
                .id("ui-preview-lightbox-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui::rgba(0x000000aa))
                .flex()
                .items_center()
                .justify_center()
                .p(px(32.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.ui_design.lightbox = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("ui-preview-lightbox-dialog")
                        .w(px(960.))
                        .h(px(680.))
                        .max_w_full()
                        .max_h_full()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(Theme::border_strong())
                        .bg(Theme::bg_panel())
                        .shadow_lg()
                        .p(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(Theme::text_primary())
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.))
                                                .text_color(Theme::text_muted())
                                                .child(file),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .id("lb-vp-toggle")
                                                .px(px(8.))
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .border_1()
                                                .border_color(Theme::border())
                                                .cursor_pointer()
                                                .text_size(px(11.))
                                                .text_color(Theme::text_secondary())
                                                .hover(|s| s.bg(Theme::bg_hover()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.ui_design.mobile_preview ^= true;
                                                    let m = this.ui_design.mobile_preview;
                                                    this.request_component_screenshot(
                                                        pid_vp.clone(),
                                                        file_vp.clone(),
                                                        m,
                                                        false,
                                                    );
                                                    cx.notify();
                                                }))
                                                .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("icon-device")))
                                                .child(device_toggle_icon(mobile)),
                                        )
                                        .child(
                                            div()
                                                .id("lb-refresh")
                                                .px(px(8.))
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .border_1()
                                                .border_color(Theme::border())
                                                .cursor_pointer()
                                                .text_size(px(11.))
                                                .text_color(Theme::text_secondary())
                                                .hover(|s| s.bg(Theme::bg_hover()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let m = this.ui_design.mobile_preview;
                                                    this.request_component_screenshot(
                                                        pid_ref.clone(),
                                                        file_ref.clone(),
                                                        m,
                                                        true,
                                                    );
                                                    cx.notify();
                                                }))
                                                .child(labeled(Icon::Refresh, crate::i18n::t("uidesign-refresh"))),
                                        )
                                        .child(
                                            div()
                                                .id("lb-interactive")
                                                .px(px(8.))
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .bg(Theme::bg_selected())
                                                .text_color(Theme::accent_blue())
                                                .cursor_pointer()
                                                .text_size(px(11.))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.trigger_component_preview(
                                                        pid_ext.clone(),
                                                        file_ext.clone(),
                                                    );
                                                    cx.notify();
                                                }))
                                                .child(labeled(Icon::External, crate::i18n::t("uidesign-debug"))),
                                        )
                                        .child(
                                            div()
                                                .id("lb-close")
                                                .px(px(8.))
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .text_size(px(12.))
                                                .text_color(Theme::text_muted())
                                                .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.ui_design.lightbox = None;
                                                    cx.notify();
                                                }))
                                                .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("common-close")))
                                                .child(icon(Icon::Close)),
                                        ),
                                ),
                        )
                        .child(body),
                )
                .into_any_element(),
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
            return specs::hint(crate::i18n::t("uidesign-loading-detail")).p(px(12.)).into_any_element();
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

        let status_chip = |value: &'static str, label: String| {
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
                    .child(crate::i18n::t("uidesign-unbound")),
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
                        .child(crate::i18n::t("uidesign-scan-first")),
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
                            .child(crate::i18n::t_with("uidesign-bound-unit", &[(
                                "name",
                                design.target_unit_name.clone().unwrap_or_else(|| crate::i18n::t("uidesign-unbound")),
                            )])),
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
                        .child(crate::i18n::t("uidesign-no-comments")),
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
                                                    .child(if pin.resolved { crate::i18n::t("uidesign-resolved") } else { crate::i18n::t("uidesign-resolve") }),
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
                                                    .child(crate::i18n::t("uidesign-delete")),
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
                        .child(crate::i18n::t("uidesign-no-versions")),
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
                                    .child(labeled(Icon::External, crate::i18n::t("uidesign-preview"))),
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
                            .child(crate::i18n::t("uidesign-delete")),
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
                            .child(labeled(Icon::External, crate::i18n::t("uidesign-interactive"))),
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
                            .child(labeled(Icon::Sparkles, crate::i18n::t("uidesign-agent"))),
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
                            .child(crate::i18n::t("uidesign-status")),
                    )
                    .child(status_chip("draft", crate::i18n::t("uidesign-draft")))
                    .child(status_chip("approved", crate::i18n::t("uidesign-approved")))
                    .child(status_chip("synced", crate::i18n::t("uidesign-synced"))),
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
                            .child(crate::i18n::t("uidesign-binding")),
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
                            .child(crate::i18n::t("uidesign-external")),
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
                                    .child(crate::i18n::t("uidesign-save")),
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
                            .child(crate::i18n::t("uidesign-versions")),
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
                            .child(crate::i18n::t_with("uidesign-comments", &[("value", design.total_pin_count.to_string())])),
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
                                    .child(crate::i18n::t("uidesign-add")),
                            ),
                    )
                    .child(pins_box),
            )
            .into_any_element()
    }

    fn render_ui_design_create_form(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let kind_btn = |value: &'static str, label: String| {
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

        let source_btn = |value: &'static str, label: String| {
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
                            .child(crate::i18n::t_with("uidesign-optional-binding", &[(
                                "selection",
                                self.ui_design.draft_unit_name.as_ref()
                                    .map(|name| crate::i18n::t_with("uidesign-selected", &[("value", name.clone())]))
                                    .unwrap_or_default(),
                            )])),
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
                            .child(labeled(Icon::Sparkles, crate::i18n::t("uidesign-new"))),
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
                            .child(crate::i18n::t("uidesign-cancel")),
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
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child(crate::i18n::t("uidesign-name")))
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
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child(crate::i18n::t("uidesign-type")))
                    .child(kind_btn("page", crate::i18n::t("uidesign-page")))
                    .child(kind_btn("component", crate::i18n::t("uidesign-component"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child(crate::i18n::t("uidesign-source")))
                    .child(source_btn("prototype", crate::i18n::t("uidesign-ai")))
                    .child(source_btn("external_link", crate::i18n::t("uidesign-figma")))
                    .child(source_btn("image", crate::i18n::t("uidesign-image"))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child(crate::i18n::t("uidesign-optional-link")))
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
                    .child(div().text_size(px(11.5)).text_color(Theme::text_secondary()).child(crate::i18n::t("uidesign-project")))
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
                    .child(if self.ui_design.busy { crate::i18n::t("uidesign-creating") } else { crate::i18n::t("uidesign-create") }),
            )
            .into_any_element()
    }
}
