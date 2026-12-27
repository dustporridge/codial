mod agent;
use super::composer::Composer;
use gpui::AppContext;
mod modules;
mod ui_design;
mod workbench;
mod explorer;
mod code_view;
use explorer::DirectoryMode;
mod business_domains;
mod canvas_tab;
mod chrome;
mod sidebar_tree;
mod specs;
mod documents;
mod knowledge;
mod collaboration;
use crate::{
    api::{
        CodialClient, ServerEvent, try_launch_local_server,
        types::{
            FactsSnapshot, HealthResponse, RelationView, UnitDetail, WorkspaceInfo, WorkspaceRecord,
        },
    },
    domain::project_tree::{TreeProjectBranch, build_project_tree},
    layout::pane::{PaneGroup, PaneLayout, PaneNode, SplitAxis, TabKind},
    theme::Theme,
    ui::{
        canvas_pane::{
            CanvasNodeMode, CanvasViewport, enrich_interface_methods,
            layout_relation_view_filtered, partition_node_fields, partition_node_methods,
        },
        inspector_pane::render_inspector_body,
        tree_pane::{self as tree, InterfacePopoverState},
    },
};
use gpui::{
    AnyElement, Bounds, Context, ElementId, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels,
    Point, Render, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, point,
    prelude::FluentBuilder, px,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

enum AsyncMsg {
    DirectorySubmitted(Result<(), String>),
    Note(u64, knowledge::NoteSlot, u64, Result<serde_json::Value, String>),
    Link(u64, collaboration::Update),
    Specs((u64, u64), &'static str, Result<serde_json::Value,String>),
    UiDesign(ui_design::UiDesignMsg),
    CodeView(code_view::CodeViewMsg),
    Agent(u64, agent::Update),
    InitialLoaded(u64, Result<BootstrapData, String>),
    RelationLoaded {
        generation: u64,
        center_id: String,
        result: Result<RelationView, String>,
    },
    DetailLoaded {
        generation: u64,
        unit_id: String,
        result: Result<UnitDetail, String>,
    },
    WorkspaceSwitched(Result<(), String>),
    WorkspaceMutated(Result<String, String>),
    ProjectMutated(Result<String, String>),
    DirectoryPicked(Result<Option<String>, String>),
    ServerLaunched(Result<String, String>),
    Sse(ServerEvent),
}

struct BootstrapData {
    health: HealthResponse,
    workspace: WorkspaceInfo,
    workspaces: Vec<WorkspaceRecord>,
    facts: FactsSnapshot,
    sync_state: serde_json::Value,
    ui_designs: Vec<crate::api::types::UiDesignSummary>,
}

struct SplitResize {
    path: Vec<bool>,
    axis: SplitAxis,
    start_pos: f32,
    initial_ratio: f32,
    container_span: f32,
}

fn split_ratio_mut<'a>(mut node: &'a mut PaneNode, path: &[bool]) -> Option<&'a mut f32> {
    for &go_second in path {
        match node {
            PaneNode::Split { first, second, .. } => {
                node = if go_second { second } else { first };
            }
            PaneNode::Leaf(_) => return None,
        }
    }
    match node {
        PaneNode::Split { ratio, .. } => Some(ratio),
        PaneNode::Leaf(_) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CanvasSidePane {
    Design,
    Spec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModePickerMenu {
    Spec,
    Design,
}

#[derive(Debug, Clone)]
pub(super) struct SpecModeState {
    pub(super) project_ids: Vec<String>,
    pub(super) prev_left_collapsed: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ModeTransition {
    pub(super) started_at: std::time::Instant,
    pub(super) duration_ms: f32,
    pub(super) from_left_w: f32,
    pub(super) to_left_w: f32,
    pub(super) from_side_ratio: f32,
    pub(super) to_side_ratio: f32,
    pub(super) exiting_pane: Option<CanvasSidePane>,
}

pub struct CodialApp {
    linked: collaboration::Linked,
    specs: specs::Manager,
    notes: knowledge::Notes,
    inspector_note: knowledge::Notes,
    inspector_drafts: HashMap<String, knowledge::Notes>,
    domains: business_domains::Browser,
    board: workbench::State,
    ui_design: ui_design::UiDesignState,
    agent: agent::Agent,
    agent_epoch: u64,
    composer: gpui::Entity<Composer>,
    session_filter: gpui::Entity<Composer>,
    session_title: gpui::Entity<Composer>,
    client: CodialClient,
    tx: mpsc::Sender<AsyncMsg>,
    sse_stop: Arc<AtomicBool>,

    // Server & workspace state
    generation: u64,
    refresh_id: u64,
    selected_feature: Option<String>,
    inspected: Option<String>,
    tree_scroll: gpui::ScrollHandle,
    tree_anchor: gpui::ScrollAnchor,
    reveal_target: Option<String>,
    left_sidebar_width: f32,
    left_sidebar_collapsed: bool,
    left_resizing: Option<(f32, f32)>,
    mode_picker_menu: Option<ModePickerMenu>,
    node_mode_dropdown_tab: Option<u64>,
    spec_picker_selection: Vec<String>,
    design_picker_selection: Vec<String>,
    mode_dir_expanded_projects: std::collections::HashSet<String>,
    spec_mode: Option<SpecModeState>,
    mode_transition: Option<ModeTransition>,
    canvas_side_pane: Option<CanvasSidePane>,
    canvas_inspector_open: bool,
    canvas_inspector_width: f32,
    canvas_design_ratio: f32,
    canvas_spec_ratio: f32,
    canvas_side_resizing: Option<(f32, f32, bool)>,
    canvas_center_width: std::rc::Rc<std::cell::Cell<f32>>,
    sidebar_width: f32,
    sidebar_collapsed: bool,
    pane_add_menu: Option<u64>,
    resizing: Option<SplitResize>,
    connected: bool,
    loading: bool,
    status_message: String,
    health: Option<HealthResponse>,
    workspace: Option<WorkspaceInfo>,
    workspaces: Vec<WorkspaceRecord>,
    workspace_menu_open: bool,
    locale_menu_open: bool,
    project_context_menu: Option<(String, String, gpui::Point<gpui::Pixels>)>,
    directory_mode: Option<DirectoryMode>,
    directory_busy: bool,
    directory_error: Option<String>,
    directory_path: gpui::Entity<Composer>,
    directory_name: gpui::Entity<Composer>,

    // Facts & project tree
    facts: FactsSnapshot,
    sync_state: serde_json::Value,
    tree: Vec<TreeProjectBranch>,
    expanded_nodes: HashSet<String>,
    selected_node_id: Option<String>,
    interface_popover: Option<InterfacePopoverState>,

    // Relations & inspector cache
    relations_cache: HashMap<String, RelationView>,
    relations_loading: HashSet<String>,
    unit_detail_cache: HashMap<String, UnitDetail>,
    code_view: code_view::CodeViewState,

    // Split panes & canvas viewport
    layout: PaneLayout,
    canvas_viewports: HashMap<u64, CanvasViewport>,
    canvas_prefs: CanvasPrefs,
    dragging_canvas: Option<(u64, Point<Pixels>, f32, f32)>,
    canvas_counter: usize,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CanvasPrefs {
    #[serde(default)]
    canvas_mode: CanvasNodeMode,
    #[serde(default = "default_canvas_show_data")]
    show_data: bool,
    #[serde(default)]
    show_support: bool,
}

fn default_canvas_show_data() -> bool {
    true
}

impl Default for CanvasPrefs {
    fn default() -> Self {
        Self {
            canvas_mode: CanvasNodeMode::Standard,
            show_data: true,
            show_support: false,
        }
    }
}

fn canvas_prefs_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::PathBuf::from(home).join(".codial").join("desktop-canvas-prefs.json"))
}

fn load_canvas_prefs() -> CanvasPrefs {
    let Some(path) = canvas_prefs_path() else {
        return CanvasPrefs::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_canvas_prefs(prefs: &CanvasPrefs) {
    let Some(path) = canvas_prefs_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(path, json);
    }
}

pub(super) fn canvas_icon_fit(ic: gpui::Rgba) -> gpui::Div {
    div()
        .relative()
        .w(px(12.0))
        .h(px(12.0))
        .child(
            div()
                .absolute()
                .left(px(1.0))
                .top(px(1.0))
                .w(px(3.5))
                .h(px(3.5))
                .border_t_1()
                .border_l_1()
                .border_color(ic),
        )
        .child(
            div()
                .absolute()
                .right(px(1.0))
                .top(px(1.0))
                .w(px(3.5))
                .h(px(3.5))
                .border_t_1()
                .border_r_1()
                .border_color(ic),
        )
        .child(
            div()
                .absolute()
                .left(px(1.0))
                .bottom(px(1.0))
                .w(px(3.5))
                .h(px(3.5))
                .border_b_1()
                .border_l_1()
                .border_color(ic),
        )
        .child(
            div()
                .absolute()
                .right(px(1.0))
                .bottom(px(1.0))
                .w(px(3.5))
                .h(px(3.5))
                .border_b_1()
                .border_r_1()
                .border_color(ic),
        )
}

pub(super) fn canvas_icon_minus(ic: gpui::Rgba) -> gpui::Div {
    div().relative().w(px(11.0)).h(px(11.0)).child(
        div()
            .absolute()
            .left(px(1.5))
            .top(px(4.75))
            .w(px(8.0))
            .h(px(1.5))
            .rounded(px(0.5))
            .bg(ic),
    )
}

pub(super) fn canvas_icon_plus(ic: gpui::Rgba) -> gpui::Div {
    div()
        .relative()
        .w(px(11.0))
        .h(px(11.0))
        .child(
            div()
                .absolute()
                .left(px(1.5))
                .top(px(4.75))
                .w(px(8.0))
                .h(px(1.5))
                .rounded(px(0.5))
                .bg(ic),
        )
        .child(
            div()
                .absolute()
                .left(px(4.75))
                .top(px(1.5))
                .w(px(1.5))
                .h(px(8.0))
                .rounded(px(0.5))
                .bg(ic),
        )
}

impl Drop for CodialApp {
    fn drop(&mut self) {
        self.sse_stop.store(true, Ordering::Relaxed);
    }
}

impl CodialApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let client = CodialClient::from_env();
        let (tx, rx) = mpsc::channel::<AsyncMsg>();
        let sse_stop = Arc::new(AtomicBool::new(false));

        // Forward SSE events into the same channel
        let sse_rx = client.spawn_sse_listener(sse_stop.clone());
        let tx_sse = tx.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = sse_rx.recv() {
                if tx_sse.send(AsyncMsg::Sse(ev)).is_err() {
                    break;
                }
            }
        });

        // Bridge background channel messages onto the GPUI UI thread
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                if crate::ui::webview::is_webview_busy() {
                    continue;
                }
                let mut batch = Vec::new();
                while let Ok(msg) = rx.try_recv() {
                    batch.push(msg);
                }
                if batch.is_empty() {
                    continue;
                }
                let updated = this.update(cx, |app, cx| {
                    for msg in batch {
                        app.handle_async_msg(msg, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let tree_scroll = gpui::ScrollHandle::new();
        let composer = cx.new(Composer::chat);
        let directory_path = cx.new(|cx| {
            Composer::field(
                String::new(),
                "输入绝对路径或浏览本地目录…",
                32.0,
                cx,
            )
        });
        let directory_name = cx.new(|cx| {
            Composer::field(
                String::new(),
                "输入名称…",
                32.0,
                cx,
            )
        });
        cx.subscribe(&composer, |this, _, _: &super::composer::Submit, cx| {
            this.submit_agent(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&composer, |this, _, cx| {
            this.agent.slash_index = 0;
            cx.notify();
        })
        .detach();
        let ui_design = ui_design::UiDesignState::new(cx);
        let session_filter = cx.new(|cx| Composer::field(String::new(), "搜索会话、Agent 或 ID", 30., cx));
        cx.observe(&session_filter, |_, _, cx| cx.notify()).detach();
        let session_title = cx.new(|cx| Composer::field(String::new(), "会话名称", 30., cx));
        let mut app = Self {
            session_filter,
            session_title,
            agent: Default::default(),
            agent_epoch: 0,
            composer,
            ui_design,
            inspected: None,
            tree_anchor: gpui::ScrollAnchor::for_handle(tree_scroll.clone()),
            tree_scroll,
            reveal_target: None,
            left_sidebar_width: 180.,
            left_sidebar_collapsed: false,
            left_resizing: None,
            mode_picker_menu: None,
            node_mode_dropdown_tab: None,
            spec_picker_selection: Vec::new(),
            design_picker_selection: Vec::new(),
            mode_dir_expanded_projects: std::collections::HashSet::new(),
            spec_mode: None,
            mode_transition: None,
            canvas_side_pane: None,
            canvas_inspector_open: false,
            canvas_inspector_width: 280.,
            canvas_design_ratio: 0.84,
            canvas_spec_ratio: 0.84,
            canvas_side_resizing: None,
            canvas_center_width: std::rc::Rc::new(std::cell::Cell::new(960.)),
            sidebar_width: 340.,
            sidebar_collapsed: false,
            pane_add_menu: None,
            resizing: None,
            client,
            tx,
            sse_stop,
            generation: 0,
            refresh_id: 0,
            linked: Default::default(),
            specs: Default::default(),
            notes: Default::default(),
            inspector_note: Default::default(),
            inspector_drafts: Default::default(),
            domains: Default::default(),
            board: Default::default(),
            selected_feature: None,
            connected: false,
            loading: true,
            status_message: "正在连接本机 codial-server…".into(),
            health: None,
            workspace: None,
            workspaces: Vec::new(),
            workspace_menu_open: false,
            locale_menu_open: false,
            project_context_menu: None,
            directory_mode: None,
            directory_busy: false,
            directory_error: None,
            directory_path,
            directory_name,
            facts: FactsSnapshot::default(),
            sync_state: serde_json::Value::Null,
            tree: Vec::new(),
            expanded_nodes: HashSet::new(),
            selected_node_id: None,
            interface_popover: None,
            relations_cache: HashMap::new(),
            relations_loading: HashSet::new(),
            unit_detail_cache: HashMap::new(),
            code_view: code_view::CodeViewState::default(),
            layout: PaneLayout::default_workbench(),
            canvas_viewports: HashMap::new(),
            canvas_prefs: load_canvas_prefs(),
            dragging_canvas: None,
            canvas_counter: 1,
        };
        app.board.mode = app.canvas_prefs.canvas_mode;
        app.trigger_refresh();
        app
    }

    pub(super) fn default_viewport(&self) -> CanvasViewport {
        CanvasViewport {
            filter: crate::ui::canvas_pane::CanvasDisplayFilter {
                mode: self.canvas_prefs.canvas_mode,
                show_data: self.canvas_prefs.show_data,
                show_support: self.canvas_prefs.show_support,
            },
            ..CanvasViewport::default()
        }
    }

    fn viewport_for(&self, tab_id: u64) -> CanvasViewport {
        self.canvas_viewports
            .get(&tab_id)
            .cloned()
            .unwrap_or_else(|| self.default_viewport())
    }

    pub(super) fn viewport_mut(&mut self, tab_id: u64) -> &mut CanvasViewport {
        let default = self.default_viewport();
        self.canvas_viewports.entry(tab_id).or_insert(default)
    }

    /// Unify 精简/标准/完整 mode across project classification, business modules, and workbench.
    pub(super) fn set_workbench_mode(&mut self, mode: CanvasNodeMode, _tab: u64) {
        self.canvas_prefs.canvas_mode = mode;
        save_canvas_prefs(&self.canvas_prefs);
        self.board.set_mode(mode);
        for v in self.canvas_viewports.values_mut() {
            v.filter.mode = mode;
            v.initialized = false;
        }
    }

    fn trigger_refresh(&mut self) {
        self.refresh_id += 1;
        let refresh_id = self.refresh_id;
        self.loading = true;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<BootstrapData> {
                let health = client.health()?;
                let workspace = client.workspace()?;
                let workspaces = client.workspaces().unwrap_or_default();
                let facts = client.facts()?;
                let sync_state = client.sync_state().unwrap_or(serde_json::Value::Null);
                let ui_designs = client.ui_designs().unwrap_or_default();
                Ok(BootstrapData {
                    health,
                    workspace,
                    workspaces,
                    facts,
                    sync_state,
                    ui_designs,
                })
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::InitialLoaded(refresh_id, res));
        });
    }

    fn trigger_switch_workspace(&mut self, path: String) {
        if self.directory_busy { return; }
        self.directory_busy = true;
        self.workspace_menu_open = false;
        self.project_context_menu = None;
        self.loading = true;
        self.status_message = format!("正在切换工作区: {path}");
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .switch_workspace(&path)
                .map(|_| ())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::WorkspaceSwitched(res));
        });
    }

    fn trigger_remove_workspace(&mut self, id: String, path: String) {
        self.workspace_menu_open = false;
        self.loading = true;
        self.status_message = format!("正在移除工作区: {path}");
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .remove_workspace(&id, &path)
                .map(|_| "已移除工作区".to_string())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::WorkspaceMutated(res));
        });
    }

    fn trigger_pick_directory(&mut self) {
        self.directory_busy = true;
        self.directory_error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client.pick_directory().map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::DirectoryPicked(res));
        });
    }

    fn trigger_remove_project(&mut self, id: String, name: String) {
        self.project_context_menu = None;
        self.loading = true;
        self.status_message = format!("正在移除工程: {name}");
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .remove_project(&id)
                .map(|_| format!("已移除工程: {name}"))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::ProjectMutated(res));
        });
    }

    fn trigger_launch_server(&mut self) {
        self.status_message = "正在尝试启动本机 codial-server…".into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = try_launch_local_server().map_err(|e| format!("{e:#}"));
            if res.is_ok() {
                std::thread::sleep(Duration::from_millis(1200));
            }
            let _ = tx.send(AsyncMsg::ServerLaunched(res));
        });
    }

    fn fetch_relations_if_needed(&mut self, center_id: &str) {
        if center_id.starts_with("project:")
            || self.relations_cache.contains_key(center_id)
            || self.relations_loading.contains(center_id)
        {
            return;
        }
        if let Some(view) = center_id
            .strip_prefix("module:")
            .and_then(|id| crate::domain::module_view::source_projection(&self.facts, id))
        {
            self.relations_cache.insert(center_id.to_owned(), view);
            return;
        }
        self.relations_loading.insert(center_id.to_string());
        let client = self.client.clone();
        let tx = self.tx.clone();
        let generation = self.generation;
        let id = center_id.to_string();
        std::thread::spawn(move || {
            let result = client.relations(&id).map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::RelationLoaded {
                generation,
                center_id: id,
                result,
            });
        });
    }

    fn fetch_detail_if_needed(&mut self, unit_id: &str) {
        let base_unit_id = unit_id.split('#').next().unwrap_or(unit_id);
        if self.unit_detail_cache.contains_key(base_unit_id) {
            return;
        }
        let client = self.client.clone();
        let tx = self.tx.clone();
        let generation = self.generation;
        let id = base_unit_id.to_string();
        std::thread::spawn(move || {
            let result = client.unit_detail(&id).map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::DetailLoaded {
                generation,
                unit_id: id,
                result,
            });
        });
    }

    fn sync_selection(&mut self) {
        if self.layout.workbench_active() {
            let target = self.board.inspector_target();
            self.selected_node_id = target.map(|(id, _)| format!("module:{id}"));
            self.selected_feature = target.and_then(|(_, feature)| feature.map(str::to_owned));
            self.inspected = None;
        } else if let Some((tab, center)) = self.layout.active_canvas() {
            self.selected_node_id = center.map(str::to_owned);
            self.selected_feature = self
                .canvas_viewports
                .get(&tab)
                .and_then(|v| v.feature.clone());
            self.inspected = self
                .selected_node_id
                .clone()
                .filter(|s| !s.starts_with("module:") && !s.starts_with("project:"));
        }
    }

    fn select_node(&mut self, node_id: String, title: String) {
        self.inspected = None;
        self.selected_feature = None;
        self.interface_popover = None;
        self.selected_node_id = Some(node_id.clone());
        if let Some(tab) = self.layout.focus_canvas_center(node_id.clone(), title) {
            self.canvas_viewports.remove(&tab);
        }
        self.fetch_relations_if_needed(&node_id);
        let detail_id = self
            .facts
            .functional_chains
            .iter()
            .find(|f| f.id == node_id)
            .map(|f| f.anchor_unit_id.clone())
            .unwrap_or(node_id);
        self.inspected = Some(detail_id.clone());
        self.fetch_detail_if_needed(&detail_id);
    }

    pub(super) fn toggle_canvas_inspector(&mut self) {
        self.canvas_inspector_open = !self.canvas_inspector_open;
    }

    pub(super) fn open_canvas_inspector(&mut self) {
        self.canvas_inspector_open = true;
    }

    pub(super) fn wrap_canvas_with_inspector(
        &self,
        tab_id: u64,
        canvas_el: gpui::AnyElement,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !self.canvas_inspector_open {
            return canvas_el;
        }
        let center_w_rc = self.canvas_center_width.clone();
        let max_w = (self.canvas_center_width.get() - 220.0)
            .max(240.0)
            .min(480.0);
        let w = self.canvas_inspector_width.clamp(220.0, max_w);
        div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_row()
            .overflow_hidden()
            .child(
                canvas(
                    move |b, _, _| center_w_rc.set(b.size.width.into()),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(canvas_el),
            )
            .child(
                div()
                    .id(("canvas-inline-inspector-divider", tab_id))
                    .w(px(5.0))
                    .h_full()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .cursor_col_resize()
                    .group("inline-insp-div")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.canvas_side_resizing = Some((ev.position.x.into(), w, false));
                        }),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h_full()
                            .bg(Theme::border())
                            .group_hover("inline-insp-div", |s| s.bg(Theme::accent_blue())),
                    ),
            )
            .child(
                div()
                    .w(px(w))
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .bg(Theme::bg_stage())
                    .child(
                        div()
                            .flex_none()
                            .h(px(40.0))
                            .px(px(10.0))
                            .border_b_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_panel_header())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(crate::tr!("inspector-title")),
                            )
                            .child(
                                div()
                                    .id(("canvas-inline-inspector-collapse", tab_id))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.canvas_inspector_open = false;
                                        cx.notify();
                                    }))
                                    .child(Self::sidebar_toggle_icon(false, true)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(self.render_inspector_panel(tab_id, cx)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_node_mode_picker_btn(
        &self,
        tab: u64,
        cur_mode: CanvasNodeMode,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let open = self.node_mode_dropdown_tab == Some(tab);
        let label = match cur_mode {
            CanvasNodeMode::Minimal => format!("{} ▾", crate::tr!("canvas-mode-compact")),
            CanvasNodeMode::Standard => format!("{} ▾", crate::tr!("canvas-mode-standard")),
            CanvasNodeMode::Full => format!("{} ▾", crate::tr!("canvas-mode-detailed")),
        };
        div()
            .id(("canvas-node-mode-btn", tab))
            .flex_none()
            .px(px(7.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .bg(if open {
                Theme::bg_selected()
            } else {
                gpui::rgba(0x00000000)
            })
            .text_color(if open {
                Theme::accent_blue()
            } else {
                Theme::text_primary()
            })
            .hover(|s| s.bg(Theme::bg_hover()))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.node_mode_dropdown_tab == Some(tab) {
                    this.node_mode_dropdown_tab = None;
                } else {
                    this.node_mode_dropdown_tab = Some(tab);
                }
                cx.notify();
            }))
            .child(label)
    }

    pub(super) fn render_node_mode_dropdown_menu(
        &self,
        tab: u64,
        cur_mode: CanvasNodeMode,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.node_mode_dropdown_tab != Some(tab) {
            return None;
        }
        let item = |id: &'static str,
                    title: String,
                    desc: String,
                    target: CanvasNodeMode| {
            let active = cur_mode == target;
            div()
                .id((id, tab))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(if active {
                    Theme::bg_selected()
                } else {
                    gpui::rgba(0x00000000)
                })
                .hover(|s| s.bg(Theme::bg_hover()))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_workbench_mode(target, tab);
                    this.node_mode_dropdown_tab = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active {
                            Theme::accent_blue()
                        } else {
                            Theme::text_primary()
                        })
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(Theme::text_muted())
                        .child(desc),
                )
        };
        Some(
            div()
                .id(("canvas-node-mode-menu", tab))
                .occlude()
                .absolute()
                .right(px(38.0))
                .top(px(42.0))
                .w(px(156.0))
                .p(px(4.0))
                .rounded(px(6.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .shadow_md()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(item(
                    "nm-opt-min",
                    crate::tr!("canvas-mode-compact"),
                    crate::tr!("canvas-mode-compact-desc"),
                    CanvasNodeMode::Minimal,
                ))
                .child(item(
                    "nm-opt-std",
                    crate::tr!("canvas-mode-standard"),
                    crate::tr!("canvas-mode-standard-desc"),
                    CanvasNodeMode::Standard,
                ))
                .child(item(
                    "nm-opt-full",
                    crate::tr!("canvas-mode-detailed"),
                    crate::tr!("canvas-mode-detailed-desc"),
                    CanvasNodeMode::Full,
                ))
                .into_any_element(),
        )
    }

    pub(super) fn render_canvas_inspector_toggle_btn(
        &self,
        tab: u64,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let open = self.canvas_inspector_open;
        div()
            .id(("canvas-hud-inspector-toggle", tab))
            .w(px(22.0))
            .h(px(22.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .when(open, |d| d.bg(Theme::bg_selected()))
            .cursor_pointer()
            .hover(|s| s.bg(Theme::bg_hover()))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.node_mode_dropdown_tab = None;
                this.toggle_canvas_inspector();
                cx.notify();
            }))
            .child(Self::sidebar_toggle_icon(false, open))
    }

    pub(super) fn toggle_mode_picker(&mut self, menu: ModePickerMenu) {
        if self.mode_picker_menu == Some(menu) {
            self.mode_picker_menu = None;
            return;
        }
        let all_ids: Vec<String> = self.tree.iter().map(|p| p.project_id.clone()).collect();
        match menu {
            ModePickerMenu::Spec => {
                if let Some(sm) = &self.spec_mode {
                    self.spec_picker_selection = sm
                        .project_ids
                        .iter()
                        .filter(|id| all_ids.contains(id))
                        .cloned()
                        .collect();
                } else {
                    self.spec_picker_selection.retain(|id| all_ids.contains(id));
                }
                if self.spec_picker_selection.is_empty() {
                    self.spec_picker_selection = all_ids;
                }
            }
            ModePickerMenu::Design => {
                if let Some(dm) = &self.ui_design.design_mode {
                    self.design_picker_selection = dm
                        .project_ids
                        .iter()
                        .filter(|id| all_ids.contains(id))
                        .cloned()
                        .collect();
                } else {
                    self.design_picker_selection.retain(|id| all_ids.contains(id));
                }
                if self.design_picker_selection.is_empty() {
                    self.design_picker_selection = all_ids;
                }
            }
        }
        self.mode_picker_menu = Some(menu);
    }

    pub(super) fn start_mode_transition(
        &mut self,
        from_left_w: f32,
        to_left_w: f32,
        from_side_ratio: f32,
        to_side_ratio: f32,
        exiting_pane: Option<CanvasSidePane>,
    ) {
        self.mode_transition = Some(ModeTransition {
            started_at: std::time::Instant::now(),
            duration_ms: 220.0,
            from_left_w,
            to_left_w,
            from_side_ratio,
            to_side_ratio,
            exiting_pane,
        });
    }

    pub(super) fn mode_transition_values(&self) -> Option<(f32, f32, Option<CanvasSidePane>)> {
        let tr = self.mode_transition.as_ref()?;
        let raw = (tr.started_at.elapsed().as_secs_f32() * 1000.0 / tr.duration_ms).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - raw).powi(3);
        let lw = tr.from_left_w + (tr.to_left_w - tr.from_left_w) * eased;
        let sr = tr.from_side_ratio + (tr.to_side_ratio - tr.from_side_ratio) * eased;
        Some((lw, sr, tr.exiting_pane))
    }

    pub(super) fn enter_spec_mode(&mut self, project_ids: Vec<String>) {
        self.mode_picker_menu = None;
        self.mode_dir_expanded_projects.clear();
        let was_in_mode = self.canvas_side_pane.is_some();
        let from_left = if self.left_sidebar_collapsed {
            28.0
        } else {
            self.left_sidebar_width
        };
        let from_ratio = match self.canvas_side_pane {
            Some(CanvasSidePane::Design) => self.canvas_design_ratio,
            Some(CanvasSidePane::Spec) => self.canvas_spec_ratio,
            None => 0.0,
        };
        let prev_left = if let Some(existing) = &self.spec_mode {
            existing.prev_left_collapsed
        } else if let Some(dm) = self.ui_design.design_mode.take() {
            self.ui_design.webview.borrow_mut().hide();
            self.ui_design.lane_context_menu = None;
            self.ui_design.props_editor_open = false;
            dm.prev_left_collapsed
        } else {
            self.left_sidebar_collapsed
        };
        let ids = if project_ids.is_empty() {
            self.tree.iter().map(|p| p.project_id.clone()).collect()
        } else {
            project_ids
        };
        self.spec_picker_selection = ids.clone();
        self.spec_mode = Some(SpecModeState {
            project_ids: ids,
            prev_left_collapsed: prev_left,
        });
        self.left_sidebar_collapsed = true;
        self.canvas_side_pane = Some(CanvasSidePane::Spec);
        if !was_in_mode {
            let target = self.canvas_spec_ratio.clamp(0.40, 0.84);
            self.start_mode_transition(from_left, 28.0, from_ratio, target, None);
        }
    }

    pub(super) fn open_spec_mode_default(&mut self) {
        if self.canvas_side_pane == Some(CanvasSidePane::Spec) && self.spec_mode.is_some() {
            return;
        }
        let ids = if !self.spec_picker_selection.is_empty() {
            self.spec_picker_selection.clone()
        } else {
            self.tree.iter().map(|p| p.project_id.clone()).collect()
        };
        self.enter_spec_mode(ids);
    }

    pub(super) fn exit_spec_mode(&mut self) {
        let from_left = if self.left_sidebar_collapsed {
            28.0
        } else {
            self.left_sidebar_width
        };
        let from_ratio = self.canvas_spec_ratio.clamp(0.40, 0.84);
        let prev_left = self
            .spec_mode
            .as_ref()
            .map(|sm| sm.prev_left_collapsed)
            .unwrap_or(false);
        self.left_sidebar_collapsed = prev_left;
        let to_left = if prev_left {
            28.0
        } else {
            self.left_sidebar_width
        };
        if self.canvas_side_pane == Some(CanvasSidePane::Spec) {
            self.canvas_side_pane = None;
            self.start_mode_transition(
                from_left,
                to_left,
                from_ratio,
                0.0,
                Some(CanvasSidePane::Spec),
            );
        } else {
            self.spec_mode = None;
        }
    }

    fn handle_async_msg(&mut self, msg: AsyncMsg, cx: &mut Context<Self>) {
        match msg {
            AsyncMsg::Link(epoch, event) => {
                if epoch == self.agent_epoch {
                    self.on_link(event, cx)
                }
            }
            AsyncMsg::Note(epoch, slot, serial, result) => {
                self.receive_note(epoch, slot, serial, result)
            }
            AsyncMsg::Specs(epoch, op, result) => self.specs_response(epoch, op, result, cx),
            AsyncMsg::UiDesign(msg) => self.handle_ui_design_msg(msg, cx),
            AsyncMsg::CodeView(msg) => self.handle_code_view_msg(msg),
            AsyncMsg::Agent(epoch, msg) => {
                if epoch == self.agent_epoch {
                    self.handle_agent(msg, cx);
                }
            }
            AsyncMsg::InitialLoaded(id, _) if id != self.refresh_id => (),
            AsyncMsg::InitialLoaded(_, Ok(data)) => {
                self.generation += 1;
                self.relations_loading.clear();
                self.interface_popover = None;
                if self
                    .workspace
                    .as_ref()
                    .is_some_and(|ws| ws.root != data.workspace.root)
                {
                    self.agent_epoch += 1;
                    self.agent = Default::default();
                    self.session_filter.update(cx, |c, cx| c.set(String::new(), cx));
                    self.session_title.update(cx, |c, cx| c.set(String::new(), cx));
                    self.composer.update(cx, |c, cx| c.set(String::new(), cx));
                    self.layout = PaneLayout::default_workbench();
                    self.expanded_nodes.clear();
                    self.directory_mode = None;
                    self.canvas_viewports.clear();
                    self.board = Default::default();
                    self.board.mode = self.canvas_prefs.canvas_mode;
                    self.ui_design.reset_for_workspace(cx);
                    self.code_view.reset_for_workspace();
                    self.domains = Default::default();
                    self.specs = Default::default();
                    self.notes = Default::default();
                    self.inspector_note = Default::default();
                    self.inspector_drafts.clear();
                    self.linked = Default::default();
                    self.relations_cache.clear();
                    self.unit_detail_cache.clear();
                    self.selected_node_id = None;
                    self.inspected = None;
                    self.selected_feature = None;
                }
                let reconnect = !self.connected;
                self.connected = true;
                self.loading = false;
                let projects = data
                    .workspace
                    .workspace
                    .as_ref()
                    .map(|w| w.projects.clone())
                    .unwrap_or_default();
                self.tree = build_project_tree(&projects, &data.facts);
                self.status_message = format!(
                    "{} 工程     {} 单元     {} 入口     {} 功能链路     {} 业务模块",
                    projects.len(),
                    data.facts.units.len(),
                    data.facts.entries.len(),
                    data.facts.functional_chains.len(),
                    data.facts.domains.domains.len()
                );
                self.health = Some(data.health);
                self.workspace = Some(data.workspace);
                self.workspaces = data.workspaces;

                let unchanged: HashSet<_> = self.facts.project_versions.iter()
                    .filter(|(id,hash)| data.facts.project_versions.get(*id)==Some(*hash))
                    .map(|(id,_)|id.as_str()).collect();
                let keep: HashSet<_> = self.facts.units.iter().filter(|u|unchanged.contains(u.project_id.as_str())).map(|u|u.id.clone())
                    .chain(self.facts.domains.domains.iter().filter(|m|unchanged.contains(m.project_id.as_str())).map(|m|format!("module:{}",m.id)))
                    .chain(self.facts.functional_chains.iter().filter(|f|unchanged.contains(f.project_id.as_str())).map(|f|f.id.clone())).collect();
                self.relations_cache.retain(|id,_|keep.contains(id));
                self.unit_detail_cache.retain(|id,_|keep.contains(id));
                self.facts = data.facts;
                self.sync_state = data.sync_state;
                self.ui_design.designs = data.ui_designs;
                if let Some(sel) = self.ui_design.selected_id.clone() {
                    if self.ui_design.designs.iter().any(|d| d.id == sel) {
                        self.fetch_ui_design_detail(sel);
                    } else {
                        self.ui_design.selected_id = None;
                        self.ui_design.detail = None;
                    }
                }
                self.domains.sync(self.facts.workbench.as_ref());
                self.board.sync(self.facts.workbench.as_ref());
                if reconnect || !self.agent.initialized() {
                    self.init_agent();
                }
                // Only refresh a selected code node. A workspace opens on its overview.
                if let Some(current) = self.layout.active_canvas_center().map(str::to_string) {
                    for id in self.layout.canvas_centers() {
                        self.fetch_relations_if_needed(&id);
                    }
                    if let Some(id) = self.inspected.clone() {
                        self.fetch_detail_if_needed(&id);
                    } else if !current.starts_with("module:") && !current.starts_with("project:") {
                        self.fetch_detail_if_needed(&current);
                    }
                }
            }
            AsyncMsg::InitialLoaded(_, Err(err)) => {
                self.connected = false;
                self.loading = false;
                self.status_message = format!("未连接到服务端 ({})：{err}", self.client.base_url());
            }
            AsyncMsg::RelationLoaded {
                generation,
                center_id,
                result,
            } => {
                if generation != self.generation {
                    return;
                }
                self.relations_loading.remove(&center_id);
                if let Ok(view) = result {
                    self.relations_cache.insert(center_id, view);
                } else if let Err(e) = result {
                    self.status_message = format!("关系加载失败 · {e}");
                }
            }
            AsyncMsg::DetailLoaded {
                generation,
                unit_id,
                result,
            } => {
                if generation != self.generation {
                    return;
                }
                if let Ok(detail) = result {
                    self.unit_detail_cache.insert(unit_id, detail);
                }
            }
            AsyncMsg::WorkspaceSwitched(Ok(())) => {
                self.directory_busy = false;
                self.expanded_nodes.clear();
                self.selected_node_id = None;
                self.project_context_menu = None;
                self.interface_popover = None;
                self.trigger_refresh();
            }
            AsyncMsg::WorkspaceSwitched(Err(err)) => {
                self.directory_busy = false;
                self.open_directory_form(DirectoryMode::Workspace, cx);
                self.directory_error = Some(err.clone());
                self.loading = false;
                self.status_message = format!("切换工作区失败: {err}");
            }
            AsyncMsg::WorkspaceMutated(Ok(msg)) => {
                self.expanded_nodes.clear();
                self.selected_node_id = None;
                self.project_context_menu = None;
                self.interface_popover = None;
                self.status_message = msg;
                self.trigger_refresh();
            }
            AsyncMsg::WorkspaceMutated(Err(err)) => {
                self.loading = false;
                self.status_message = format!("工作区操作失败: {err}");
            }
            AsyncMsg::ProjectMutated(Ok(msg)) => {
                self.status_message = msg;
                self.trigger_refresh();
            }
            AsyncMsg::ProjectMutated(Err(err)) => {
                self.loading = false;
                self.status_message = format!("工程操作失败: {err}");
            }
            AsyncMsg::DirectorySubmitted(result) => {
                self.directory_busy = false;
                match result {
                    Ok(()) => {
                        self.directory_mode = None;
                        self.trigger_refresh();
                    }
                    Err(error) => self.directory_error = Some(error),
                }
            }
            AsyncMsg::DirectoryPicked(result) => {
                self.directory_busy = false;
                match result {
                    Ok(Some(path)) => self.directory_path.update(cx, |c, cx| c.set(path, cx)),
                    Ok(None) => {}
                    Err(err) => self.directory_error = Some(format!("打开目录选择框失败: {err}")),
                }
            }
            AsyncMsg::ServerLaunched(Ok(bin)) => {
                self.status_message = format!("已启动服务端 ({bin})，正在重连…");
                self.trigger_refresh();
            }
            AsyncMsg::ServerLaunched(Err(err)) => {
                self.status_message = format!("启动服务端失败: {err}");
            }
            AsyncMsg::Sse(ServerEvent::WorkspaceChanged) => {
                // The directory request refreshes after its own acknowledgement.
                if !self.directory_busy {
                    self.trigger_refresh();
                }
            }
            AsyncMsg::Sse(ServerEvent::Disconnected) => {
                if self.connected && !self.loading {
                    self.trigger_refresh();
                }
            }
            AsyncMsg::Sse(ServerEvent::Reconnected) => {
                self.trigger_refresh();
            }
        }
    }

    fn toggle_expand(&mut self, key: String) {
        if !self.expanded_nodes.remove(&key) {
            self.expanded_nodes.insert(key);
        }
    }

    pub(super) fn workspace_sync_badge(&self) -> (usize, String) {
        let s = &self.sync_state["summary"];
        if s.is_null() {
            return (0, "点击按需增量同步全部工程分类、模块与业务域".into());
        }
        let l1 = s["l1Pending"].as_u64().unwrap_or(0) as usize;
        let l3 = s["l3Pending"].as_u64().unwrap_or(0) as usize;
        let l5 = s["l5Pending"].as_u64().unwrap_or(0) as usize;
        let total = l1 + l3 + l5;
        if total == 0 {
            return (
                0,
                "所有工程分类、业务模块与业务域均已同步（点击可手动复核）".into(),
            );
        }
        let mut parts = Vec::new();
        if l1 > 0 {
            parts.push(format!("{l1} 个类待分类"));
        }
        if l3 > 0 {
            parts.push(format!("{l3} 条链路待归属"));
        }
        if l5 > 0 {
            parts.push(format!("{l5} 项业务域待同步"));
        }
        (
            total,
            format!("待按需增量同步：{}（跳过未改动工程与已锁定项）", parts.join(" · ")),
        )
    }

    pub(super) fn project_sync_badge(&self, project_id: &str) -> (usize, String) {
        let Some(entry) = self.sync_state["projects"]
            .as_array()
            .and_then(|arr| arr.iter().find(|p| p["projectId"].as_str() == Some(project_id)))
        else {
            return (0, "点击按需增量同步该工程的基础分类与业务模块".into());
        };
        let l1 = entry["l1"]["pending"].as_u64().unwrap_or(0) as usize;
        let l3 = entry["l3"]["pending"].as_u64().unwrap_or(0) as usize;
        let total = l1 + l3;
        if total == 0 {
            return (0, "该工程基础分类与业务模块均已同步（点击可手动复核）".into());
        }
        let mut parts = Vec::new();
        if l1 > 0 {
            parts.push(format!("{l1} 个类待分类"));
        }
        if l3 > 0 {
            parts.push(format!("{l3} 条链路待归属"));
        }
        (
            total,
            format!("待按需增量同步：{}（跳过未改动代码与已锁定项）", parts.join(" · ")),
        )
    }

    fn current_workspace_name(&self) -> String {
        self.workspace
            .as_ref()
            .and_then(|w| w.workspace.as_ref())
            .map(|c| c.name.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.workspace
                    .as_ref()
                    .map(|w| w.root.clone())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| "未打开工作区".to_string())
    }

    fn render_pane_node(
        &self,
        node: &PaneNode,
        path: Vec<bool>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match node {
            PaneNode::Leaf(group) => self.render_pane_group(group, cx).into_any_element(),
            PaneNode::Split {
                axis,
                first,
                second,
                ratio,
            } => {
                let axis_val = *axis;
                let initial = *ratio;
                let split_bounds =
                    std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
                let measured = split_bounds.clone();
                let drag_bounds = split_bounds.clone();
                let drag_path = path.clone();

                let mut first_path = path.clone();
                first_path.push(false);
                let mut second_path = path;
                second_path.push(true);

                let container = match axis_val {
                    SplitAxis::Horizontal => {
                        div().relative().flex().flex_row().size_full().min_w_0().min_h_0()
                    }
                    SplitAxis::Vertical => {
                        div().relative().flex().flex_col().size_full().min_w_0().min_h_0()
                    }
                };
                let divider = match axis_val {
                    SplitAxis::Horizontal => div()
                        .w(px(5.0))
                        .flex_none()
                        .h_full()
                        .flex()
                        .justify_center()
                        .cursor_col_resize()
                        .group("split-h-div")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let span: f32 = drag_bounds.get().size.width.into();
                                this.resizing = Some(SplitResize {
                                    path: drag_path.clone(),
                                    axis: SplitAxis::Horizontal,
                                    start_pos: ev.position.x.into(),
                                    initial_ratio: initial,
                                    container_span: span.max(1.0),
                                });
                            }),
                        )
                        .child(
                            div()
                                .w(px(1.0))
                                .h_full()
                                .bg(Theme::border())
                                .group_hover("split-h-div", |s| s.bg(Theme::border_active())),
                        ),
                    SplitAxis::Vertical => div()
                        .h(px(5.0))
                        .flex_none()
                        .w_full()
                        .flex()
                        .items_center()
                        .cursor_row_resize()
                        .group("split-v-div")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let span: f32 = drag_bounds.get().size.height.into();
                                this.resizing = Some(SplitResize {
                                    path: drag_path.clone(),
                                    axis: SplitAxis::Vertical,
                                    start_pos: ev.position.y.into(),
                                    initial_ratio: initial,
                                    container_span: span.max(1.0),
                                });
                            }),
                        )
                        .child(
                            div()
                                .h(px(1.0))
                                .w_full()
                                .bg(Theme::border())
                                .group_hover("split-v-div", |s| s.bg(Theme::border_active())),
                        ),
                };
                let is_root_h = first_path.len() == 1 && axis_val == SplitAxis::Horizontal;
                let first_child = if is_root_h {
                    self.render_center_with_bottom_panel(first, first_path, cx)
                } else {
                    self.render_pane_node(first, first_path, cx)
                };
                container
                    .child(
                        canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        div()
                            .flex_none()
                            .when(axis_val == SplitAxis::Horizontal, |d| {
                                d.w(gpui::relative(*ratio)).h_full()
                            })
                            .when(axis_val == SplitAxis::Vertical, |d| {
                                d.h(gpui::relative(*ratio)).w_full()
                            })
                            .min_w_0()
                            .min_h_0()
                            .child(first_child),
                    )
                    .child(divider)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(self.render_pane_node(second, second_path, cx)),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_pane_group(&self, group: &PaneGroup, cx: &mut Context<Self>) -> impl IntoElement {
        let pane_id = group.id;

        let mut tabbar = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .h(px(36.0))
            .flex_none()
            .px(px(6.0))
            .bg(Theme::bg_panel_header())
            .border_b_1()
            .border_color(Theme::border());

        let mut tabs_row = div()
            .id(("tabs", pane_id))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(2.))
            .overflow_x_scroll();
        for (idx, tab) in group.tabs.iter().enumerate() {
            let is_agent = tab.kind == TabKind::Agent;
            let sessions = tab.kind == TabKind::AgentSessions;
            let settings = tab.kind == TabKind::AgentSettings;
            let pinned = group.is_tab_pinned(idx);
            let is_code_preview = matches!(tab.kind, TabKind::Code { preview: true, .. });
            let code_target = match &tab.kind {
                TabKind::Code {
                    project_id,
                    rel_path,
                    ..
                } => Some((project_id.clone(), rel_path.clone())),
                _ => None,
            };
            let active = idx == group.active_tab;
            let label = tab.kind.label().to_string();
            tabs_row = tabs_row.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "tab-{pane_id}-{}",
                        tab.id
                    ))))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_none()
                    .px(px(8.0))
                    .h(px(35.))
                    .border_b_2()
                    .border_color(if active {
                        Theme::accent_blue()
                    } else {
                        Theme::bg_panel_header()
                    })
                    .cursor_pointer()
                    .bg(if active {
                        Theme::bg_card()
                    } else {
                        Theme::bg_panel_header()
                    })
                    .text_size(px(12.0))
                    .text_color(if active {
                        Theme::accent_blue()
                    } else {
                        Theme::text_muted()
                    })
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .when(is_code_preview, |d| {
                        d.tooltip(tree::tooltip("预览标签页（双击固定）"))
                    })
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        this.layout.select_tab(pane_id, idx);
                        if is_code_preview && ev.click_count() >= 2 {
                            this.layout.pin_code_tab(pane_id, idx);
                        }
                        if let Some((pid, rp)) = code_target.clone() {
                            this.code_view.active_file = Some((pid, rp));
                        }
                        if sessions {
                            this.refresh_management();
                        } else if settings {
                            this.open_settings(cx);
                        } else if is_agent {
                            this.init_agent();
                        }
                        this.sync_selection();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .max_w(px(200.))
                            .truncate()
                            .when(is_code_preview, |d| d.italic())
                            .child(SharedString::from(label)),
                    )
                    .when(!pinned, |d| {
                        d.child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "tab-close-{pane_id}-{}",
                                    tab.id
                                ))))
                                .px(px(2.0))
                                .rounded(px(3.0))
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .hover(|s| s.text_color(Theme::accent_red()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.layout.close_tab(pane_id, idx);
                                    this.sync_selection();
                                    cx.notify();
                                }))
                                .child("×"),
                        )
                    }),
            );
        }

        let icon_color = Theme::text_secondary();
        let icon_plus = div()
            .relative()
            .w(px(12.0))
            .h(px(12.0))
            .child(
                div()
                    .absolute()
                    .left(px(5.25))
                    .top(px(1.5))
                    .w(px(1.5))
                    .h(px(9.0))
                    .rounded(px(0.5))
                    .bg(icon_color),
            )
            .child(
                div()
                    .absolute()
                    .left(px(1.5))
                    .top(px(5.25))
                    .w(px(9.0))
                    .h(px(1.5))
                    .rounded(px(0.5))
                    .bg(icon_color),
            );
        let icon_split_h = div()
            .relative()
            .w(px(13.0))
            .h(px(11.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(icon_color)
            .child(
                div()
                    .absolute()
                    .left(px(5.5))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(1.0))
                    .bg(icon_color),
            );
        let icon_split_v = div()
            .relative()
            .w(px(13.0))
            .h(px(11.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(icon_color)
            .child(
                div()
                    .absolute()
                    .top(px(4.5))
                    .left(px(0.0))
                    .right(px(0.0))
                    .h(px(1.0))
                    .bg(icon_color),
            );

        let is_canvas_pane = group.tabs.iter().any(|t| {
            matches!(
                t.kind,
                TabKind::Canvas { .. } | TabKind::Workbench | TabKind::Code { .. }
            )
        });

        let icon_collapse_sidebar = Self::sidebar_toggle_icon(false, true);

        let mut actions = div().flex().items_center().gap(px(2.0));
        if is_canvas_pane {
            actions = actions
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-add-canvas-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.canvas_counter += 1;
                            let title = format!("画布 {}", this.canvas_counter);
                            this.layout.add_tab(
                                pane_id,
                                TabKind::Canvas {
                                    center_id: this.selected_node_id.clone(),
                                    title,
                                },
                            );
                            cx.notify();
                        }))
                        .child(icon_plus),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-split-h-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.layout.split_active_tab(pane_id, SplitAxis::Horizontal);
                            this.sync_selection();
                            cx.notify();
                        }))
                        .child(icon_split_h),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-split-v-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.layout.split_active_tab(pane_id, SplitAxis::Vertical);
                            this.sync_selection();
                            cx.notify();
                        }))
                        .child(icon_split_v),
                );
        } else {
            let add_menu_open = self.pane_add_menu == Some(pane_id);
            actions = actions
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-add-right-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .when(add_menu_open, |d| d.bg(Theme::bg_selected()))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.pane_add_menu == Some(pane_id) {
                                this.pane_add_menu = None;
                            } else {
                                this.pane_add_menu = Some(pane_id);
                            }
                            cx.notify();
                        }))
                        .child(icon_plus),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-split-h-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pane_add_menu = None;
                            this.layout.split_active_tab(pane_id, SplitAxis::Horizontal);
                            this.sync_selection();
                            cx.notify();
                        }))
                        .child(icon_split_h),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-split-v-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pane_add_menu = None;
                            this.layout.split_active_tab(pane_id, SplitAxis::Vertical);
                            this.sync_selection();
                            cx.notify();
                        }))
                        .child(icon_split_v),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "pane-collapse-sidebar-{pane_id}"
                        ))))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pane_add_menu = None;
                            this.sidebar_collapsed = true;
                            cx.notify();
                        }))
                        .child(icon_collapse_sidebar),
                );

            if add_menu_open {
                let menu = div()
                    .absolute()
                    .top(px(34.0))
                    .right(px(6.0))
                    .w(px(148.0))
                    .p(px(4.0))
                    .rounded(px(6.0))
                    .bg(Theme::bg_popover())
                    .border_1()
                    .border_color(Theme::border_strong())
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .id(("pane-add-agent", pane_id))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(Theme::text_primary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pane_add_menu = None;
                                this.layout.add_tab(pane_id, TabKind::Agent);
                                this.init_agent();
                                cx.notify();
                            }))
                            .child("Agent 对话"),
                    )
                    .child(
                        div()
                            .id(("pane-add-sessions", pane_id))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(Theme::text_primary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pane_add_menu = None;
                                this.layout.add_tab(pane_id, TabKind::AgentSessions);
                                this.refresh_management();
                                cx.notify();
                            }))
                            .child("会话管理"),
                    )
                    .child(
                        div()
                            .id(("pane-add-settings", pane_id))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(Theme::text_primary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pane_add_menu = None;
                                this.layout.add_tab(pane_id, TabKind::AgentSettings);
                                this.open_settings(cx);
                                cx.notify();
                            }))
                            .child("Agent 设置"),
                    );
                tabbar = tabbar.child(
                    gpui::deferred(
                        menu.occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                    )
                    .with_priority(7),
                );
            }
        }

        tabbar = tabbar.child(tabs_row).child(actions);

        let body: AnyElement = match group.active() {
            Some(tab) => match &tab.kind {
                TabKind::Workbench => {
                    let el = self.render_canvas_tab(tab.id, None, true, cx).into_any_element();
                    self.wrap_canvas_with_inspector(tab.id, el, cx)
                }
                TabKind::AgentSessions => self.render_management(cx).into_any_element(),
                TabKind::AgentSettings => self.render_settings(cx).into_any_element(),
                TabKind::Agent => self.agent_panel(cx).into_any_element(),
                TabKind::Canvas { center_id, .. } => {
                    let el = self
                        .render_canvas_tab(tab.id, center_id.as_deref(), false, cx)
                        .into_any_element();
                    self.wrap_canvas_with_inspector(tab.id, el, cx)
                }
                TabKind::Code {
                    project_id,
                    rel_path,
                    ..
                } => self
                    .render_code_tab(tab.id, project_id, rel_path, cx)
                    .into_any_element(),
            },
            None => div().size_full().bg(Theme::bg_panel()).into_any_element(),
        };

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(Theme::bg_panel())
            .child(tabbar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body),
            )
            .when(self.pane_add_menu == Some(pane_id), |d| {
                d.child(
                    gpui::deferred(
                        div()
                            .id(("pane-add-backdrop", pane_id))
                            .absolute()
                            .inset_0()
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.pane_add_menu = None;
                                    cx.notify();
                                }),
                            ),
                    )
                    .with_priority(6),
                )
            })
    }
    pub(super) fn has_webview_occluding_overlay(&self) -> bool {
        self.workspace_menu_open
            || self.locale_menu_open
            || self.mode_picker_menu.is_some()
            || self.pane_add_menu.is_some()
            || self.project_context_menu.is_some()
            || self.ui_design.lane_context_menu.is_some()
            || self.directory_mode.is_some()
            || self.ui_design.lightbox.is_some()
    }
}

impl Render for CodialApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_inspector();
        self.follow_note();
        self.follow_inspector_note();
        if let Some(tr) = &self.mode_transition {
            let elapsed_ms = tr.started_at.elapsed().as_secs_f32() * 1000.0;
            if elapsed_ms < tr.duration_ms {
                window.request_animation_frame();
            } else {
                let exiting = tr.exiting_pane;
                self.mode_transition = None;
                match exiting {
                    Some(CanvasSidePane::Spec) => self.spec_mode = None,
                    Some(CanvasSidePane::Design) => {
                        self.ui_design.design_mode = None;
                    }
                    None => {}
                }
            }
        }
        if self.canvas_side_pane != Some(CanvasSidePane::Design)
            || self.mode_transition.is_some()
            || self.ui_design.design_mode.is_none()
            || self.has_webview_occluding_overlay()
        {
            self.ui_design.webview.borrow_mut().hide();
        }
        let anim_left_w = self.mode_transition_values().map(|(lw, _, _)| lw);
        let total_width: f32 = window.bounds().size.width.into();
        let left_occupied = if let Some(lw) = anim_left_w {
            lw + if lw > 32.0 { 4.0 } else { 0.0 }
        } else if self.left_sidebar_collapsed {
            28.0
        } else {
            self.left_sidebar_width + 4.0
        };
        let main_width = (total_width - left_occupied).max(1.0);
        if let PaneNode::Split {
            axis: SplitAxis::Horizontal,
            ratio,
            second,
            ..
        } = &mut self.layout.root
            && matches!(second.as_ref(),PaneNode::Leaf(g) if g.tabs.iter().any(|t|!matches!(t.kind,TabKind::Canvas{..} | TabKind::Workbench | TabKind::Code{..})))
        {
            *ratio = (1. - (self.sidebar_width + 4.) / main_width).clamp(0.28, 0.9);
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(Theme::bg_app())
            .text_color(Theme::text_primary())
            .on_action(cx.listener(
                |_, _: &crate::ui::devtools::ToggleDevTools, window, cx| {
                    cx.stop_propagation();
                    crate::ui::devtools::toggle(window, cx);
                },
            ))
            .on_action(cx.listener(
                |_, _: &crate::ui::devtools::DevToolsF12, window, cx| {
                    cx.stop_propagation();
                    crate::ui::devtools::handle_f12(window, cx);
                },
            ))
            .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                this.ui_design.webview.borrow().focus_parent();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if let Some(drag) = this.ui_design.stage_resizing {
                    let cur_x: f32 = ev.position.x.into();
                    let cur_y: f32 = ev.position.y.into();
                    let (outer_w, outer_h) = this.ui_design.stage_outer_size.get();
                    let max_w = (outer_w - 40.0).max(360.0);
                    let max_h = (outer_h - 46.0).max(260.0);
                    use ui_design::StageResizeEdge;
                    match drag.edge {
                        StageResizeEdge::Left => {
                            let w = (drag.init_w + (drag.start_x - cur_x) * 2.0).clamp(320.0, max_w);
                            this.ui_design.stage_custom_width = Some(w);
                        }
                        StageResizeEdge::Right => {
                            let w = (drag.init_w + (cur_x - drag.start_x) * 2.0).clamp(320.0, max_w);
                            this.ui_design.stage_custom_width = Some(w);
                        }
                        StageResizeEdge::Bottom => {
                            let h = (drag.init_h + (cur_y - drag.start_y)).clamp(240.0, max_h);
                            this.ui_design.stage_custom_height = Some(h);
                        }
                        StageResizeEdge::BottomLeft => {
                            let w = (drag.init_w + (drag.start_x - cur_x) * 2.0).clamp(320.0, max_w);
                            let h = (drag.init_h + (cur_y - drag.start_y)).clamp(240.0, max_h);
                            this.ui_design.stage_custom_width = Some(w);
                            this.ui_design.stage_custom_height = Some(h);
                        }
                        StageResizeEdge::BottomRight => {
                            let w = (drag.init_w + (cur_x - drag.start_x) * 2.0).clamp(320.0, max_w);
                            let h = (drag.init_h + (cur_y - drag.start_y)).clamp(240.0, max_h);
                            this.ui_design.stage_custom_width = Some(w);
                            this.ui_design.stage_custom_height = Some(h);
                        }
                    }
                    cx.notify();
                    return;
                }
                if let Some((start_x, init_val, is_ratio)) = this.canvas_side_resizing {
                    let cur: f32 = ev.position.x.into();
                    let center_w = this.canvas_center_width.get().max(400.0);
                    if is_ratio {
                        let next_ratio =
                            (init_val + (start_x - cur) / center_w).clamp(0.40, 0.84);
                        if this.canvas_side_pane == Some(CanvasSidePane::Spec) {
                            this.canvas_spec_ratio = next_ratio;
                        } else {
                            this.canvas_design_ratio = next_ratio;
                        }
                    } else {
                        let max_w = (center_w - 220.0).max(240.0).min(480.0);
                        this.canvas_inspector_width =
                            (init_val + (start_x - cur)).clamp(220.0, max_w);
                    }
                    cx.notify();
                    return;
                }
                if let Some((start_x, init_w)) = this.left_resizing {
                    let cur: f32 = ev.position.x.into();
                    this.left_sidebar_width = (init_w + (cur - start_x)).clamp(180.0, 440.0);
                    cx.notify();
                    return;
                }
                if let Some(resize) = &this.resizing {
                    let cur: f32 = match resize.axis {
                        SplitAxis::Horizontal => ev.position.x.into(),
                        SplitAxis::Vertical => ev.position.y.into(),
                    };
                    let next_ratio = (resize.initial_ratio
                        + (cur - resize.start_pos) / resize.container_span.max(1.0))
                    .clamp(0.15, 0.85);
                    let is_root_h =
                        resize.path.is_empty() && resize.axis == SplitAxis::Horizontal;
                    let path = resize.path.clone();
                    if let Some(ratio) = split_ratio_mut(&mut this.layout.root, &path) {
                        *ratio = next_ratio;
                        if is_root_h {
                            let width: f32 = window.bounds().size.width.into();
                            let left_occ = if this.left_sidebar_collapsed {
                                28.0
                            } else {
                                this.left_sidebar_width + 4.0
                            };
                            let span = (width - left_occ).max(1.0);
                            let width = ((1. - next_ratio) * span - 4.).max(260.);
                            this.sidebar_width = width;
                        }
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.ui_design.stage_resizing.take().is_some() {
                        cx.notify();
                    }
                    this.resizing = None;
                    this.left_resizing = None;
                    this.canvas_side_resizing = None;
                }),
            )
            .child(self.render_topbar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(if let Some(lw) = anim_left_w {
                        if lw <= 32.0 {
                            let icon_expand_left = Self::sidebar_toggle_icon(true, false);
                            div()
                                .w(px(lw.max(28.0)))
                                .h_full()
                                .flex_none()
                                .flex()
                                .flex_col()
                                .bg(Theme::bg_panel_header())
                                .border_r_1()
                                .border_color(Theme::border())
                                .child(
                                    div()
                                        .h(px(28.0))
                                        .w_full()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .border_b_1()
                                        .border_color(Theme::border())
                                        .child(icon_expand_left),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .w(px(lw))
                                .h_full()
                                .flex_none()
                                .overflow_hidden()
                                .border_r_1()
                                .border_color(Theme::border())
                                .child(self.render_left_sidebar(cx))
                                .into_any_element()
                        }
                    } else if self.left_sidebar_collapsed {
                        let icon_expand_left = Self::sidebar_toggle_icon(true, false);
                        div()
                            .w(px(28.0))
                            .h_full()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .bg(Theme::bg_panel_header())
                            .border_r_1()
                            .border_color(Theme::border())
                            .child(
                                div()
                                    .h(px(28.0))
                                    .w_full()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .border_b_1()
                                    .border_color(Theme::border())
                                    .child(
                                        div()
                                            .id("expand-left-sidebar-btn")
                                            .w(px(20.0))
                                            .h(px(20.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(Theme::bg_hover()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.left_sidebar_collapsed = false;
                                                cx.notify();
                                            }))
                                            .child(icon_expand_left),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        let init_w = self.left_sidebar_width;
                        div()
                            .flex()
                            .flex_row()
                            .h_full()
                            .flex_none()
                            .child(self.render_left_sidebar(cx))
                            .child(
                                div()
                                    .id("left-sidebar-divider")
                                    .w(px(5.0))
                                    .h_full()
                                    .flex_none()
                                    .flex()
                                    .justify_center()
                                    .cursor_col_resize()
                                    .group("left-sb-div")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                                            this.left_resizing = Some((ev.position.x.into(), init_w));
                                        }),
                                    )
                                    .child(
                                        div()
                                            .w(px(1.0))
                                            .h_full()
                                            .bg(Theme::border())
                                            .group_hover("left-sb-div", |s| {
                                                s.bg(Theme::accent_blue())
                                            }),
                                    ),
                            )
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(
                                if self.sidebar_collapsed {
                                    if let PaneNode::Split {
                                        axis: SplitAxis::Horizontal,
                                        first,
                                        ..
                                    } = &self.layout.root
                                    {
                                        let icon_expand = Self::sidebar_toggle_icon(false, false);
                                        div()
                                            .flex()
                                            .flex_row()
                                            .size_full()
                                            .min_w_0()
                                            .min_h_0()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .min_h_0()
                                                    .child(self.render_center_with_bottom_panel(
                                                        first,
                                                        vec![false],
                                                        cx,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .w(px(34.0))
                                                    .h_full()
                                                    .flex_none()
                                                    .flex()
                                                    .flex_col()
                                                    .bg(Theme::bg_panel_header())
                                                    .border_l_1()
                                                    .border_color(Theme::border())
                                                    .child(
                                                        div()
                                                            .h(px(36.0))
                                                            .w_full()
                                                            .flex_none()
                                                            .flex()
                                                            .items_center()
                                                            .justify_end()
                                                            .pr(px(6.0))
                                                            .border_b_1()
                                                            .border_color(Theme::border())
                                                            .child(
                                                                div()
                                                                    .id("expand-sidebar-btn")
                                                                    .w(px(22.0))
                                                                    .h(px(22.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .rounded(px(4.0))
                                                                    .cursor_pointer()
                                                                    .hover(|s| {
                                                                        s.bg(Theme::bg_hover())
                                                                    })
                                                                    .on_click(cx.listener(
                                                                        |this, _, _, cx| {
                                                                            this.sidebar_collapsed =
                                                                                false;
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(icon_expand),
                                                            ),
                                                    ),
                                            )
                                            .into_any_element()
                                    } else {
                                        self.render_center_with_bottom_panel(
                                            &self.layout.root,
                                            Vec::new(),
                                            cx,
                                        )
                                    }
                                } else if matches!(
                                    self.layout.root,
                                    PaneNode::Split {
                                        axis: SplitAxis::Horizontal,
                                        ..
                                    }
                                ) {
                                    self.render_pane_node(&self.layout.root, Vec::new(), cx)
                                } else {
                                    self.render_center_with_bottom_panel(
                                        &self.layout.root,
                                        Vec::new(),
                                        cx,
                                    )
                                },
                            ),
                    ),
            )
            .child(self.render_statusbar())
            .when(self.locale_menu_open, |d| {
                self.append_locale_dropdown(d, cx)
            })
            .when_some(self.project_context_menu.clone(), |d, (pid, pname, pos)| {
                let detail_pid = pid.clone();
                let rm_pid = pid;
                let rm_pname = pname;
                d.child(
                    gpui::deferred(
                        div()
                            .id("proj-context-backdrop")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.project_context_menu = None;
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.project_context_menu = None;
                                    cx.notify();
                                }),
                            ),
                    )
                    .with_priority(8),
                )
                .child(
                    gpui::deferred(
                        div()
                            .id("proj-context-menu")
                            .absolute()
                            .left(pos.x)
                            .top(pos.y)
                            .w(px(148.0))
                            .p(px(4.0))
                            .rounded(px(6.0))
                            .bg(Theme::bg_popover())
                            .border_1()
                            .border_color(Theme::border_strong())
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .id("proj-ctx-detail")
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_primary())
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.project_context_menu = None;
                                        this.inspect_project(detail_pid.clone());
                                        cx.notify();
                                    }))
                                    .child("查看工程详情"),
                            )
                            .child(
                                div()
                                    .id("proj-ctx-remove")
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(Theme::accent_red())
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.trigger_remove_project(
                                            rm_pid.clone(),
                                            rm_pname.clone(),
                                        );
                                        cx.notify();
                                    }))
                                    .child("从工作区移除工程"),
                            ),
                    )
                    .with_priority(9),
                )
            })
            .when_some(self.directory_mode, |d, mode| {
                d.child(gpui::deferred(self.render_directory_form(mode, cx)).with_priority(10))
            })
            .when_some(self.render_agent_login_modal(cx), |d, modal| {
                d.child(gpui::deferred(modal).with_priority(10))
            })
            .when_some(self.render_settings_confirm_modal(cx), |d, modal| {
                d.child(gpui::deferred(modal).with_priority(11))
            })
            .when_some(self.render_mode_picker_popover(cx), |d, pop| {
                d.child(gpui::deferred(pop).with_priority(12))
            })
            .when_some(self.ui_design.lane_context_menu.clone(), |d, (lpid, lpname, pos)| {
                let in_design = self
                    .ui_design
                    .design_mode
                    .as_ref()
                    .is_some_and(|dm| dm.project_id == lpid);
                d.child(
                    gpui::deferred(
                        div()
                            .id("lane-ctx-backdrop")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.ui_design.lane_context_menu = None;
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    this.ui_design.lane_context_menu = None;
                                    cx.notify();
                                }),
                            ),
                    )
                    .with_priority(8),
                )
                .child(
                    gpui::deferred(
                        div()
                            .id("lane-ctx-menu")
                            .absolute()
                            .left(pos.x)
                            .top(pos.y)
                            .w(px(164.0))
                            .p(px(4.0))
                            .rounded(px(6.0))
                            .bg(Theme::bg_popover())
                            .border_1()
                            .border_color(Theme::border_strong())
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .id("lane-ctx-design-mode")
                                    .px(px(8.0))
                                    .py(px(6.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(Theme::accent_purple())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.ui_design.lane_context_menu = None;
                                        if in_design {
                                            this.exit_design_mode();
                                        } else {
                                            this.enter_design_mode(lpid.clone(), lpname.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(if in_design {
                                        "退出设计模式"
                                    } else {
                                        "✦ 进入设计模式"
                                    }),
                            ),
                    )
                    .with_priority(9),
                )
            })
            .when_some(self.render_preview_lightbox(cx), |d, modal| {
                d.child(gpui::deferred(modal).with_priority(12))
            })
    }
}
