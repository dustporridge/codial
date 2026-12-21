mod agent;
use super::composer::Composer;
use gpui::AppContext;
mod modules;
mod workbench;
mod business_domains;
mod spec;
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
        tree_pane::InterfacePopoverState,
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
    Note(u64, u64, Result<serde_json::Value, String>),
    Link(u64, collaboration::Update),
    Specs((u64, u64), &'static str, Result<serde_json::Value,String>),
    Document((u64,u64), &'static str, Result<serde_json::Value,String>),
    DomainWrite(String, Result<(), String>),
    Agent(u64, agent::Update),
    Scanned(Result<(), String>),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum BottomPanelTab {
    #[default]
    Spec,
    Docs,
}

pub struct CodialApp {
    linked: collaboration::Linked,
    specs: specs::Manager,
    notes: knowledge::Notes,
    spec: spec::SpecPanel,
    domains: business_domains::Browser,
    board: workbench::State,
    agent: agent::Agent,
    agent_epoch: u64,
    composer: gpui::Entity<Composer>,
    client: CodialClient,
    tx: mpsc::Sender<AsyncMsg>,
    sse_stop: Arc<AtomicBool>,

    // Server & workspace state
    generation: u64,
    refresh_id: u64,
    scanning: bool,
    selected_feature: Option<String>,
    inspected: Option<String>,
    tree_scroll: gpui::ScrollHandle,
    tree_anchor: gpui::ScrollAnchor,
    reveal_target: Option<String>,
    left_sidebar_width: f32,
    left_sidebar_collapsed: bool,
    left_resizing: Option<(f32, f32)>,
    bottom_panel_open: bool,
    bottom_panel_maximized: bool,
    bottom_panel_height: f32,
    bottom_panel_tab: BottomPanelTab,
    bottom_resizing: Option<(f32, f32)>,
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
    project_menu_open: bool,
    selected_project_filter: Option<String>,
    add_project_modal_open: bool,
    add_project_busy: bool,
    add_project_error: Option<String>,
    add_project_path: gpui::Entity<Composer>,
    add_project_name: gpui::Entity<Composer>,

    // Facts & project tree
    facts: FactsSnapshot,
    tree: Vec<TreeProjectBranch>,
    expanded_nodes: HashSet<String>,
    selected_node_id: Option<String>,
    interface_popover: Option<InterfacePopoverState>,

    // Relations & inspector cache
    relations_cache: HashMap<String, RelationView>,
    relations_loading: HashSet<String>,
    unit_detail_cache: HashMap<String, UnitDetail>,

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
        let composer = cx.new(Composer::new);
        let add_project_path = cx.new(|cx| {
            Composer::field(
                String::new(),
                "输入或浏览选择本地工程目录路径…",
                32.0,
                cx,
            )
        });
        let add_project_name = cx.new(|cx| {
            Composer::field(
                String::new(),
                "工程名称（留空默认取目录名）",
                32.0,
                cx,
            )
        });
        cx.subscribe(&composer, |this, _, _: &super::composer::Submit, cx| {
            this.submit_agent(cx);
            cx.notify();
        })
        .detach();
        let mut app = Self {
            agent: Default::default(),
            agent_epoch: 0,
            composer,
            inspected: None,
            tree_anchor: gpui::ScrollAnchor::for_handle(tree_scroll.clone()),
            tree_scroll,
            reveal_target: None,
            left_sidebar_width: 260.,
            left_sidebar_collapsed: false,
            left_resizing: None,
            bottom_panel_open: false,
            bottom_panel_maximized: false,
            bottom_panel_height: 280.,
            bottom_panel_tab: BottomPanelTab::Spec,
            bottom_resizing: None,
            sidebar_width: 340.,
            sidebar_collapsed: false,
            pane_add_menu: None,
            resizing: None,
            client,
            tx,
            sse_stop,
            generation: 0,
            refresh_id: 0,
            scanning: false,
            linked: Default::default(),
            specs: Default::default(),
            notes: Default::default(),
            spec: Default::default(),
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
            project_menu_open: false,
            selected_project_filter: None,
            add_project_modal_open: false,
            add_project_busy: false,
            add_project_error: None,
            add_project_path,
            add_project_name,
            facts: FactsSnapshot::default(),
            tree: Vec::new(),
            expanded_nodes: HashSet::new(),
            selected_node_id: None,
            interface_popover: None,
            relations_cache: HashMap::new(),
            relations_loading: HashSet::new(),
            unit_detail_cache: HashMap::new(),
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
                Ok(BootstrapData {
                    health,
                    workspace,
                    workspaces,
                    facts,
                })
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::InitialLoaded(refresh_id, res));
        });
    }

    fn trigger_switch_workspace(&mut self, path: String) {
        self.workspace_menu_open = false;
        self.project_menu_open = false;
        self.selected_project_filter = None;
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

    fn trigger_create_default_workspace(&mut self) {
        self.workspace_menu_open = false;
        self.project_menu_open = false;
        self.loading = true;
        self.status_message = "正在新建默认工作区…".into();
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client
                .create_default_workspace()
                .map(|_| "已新建并切换到默认工作区".to_string())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::WorkspaceMutated(res));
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
        self.add_project_error = None;
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let res = client.pick_directory().map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::DirectoryPicked(res));
        });
    }

    fn trigger_add_project(&mut self, cx: &mut Context<Self>) {
        let path = self.add_project_path.read(cx).text.trim().to_string();
        if path.is_empty() {
            self.add_project_error = Some("请先输入或选择工程目录路径".into());
            return;
        }
        let name = self.add_project_name.read(cx).text.trim().to_string();
        self.add_project_busy = true;
        self.add_project_error = None;
        self.status_message = format!("正在添加并扫描工程: {path}");
        let client = self.client.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let opt_name = if name.is_empty() {
                None
            } else {
                Some(name.as_str())
            };
            let res = client
                .add_project(&path, opt_name)
                .map(|_| format!("已添加工程: {path}"))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AsyncMsg::ProjectMutated(res));
        });
    }

    fn trigger_remove_project(&mut self, id: String, name: String) {
        self.project_menu_open = false;
        if self.selected_project_filter.as_deref() == Some(id.as_str()) {
            self.selected_project_filter = None;
        }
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
        if self.relations_cache.contains_key(center_id)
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
            self.selected_node_id = self.board.focus.as_ref().map(|(id, _)| format!("module:{id}"));
            self.selected_feature = self.board.focus.as_ref().and_then(|(_, f)| f.clone());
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
                .filter(|s| !s.starts_with("module:"));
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

    fn handle_async_msg(&mut self, msg: AsyncMsg, cx: &mut Context<Self>) {
        match msg {
            AsyncMsg::Link(epoch, event) => {
                if epoch == self.agent_epoch {
                    self.on_link(event, cx)
                }
            }
            AsyncMsg::Note(epoch, serial, result) => self.receive_note(epoch, serial, result),
            AsyncMsg::Specs(epoch, op, result) => self.specs_response(epoch, op, result, cx),
            AsyncMsg::Document(tag, op, result) => self.doc_response(tag, op, result),
            AsyncMsg::DomainWrite(root, result) => self.domain_written(root, result),
            AsyncMsg::Agent(epoch, msg) => {
                if epoch == self.agent_epoch {
                    self.handle_agent(msg, cx);
                }
            }
            AsyncMsg::Scanned(res) => {
                self.scanning = false;
                match res {
                    Ok(()) => self.trigger_refresh(),
                    Err(e) => self.status_message = format!("扫描失败 · {e}"),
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
                    self.composer.update(cx, |c, cx| c.set(String::new(), cx));
                    self.layout = PaneLayout::default_workbench();
                    self.expanded_nodes.clear();
                    self.canvas_viewports.clear();
                    self.board = Default::default();
                    self.board.mode = self.canvas_prefs.canvas_mode;
                    self.domains = Default::default();
                    self.spec = Default::default();
                    self.specs = Default::default();
                    self.notes = Default::default();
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
                // Auto-expand projects and first two categories on initial load
                if self.expanded_nodes.is_empty() {
                    for p in &self.tree {
                        self.expanded_nodes.insert(format!("proj:{}", p.project_id));
                        self.expanded_nodes.insert(format!("base:{}", p.project_id));
                        for c in p.categories.iter().take(1) {
                            self.expanded_nodes
                                .insert(format!("cat:{}:{}", p.project_id, c.category));
                        }
                    }
                }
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
                self.domains.sync(data.facts.workbench.as_ref());
                self.board.sync(data.facts.workbench.as_ref());
                let unchanged: HashSet<_> = self.facts.project_versions.iter()
                    .filter(|(id,hash)| data.facts.project_versions.get(*id)==Some(*hash))
                    .map(|(id,_)|id.as_str()).collect();
                let keep: HashSet<_> = self.facts.units.iter().filter(|u|unchanged.contains(u.project_id.as_str())).map(|u|u.id.clone())
                    .chain(self.facts.domains.domains.iter().filter(|m|unchanged.contains(m.project_id.as_str())).map(|m|format!("module:{}",m.id)))
                    .chain(self.facts.functional_chains.iter().filter(|f|unchanged.contains(f.project_id.as_str())).map(|f|f.id.clone())).collect();
                self.relations_cache.retain(|id,_|keep.contains(id));
                self.unit_detail_cache.retain(|id,_|keep.contains(id));
                self.facts = data.facts;
                self.refresh_docs();
                if reconnect && self.agent.initialized() {
                    self.init_agent();
                }
                // Re-fetch currently focused canvas node if any, otherwise pick first core/entry unit
                if let Some(current) = self.layout.active_canvas_center().map(str::to_string) {
                    for id in self.layout.canvas_centers() {
                        self.fetch_relations_if_needed(&id);
                    }
                    if let Some(id) = self.inspected.clone() {
                        self.fetch_detail_if_needed(&id);
                    } else if !current.starts_with("module:") {
                        self.fetch_detail_if_needed(&current);
                    }
                } else if let Some(first_unit) = self
                    .tree
                    .iter()
                    .flat_map(|p| p.categories.iter())
                    .flat_map(|c| c.units.iter())
                    .next()
                {
                    let uid = first_unit.unit_id.clone();
                    let label = first_unit.label.clone();
                    self.select_node(uid, label);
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
                self.expanded_nodes.clear();
                self.selected_node_id = None;
                self.selected_project_filter = None;
                self.interface_popover = None;
                self.trigger_refresh();
            }
            AsyncMsg::WorkspaceSwitched(Err(err)) => {
                self.loading = false;
                self.status_message = format!("切换工作区失败: {err}");
            }
            AsyncMsg::WorkspaceMutated(Ok(msg)) => {
                self.expanded_nodes.clear();
                self.selected_node_id = None;
                self.selected_project_filter = None;
                self.interface_popover = None;
                self.status_message = msg;
                self.trigger_refresh();
            }
            AsyncMsg::WorkspaceMutated(Err(err)) => {
                self.loading = false;
                self.status_message = format!("工作区操作失败: {err}");
            }
            AsyncMsg::ProjectMutated(Ok(msg)) => {
                self.add_project_busy = false;
                self.add_project_modal_open = false;
                self.add_project_error = None;
                self.add_project_path
                    .update(cx, |c, cx| c.set(String::new(), cx));
                self.add_project_name
                    .update(cx, |c, cx| c.set(String::new(), cx));
                self.status_message = msg;
                self.trigger_refresh();
            }
            AsyncMsg::ProjectMutated(Err(err)) => {
                self.loading = false;
                self.add_project_busy = false;
                self.add_project_error = Some(err.clone());
                self.status_message = format!("工程操作失败: {err}");
            }
            AsyncMsg::DirectoryPicked(Ok(Some(path))) => {
                let fallback_name = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                self.add_project_path
                    .update(cx, |c, cx| c.set(path.clone(), cx));
                if self.add_project_name.read(cx).text.trim().is_empty() && !fallback_name.is_empty()
                {
                    self.add_project_name
                        .update(cx, |c, cx| c.set(fallback_name, cx));
                }
            }
            AsyncMsg::DirectoryPicked(Ok(None)) => {}
            AsyncMsg::DirectoryPicked(Err(err)) => {
                self.add_project_error = Some(format!("打开目录选择框失败: {err}"));
            }
            AsyncMsg::ServerLaunched(Ok(bin)) => {
                self.status_message = format!("已启动服务端 ({bin})，正在重连…");
                self.trigger_refresh();
            }
            AsyncMsg::ServerLaunched(Err(err)) => {
                self.status_message = format!("启动服务端失败: {err}");
            }
            AsyncMsg::Sse(ServerEvent::WorkspaceChanged) => {
                self.trigger_refresh();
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

    fn render_topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dot_color = if self.connected {
            Theme::accent_green()
        } else {
            Theme::accent_red()
        };

        let bar = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .h(px(36.0))
            .px(px(10.0))
            .bg(Theme::bg_topbar())
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .size(px(8.0))
                            .rounded(px(99.0))
                            .bg(Theme::accent_blue()),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(Theme::text_primary())
                            .child("Codial"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .child(div().size(px(7.0)).rounded(px(99.0)).bg(dot_color))
                            .child(if self.connected {
                                "已连接"
                            } else {
                                "未连接"
                            }),
                    )
                    .when(!self.connected, |row| {
                        row.child(
                            div()
                                .id("launch-server-btn")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .bg(Theme::accent_blue())
                                .text_size(px(11.0))
                                .text_color(Theme::primary_fg())
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.trigger_launch_server();
                                    cx.notify();
                                }))
                                .child("启动本机服务端"),
                        )
                    })
                    .when(
                        self.connected && !self.health.as_ref().is_some_and(|h| h.read_only),
                        |r| {
                            r.child(
                                div()
                                    .id("scan")
                                    .px(px(9.))
                                    .py(px(4.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(Theme::bg_selected())
                                    .text_color(Theme::accent_blue())
                                    .text_size(px(12.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.scanning || this.loading {
                                            return;
                                        }
                                        this.scanning = true;
                                        this.status_message = "正在扫描当前工作区…".into();
                                        let client = this.client.clone();
                                        let tx = this.tx.clone();
                                        std::thread::spawn(move || {
                                            let _ = tx.send(AsyncMsg::Scanned(
                                                client
                                                    .scan()
                                                    .map(|_| ())
                                                    .map_err(|e| e.to_string()),
                                            ));
                                        });
                                        cx.notify();
                                    }))
                                    .child(if self.scanning {
                                        "扫描中…"
                                    } else {
                                        "重新扫描"
                                    }),
                            )
                        },
                    )
                    .child(agent::button(
                        "theme",
                        if Theme::dark() {
                            "☀ 日间"
                        } else {
                            "☾ 夜间"
                        },
                        false,
                        cx,
                        |_, _| Theme::toggle(),
                    ))
                    .child(
                        div()
                            .id("devtools-btn")
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.text_color(Theme::accent_blue()))
                            .child("调试")
                            .on_click(cx.listener(|_, _, window, cx| {
                                crate::ui::devtools::toggle(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("refresh-btn")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(Theme::bg_card())
                            .border_1()
                            .border_color(Theme::border())
                            .text_size(px(11.0))
                            .text_color(Theme::text_primary())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_refresh();
                                cx.notify();
                            }))
                            .child(if self.loading {
                                "同步中…"
                            } else {
                                "刷新"
                            }),
                    ),
            );

        bar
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
                        .w(px(4.0))
                        .flex_none()
                        .h_full()
                        .bg(Theme::border())
                        .cursor_col_resize()
                        .hover(|s| s.bg(Theme::border_active()))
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
                        ),
                    SplitAxis::Vertical => div()
                        .h(px(4.0))
                        .flex_none()
                        .w_full()
                        .bg(Theme::border())
                        .cursor_row_resize()
                        .hover(|s| s.bg(Theme::border_active()))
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
            let settings = tab.kind == TabKind::AgentSettings;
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.layout.select_tab(pane_id, idx);
                        if settings {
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
                            .child(SharedString::from(label)),
                    )
                    .child(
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
                    ),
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

        let is_canvas_pane = group
            .tabs
            .iter()
            .any(|t| matches!(t.kind, TabKind::Canvas { .. } | TabKind::Workbench));
        let split_default_kind = match group.active().map(|t| &t.kind) {
            Some(TabKind::Inspector) => TabKind::Agent,
            Some(TabKind::Agent) => TabKind::Inspector,
            _ => TabKind::Agent,
        };
        let split_h_kind = split_default_kind.clone();
        let split_v_kind = split_default_kind;

        let icon_collapse_sidebar = div()
            .relative()
            .w(px(13.0))
            .h(px(11.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(icon_color)
            .child(
                div()
                    .absolute()
                    .right(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(4.0))
                    .bg(icon_color),
            );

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
                            this.canvas_counter += 1;
                            let title = format!("画布 {}", this.canvas_counter);
                            this.layout.split_pane(
                                pane_id,
                                SplitAxis::Horizontal,
                                TabKind::Canvas {
                                    center_id: this.selected_node_id.clone(),
                                    title,
                                },
                            );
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
                            this.canvas_counter += 1;
                            this.layout.split_pane(
                                pane_id,
                                SplitAxis::Vertical,
                                TabKind::Canvas {
                                    center_id: this.selected_node_id.clone(),
                                    title: format!("画布 {}", this.canvas_counter),
                                },
                            );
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
                            if matches!(split_h_kind, TabKind::Agent) {
                                this.init_agent();
                            }
                            this.layout.split_pane(
                                pane_id,
                                SplitAxis::Horizontal,
                                split_h_kind.clone(),
                            );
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
                            if matches!(split_v_kind, TabKind::Agent) {
                                this.init_agent();
                            }
                            this.layout.split_pane(
                                pane_id,
                                SplitAxis::Vertical,
                                split_v_kind.clone(),
                            );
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
                            .id(("pane-add-inspector", pane_id))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(Theme::text_primary())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pane_add_menu = None;
                                this.layout.add_tab(pane_id, TabKind::Inspector);
                                cx.notify();
                            }))
                            .child("节点详情"),
                    )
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
                TabKind::Workbench => self.render_canvas_tab(tab.id, None, true, cx).into_any_element(),
                TabKind::AgentSettings => self.render_settings(cx).into_any_element(),
                TabKind::Agent => self.agent_panel(cx).into_any_element(),
                TabKind::Canvas { center_id, .. } => self
                    .render_canvas_tab(tab.id, center_id.as_deref(), false, cx)
                    .into_any_element(),
                TabKind::Inspector => div()
                    .id(("inspector", tab.id))
                    .size_full()
                    .child(self.render_inspector_panel(tab.id, cx))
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

    fn render_project_tree_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ws_name = self.current_workspace_name();
        let projects = self
            .workspace
            .as_ref()
            .and_then(|w| w.workspace.as_ref())
            .map(|c| c.projects.as_slice())
            .unwrap_or(&[]);
        let proj_label = if let Some(filter_id) = &self.selected_project_filter {
            projects
                .iter()
                .find(|p| &p.id == filter_id)
                .map(|p| {
                    if p.name.is_empty() {
                        p.id.clone()
                    } else {
                        p.name.clone()
                    }
                })
                .unwrap_or_else(|| format!("全部工程 ({})", projects.len()))
        } else if projects.is_empty() {
            "工程目录".to_string()
        } else {
            format!("全部工程 ({})", projects.len())
        };

        let mut header = div()
            .relative()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel_header())
            .child(agent::button(
                "workspace-details",
                "详情",
                false,
                cx,
                |a, _| a.inspect_overview(None),
            ))
            .child(
                div()
                    .id("tree-ws-dropdown-btn")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(Theme::bg_card())
                    .border_1()
                    .border_color(if self.workspace_menu_open {
                        Theme::border_active()
                    } else {
                        Theme::border()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workspace_menu_open = !this.workspace_menu_open;
                        this.project_menu_open = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::text_primary())
                            .child(SharedString::from(ws_name)),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Theme::text_muted())
                            .child("▾"),
                    ),
            )
            .child(
                div()
                    .id("tree-proj-dropdown-btn")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(Theme::bg_card())
                    .border_1()
                    .border_color(if self.project_menu_open {
                        Theme::border_active()
                    } else {
                        Theme::border()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.project_menu_open = !this.project_menu_open;
                        this.workspace_menu_open = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::text_primary())
                            .child(SharedString::from(proj_label)),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Theme::text_muted())
                            .child("▾"),
                    ),
            );

        if self.workspace_menu_open {
            let mut menu = div()
                .absolute()
                .top(px(36.0))
                .left(px(8.0))
                .right(px(8.0))
                .p(px(5.0))
                .rounded(px(6.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .id("ws-create-default-btn")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::accent_blue())
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.trigger_create_default_workspace();
                            cx.notify();
                        }))
                        .child("+ 新增默认工作区"),
                )
                .child(div().h(px(1.0)).w_full().my(px(2.0)).bg(Theme::border()));

            if self.workspaces.is_empty() {
                menu = menu.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child("暂无已注册工作区"),
                );
            } else {
                for (idx, ws) in self.workspaces.iter().enumerate() {
                    let path = ws.path.clone();
                    let rm_id = ws.id.clone();
                    let rm_path = ws.path.clone();
                    let title = if ws.name.is_empty() {
                        ws.path.clone()
                    } else {
                        ws.name.clone()
                    };
                    let is_current = self
                        .workspace
                        .as_ref()
                        .is_some_and(|cur| cur.root == ws.path);
                    let row_group = SharedString::from(format!("ws-row-{idx}"));
                    menu = menu.child(
                        div()
                            .id(("ws-item", idx))
                            .group(row_group.clone())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(if is_current {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_popover()
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.trigger_switch_workspace(path.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_primary())
                                            .child(SharedString::from(title)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(SharedString::from(ws.path.clone())),
                                    ),
                            )
                            .child(
                                div()
                                    .id(("ws-rm", idx))
                                    .invisible()
                                    .group_hover(row_group, |s| s.visible())
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| {
                                        s.bg(Theme::bg_card()).text_color(Theme::accent_red())
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.trigger_remove_workspace(
                                            rm_id.clone(),
                                            rm_path.clone(),
                                        );
                                        cx.notify();
                                    }))
                                    .child("删除"),
                            ),
                    );
                }
            }
            header = header.child(
                gpui::deferred(
                    menu.occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .with_priority(5),
            );
        }

        if self.project_menu_open {
            let mut menu = div()
                .absolute()
                .top(px(36.0))
                .left(px(8.0))
                .right(px(8.0))
                .p(px(5.0))
                .rounded(px(6.0))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border_strong())
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .id("proj-open-add-modal-btn")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::accent_blue())
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.project_menu_open = false;
                            this.add_project_error = None;
                            this.add_project_modal_open = true;
                            cx.notify();
                        }))
                        .child("+ 新增工程目录"),
                )
                .child(div().h(px(1.0)).w_full().my(px(2.0)).bg(Theme::border()));

            if projects.is_empty() {
                menu = menu.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child("当前工作区暂无工程目录"),
                );
            } else {
                let all_selected = self.selected_project_filter.is_none();
                menu = menu.child(
                    div()
                        .id("proj-filter-all")
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if all_selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_popover()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .text_size(px(11.5))
                        .text_color(Theme::text_primary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.selected_project_filter = None;
                            this.project_menu_open = false;
                            cx.notify();
                        }))
                        .child(format!("全部工程 ({})", projects.len())),
                );
                for (idx, p) in projects.iter().enumerate() {
                    let pid = p.id.clone();
                    let rm_id = p.id.clone();
                    let pname = if p.name.is_empty() {
                        p.id.clone()
                    } else {
                        p.name.clone()
                    };
                    let rm_name = pname.clone();
                    let is_current = self.selected_project_filter.as_deref() == Some(p.id.as_str());
                    let row_group = SharedString::from(format!("proj-row-{idx}"));
                    menu = menu.child(
                        div()
                            .id(("proj-item", idx))
                            .group(row_group.clone())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(if is_current {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_popover()
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_project_filter = Some(pid.clone());
                                this.expanded_nodes.insert(format!("proj:{pid}"));
                                this.project_menu_open = false;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_primary())
                                            .child(SharedString::from(pname)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(SharedString::from(p.path.clone())),
                                    ),
                            )
                            .child(
                                div()
                                    .id(("proj-rm", idx))
                                    .invisible()
                                    .group_hover(row_group, |s| s.visible())
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| {
                                        s.bg(Theme::bg_card()).text_color(Theme::accent_red())
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.trigger_remove_project(rm_id.clone(), rm_name.clone());
                                        cx.notify();
                                    }))
                                    .child("删除"),
                            ),
                    );
                }
            }
            header = header.child(
                gpui::deferred(
                    menu.occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .with_priority(5),
            );
        }

        let mut root = div()
            .id("project-tree-scroll")
            .track_scroll(&self.tree_scroll)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .px(px(0.0))
            .py(px(2.0))
            .gap(px(0.0))
            .bg(Theme::bg_panel());

        let indent_guide = |level: usize| {
            div()
                .absolute()
                .left(px(14.0 + (level.saturating_sub(1) as f32) * 12.0))
                .top_0()
                .bottom_0()
                .w(px(1.0))
                .bg(Theme::border())
                .opacity(0.45)
        };

        let wb_open = self.expanded_nodes.contains("workbench:domains");
        let wb_active = self.layout.active_canvas_center() == Some("__workbench__")
            && self.domains.canvas()
            && self.domains.active.is_none();
        root = root.child(
            div()
                .flex_none()
                .w_full()
                .h(px(24.0))
                .flex()
                .items_center()
                .pl(px(8.0))
                .pr(px(6.0))
                .gap(px(4.0))
                .bg(if wb_active {
                    Theme::bg_selected()
                } else {
                    Theme::bg_panel()
                })
                .hover(|s| s.bg(Theme::bg_hover()))
                .child(
                    div()
                        .id("workbench-open")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(12.0))
                        .text_color(Theme::accent_blue())
                        .cursor_pointer()
                        .child(
                            div()
                                .w(px(14.0))
                                .flex_none()
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .child(if wb_open { "▾" } else { "▸" }),
                        )
                        .child(
                            div()
                                .w(px(14.0))
                                .flex_none()
                                .text_size(px(11.0))
                                .child("▦"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("工作台"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_expand("workbench:domains".to_owned());
                            this.enter_workbench_domain(None);
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("workspace-smart-plan")
                        .flex_none()
                        .h(px(18.0))
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .px(px(6.0))
                        .rounded(px(3.0))
                        .text_size(px(10.5))
                        .text_color(Theme::accent_blue())
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_selected()))
                        .child("✦")
                        .child("智能规划")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_full_plan(cx);
                            cx.notify();
                        })),
                ),
        );
        if wb_open {
            if let Some(wb) = self.facts.workbench.as_ref() {
                for d in &wb.business_domains {
                    let did = d.id.clone();
                    let selected = self.layout.active_canvas_center() == Some("__workbench__")
                        && self.domains.canvas()
                        && self.domains.active.as_deref() == Some(d.id.as_str());
                    root = root.child(
                        div()
                            .id(ElementId::Name(SharedString::from(format!("wb-dom:{}", d.id))))
                            .relative()
                            .flex_none()
                            .w_full()
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .pl(px(20.0))
                            .pr(px(8.0))
                            .cursor_pointer()
                            .bg(if selected {
                                Theme::bg_selected()
                            } else {
                                Theme::bg_panel()
                            })
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.enter_workbench_domain(Some(did.clone()));
                                cx.notify();
                            }))
                            .child(indent_guide(1))
                            .child(
                                div()
                                    .w(px(14.0))
                                    .flex_none()
                                    .text_size(px(11.0))
                                    .text_color(Theme::accent_blue())
                                    .child("◇"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.0))
                                    .text_color(if selected {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .child(SharedString::from(d.name.clone())),
                            )
                            .when(d.dirty, |el| {
                                el.child(
                                    div()
                                        .px(px(4.0))
                                        .rounded(px(3.0))
                                        .bg(Theme::layer_lane_bg("foundation"))
                                        .text_size(px(9.5))
                                        .text_color(Theme::accent_amber())
                                        .child("待复核"),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{}", d.members.len())),
                            ),
                    );
                }
                let has_pending = wb.pending.is_some();
                root = root.child(
                    div()
                        .id("wb-dom-manage")
                        .relative()
                        .flex_none()
                        .w_full()
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .pl(px(20.0))
                        .pr(px(8.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_domain_home();
                            this.layout.show_workbench();
                            this.sync_selection();
                            cx.notify();
                        }))
                        .child(indent_guide(1))
                        .child(
                            div()
                                .w(px(14.0))
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(Theme::text_muted())
                                .child("⚙"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(if has_pending {
                                    Theme::accent_amber()
                                } else {
                                    Theme::text_muted()
                                })
                                .child(if has_pending {
                                    "管理业务域 · 有待审提案"
                                } else if wb.business_domains.is_empty() {
                                    "管理 / 新建业务域"
                                } else {
                                    "管理业务域"
                                }),
                        ),
                );
            }
        }
        root = root.child(self.spec_directory(cx));
        let visible_projects: Vec<&TreeProjectBranch> = self
            .tree
            .iter()
            .filter(|proj| {
                self.selected_project_filter
                    .as_deref()
                    .is_none_or(|id| id == proj.project_id)
            })
            .collect();

        if visible_projects.is_empty() {
            root = root.child(
                div()
                    .p(px(12.0))
                    .text_size(px(12.0))
                    .text_color(Theme::text_muted())
                    .child(if self.connected {
                        "当前工作区暂无已扫描的工程或代码单元"
                    } else {
                        "请先连接本机 codial-server（默认 http://127.0.0.1:3780）"
                    }),
            );
        }

        for proj in visible_projects {
            let proj_key = format!("proj:{}", proj.project_id);
            let proj_open = self.expanded_nodes.contains(&proj_key);
            let proj_key_click = proj_key.clone();
            let plan_proj_id = proj.project_id.clone();
            let plan_proj_name = proj.project_name.clone();
            let plan_btn_id = format!("plan-proj:{}", proj.project_id);
            let detail_project = proj.project_id.clone();

            root = root.child(
                div()
                    .id(ElementId::Name(SharedString::from(proj_key.clone())))
                    .flex_none()
                    .w_full()
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .pl(px(8.0))
                    .pr(px(6.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_expand(proj_key_click.clone());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(14.0))
                            .flex_none()
                            .text_size(px(10.0))
                            .text_color(Theme::text_muted())
                            .child(if proj_open { "▾" } else { "▸" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(SharedString::from(proj.project_name.clone())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "detail-project-{detail_project}"
                            )))
                            .px(px(5.))
                            .rounded(px(3.))
                            .text_size(px(11.))
                            .text_color(Theme::accent_blue())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_selected()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |a, _, _, cx| {
                                cx.stop_propagation();
                                a.inspect_overview(Some(detail_project.clone()));
                                cx.notify();
                            }))
                            .child("详情"),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(SharedString::from(plan_btn_id)))
                            .flex_none()
                            .h(px(18.0))
                            .flex()
                            .items_center()
                            .px(px(5.0))
                            .rounded(px(3.0))
                            .text_size(px(10.5))
                            .text_color(Theme::accent_blue())
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_selected()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.start_project_plan(
                                    plan_proj_id.clone(),
                                    plan_proj_name.clone(),
                                    cx,
                                );
                                cx.notify();
                            }))
                            .child("✦ 规划"),
                    ),
            );

            if !proj_open {
                continue;
            }

            let base = format!("base:{}", proj.project_id);
            root = root.child(self.project_sections(proj, cx));
            if !self.expanded_nodes.contains(&base) {
                continue;
            }
            for cat in &proj.categories {
                let cat_key = format!("cat:{}:{}", proj.project_id, cat.category);
                let cat_open = self.expanded_nodes.contains(&cat_key);
                let cat_key_click = cat_key.clone();
                let cat_color = Theme::layer_color(cat.category);

                root = root.child(
                    div()
                        .id(ElementId::Name(SharedString::from(cat_key.clone())))
                        .relative()
                        .flex_none()
                        .w_full()
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .pl(px(32.0))
                        .pr(px(8.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_expand(cat_key_click.clone());
                            cx.notify();
                        }))
                        .child(indent_guide(1))
                        .child(indent_guide(2))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .w(px(14.0))
                                        .flex_none()
                                        .text_size(px(10.0))
                                        .text_color(cat_color)
                                        .child(if cat_open { "▾" } else { "▸" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_secondary())
                                        .child(Theme::layer_label(cat.category)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .child(format!("{}", cat.units.len())),
                        ),
                );

                if !cat_open {
                    continue;
                }

                for unit in &cat.units {
                    let inspected_base = self
                        .inspected
                        .as_deref()
                        .map(|s| s.split('#').next().unwrap_or(s));
                    let is_selected = inspected_base == Some(unit.unit_id.as_str());
                    let unit_id_click = unit.unit_id.clone();
                    let unit_label_click = unit.label.clone();
                    let method_count = unit.primary_methods.len() + unit.helper_methods.len();

                    let mut row = div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "row-{}",
                            unit.unit_id
                        ))))
                        .relative()
                        .flex_none()
                        .w_full()
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .pl(px(44.0))
                        .pr(px(8.0))
                        .cursor_pointer()
                        .bg(if is_selected {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_panel()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_node(unit_id_click.clone(), unit_label_click.clone());
                            cx.notify();
                        }))
                        .child(indent_guide(1))
                        .child(indent_guide(2))
                        .child(indent_guide(3))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .w(px(14.0))
                                        .flex_none()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if unit.is_interface {
                                            Theme::accent_purple()
                                        } else {
                                            Theme::accent_blue()
                                        })
                                        .child(if unit.is_interface { "I" } else { "C" }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .text_color(if is_selected {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_primary()
                                        })
                                        .child(SharedString::from(unit.label.clone())),
                                ),
                        );

                    let mut right_meta = div().flex().flex_none().items_center().gap(px(5.0));

                    // Purple I / I N badge for implemented interfaces, or 无实现 tag
                    if !unit.interfaces.is_empty() {
                        let badge_label = if unit.interfaces.len() > 1 {
                            format!("I {}", unit.interfaces.len())
                        } else {
                            "I".to_string()
                        };
                        let owner_id = unit.unit_id.clone();
                        let ifaces = unit.interfaces.clone();
                        right_meta = right_meta.child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "iface-badge-{}",
                                    unit.unit_id
                                ))))
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(Theme::accent_purple_dim())
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::accent_purple())
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.interface_popover = Some(InterfacePopoverState {
                                        owner_unit_id: owner_id.clone(),
                                        interfaces: ifaces.clone(),
                                        active_index: 0,
                                    });
                                    cx.notify();
                                }))
                                .child(badge_label),
                        );
                    } else if unit.unimplemented {
                        right_meta = right_meta.child(
                            div()
                                .px(px(4.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .bg(Theme::bg_card())
                                .text_size(px(9.0))
                                .text_color(Theme::text_muted())
                                .child("无实现"),
                        );
                    }

                    if method_count > 0 {
                        right_meta = right_meta.child(
                            div()
                                .text_size(px(10.0))
                                .text_color(Theme::text_muted())
                                .child(method_count.to_string()),
                        );
                    }

                    row = row.child(right_meta);

                    root = root.child(
                        row.anchor_scroll(
                            (self.reveal_target.as_ref() == Some(&unit.unit_id))
                                .then(|| self.tree_anchor.clone()),
                        ),
                    );
                }
            }
        }

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(Theme::bg_panel())
            .child(header)
            .child(root)
            .when(self.workspace_menu_open || self.project_menu_open, |d| {
                d.child(
                    gpui::deferred(
                        div()
                            .id("tree-menu-dismiss-backdrop")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.workspace_menu_open = false;
                                    this.project_menu_open = false;
                                    cx.notify();
                                }),
                            ),
                    )
                    .with_priority(4),
                )
            })
            .when_some(self.interface_popover.as_ref(), |d, pop| {
                d.child(
                    div()
                        .absolute()
                        .top(px(44.))
                        .left(px(8.))
                        .right(px(8.))
                        .max_h(gpui::relative(0.80))
                        .id("interface-overlay")
                        .overflow_y_scroll()
                        .occlude()
                        .child(self.render_interface_popover(pop, cx)),
                )
            })
    }

    fn render_add_project_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.add_project_busy;
        div()
            .id("add-project-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.add_project_busy {
                    this.add_project_modal_open = false;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("add-project-dialog")
                    .w(px(440.0))
                    .p(px(16.0))
                    .rounded(px(8.0))
                    .bg(Theme::bg_popover())
                    .border_1()
                    .border_color(Theme::border_strong())
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child("新增工程目录"),
                            )
                            .child(
                                div()
                                    .id("add-project-close")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| {
                                        s.bg(Theme::bg_hover()).text_color(Theme::text_primary())
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.add_project_busy {
                                            this.add_project_modal_open = false;
                                            cx.notify();
                                        }
                                    }))
                                    .child("×"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_secondary())
                                    .child("工程目录路径"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(Theme::border())
                                            .bg(Theme::bg_card())
                                            .child(self.add_project_path.clone()),
                                    )
                                    .child(
                                        div()
                                            .id("add-project-browse")
                                            .px(px(10.0))
                                            .h(px(34.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.0))
                                            .bg(Theme::bg_card())
                                            .border_1()
                                            .border_color(Theme::border())
                                            .cursor_pointer()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_primary())
                                            .hover(|s| s.bg(Theme::bg_hover()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if !this.add_project_busy {
                                                    this.trigger_pick_directory();
                                                    cx.notify();
                                                }
                                            }))
                                            .child("浏览…"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_secondary())
                                    .child("工程名称（可选）"),
                            )
                            .child(
                                div()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(Theme::border())
                                    .bg(Theme::bg_card())
                                    .child(self.add_project_name.clone()),
                            ),
                    )
                    .when_some(self.add_project_error.as_ref(), |d, err| {
                        d.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::accent_red())
                                .child(SharedString::from(err.clone())),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .pt(px(4.0))
                            .child(
                                div()
                                    .id("add-project-cancel")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(Theme::bg_card())
                                    .border_1()
                                    .border_color(Theme::border())
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_secondary())
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.add_project_busy {
                                            this.add_project_modal_open = false;
                                            cx.notify();
                                        }
                                    }))
                                    .child("取消"),
                            )
                            .child(
                                div()
                                    .id("add-project-submit")
                                    .px(px(14.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(Theme::accent_blue())
                                    .cursor_pointer()
                                    .when(busy, |d| d.opacity(0.6))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::primary_fg())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.add_project_busy {
                                            this.trigger_add_project(cx);
                                            cx.notify();
                                        }
                                    }))
                                    .child(if busy { "添加并扫描中…" } else { "添加并扫描" }),
                            ),
                    ),
            )
    }

    fn render_interface_popover(
        &self,
        pop: &InterfacePopoverState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .mb(px(6.0))
            .rounded(px(6.0))
            .bg(Theme::bg_popover())
            .border_1()
            .border_color(Theme::accent_purple());

        if pop.interfaces.len() > 1 {
            let mut tab_row = div().flex().items_center().gap(px(4.0));
            for (idx, iface) in pop.interfaces.iter().enumerate() {
                let active = idx == pop.active_index;
                tab_row = tab_row.child(
                    div()
                        .id(("iface-pop-tab", idx))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if active {
                            Theme::accent_purple_dim()
                        } else {
                            Theme::bg_card()
                        })
                        .text_size(px(10.0))
                        .text_color(if active {
                            Theme::accent_purple()
                        } else {
                            Theme::text_secondary()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = &mut this.interface_popover {
                                p.active_index = idx;
                            }
                            cx.notify();
                        }))
                        .child(SharedString::from(iface.name.clone())),
                );
            }
            card = card.child(tab_row);
        }

        if let Some(iface) = pop.active() {
            let iface_id = iface.interface_id.clone();
            let iface_name = iface.name.clone();
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::accent_purple())
                                    .child("«interface»"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(SharedString::from(iface.name.clone())),
                            ),
                    )
                    .child(
                        div()
                            .id("iface-pop-close")
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_muted())
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.interface_popover = None;
                                cx.notify();
                            }))
                            .child("×"),
                    ),
            );

            card = card.child(
                div()
                    .text_size(px(10.0))
                    .text_color(Theme::text_muted())
                    .child(format!("实现类 ({})", iface.implementations.len())),
            );

            for (idx, imp) in iface.implementations.iter().enumerate() {
                let is_cur = imp.unit_id == pop.owner_unit_id;
                let imp_id = imp.unit_id.clone();
                let imp_label = imp.label.clone();
                card = card.child(
                    div()
                        .id(("iface-pop-impl", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(if is_cur {
                            Theme::bg_selected()
                        } else {
                            Theme::bg_card()
                        })
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.inspect_card(&imp_id, true, window, cx);
                            this.select_node(imp_id.clone(), imp_label.clone());
                            this.interface_popover = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Theme::accent_blue())
                                        .child("C"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_primary())
                                        .child(SharedString::from(imp.label.clone())),
                                ),
                        )
                        .when(is_cur, |r| {
                            r.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(Theme::accent_blue())
                                    .child("当前"),
                            )
                        }),
                );
            }

            if !iface.methods.is_empty() {
                card = card.child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(10.0))
                        .text_color(Theme::text_muted())
                        .child("接口方法"),
                );
                for (index, mname) in iface.methods.iter().enumerate() {
                    let id = format!("{}#{}", iface.interface_id, mname);
                    let label = format!("{}.{}", iface.name, mname);
                    card = card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .pl(px(6.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .id(("declaration", index))
                            .cursor_pointer()
                            .hover(|d| d.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_node(id.clone(), label.clone());
                                cx.notify();
                            }))
                            .child(div().text_color(Theme::accent_green()).child("ƒ"))
                            .child(format!("{mname}()")),
                    );
                }
            }

            card = card.child(
                div()
                    .id("iface-pop-graph-btn")
                    .mt(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(Theme::accent_purple_dim())
                    .text_size(px(11.0))
                    .text_color(Theme::accent_purple())
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_node(iface_id.clone(), iface_name.clone());
                        this.interface_popover = None;
                        cx.notify();
                    }))
                    .child("查看接口关系图 ↗"),
            );
        }

        card
    }

    fn render_canvas_tab(
        &self,
        tab_id: u64,
        center_id: Option<&str>,
        workbench: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let vp = self.viewport_for(tab_id);

        let view_opt = center_id.and_then(|id| self.relations_cache.get(id));
        let is_loading = center_id.is_some_and(|id| self.relations_loading.contains(id));

        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        let wheel_bounds = bounds.clone();
        let mut surface = div()
            .id(ElementId::Name(SharedString::from(format!(
                "canvas-surface-{tab_id}"
            ))))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(Theme::bg_canvas())
            .child(
                canvas(
                    move |b, _, _| measured.set(b),
                    |b, _, window, _| {
                        let dot = if Theme::dark() {
                            gpui::rgba(0xffffff0e)
                        } else {
                            gpui::rgba(0x0f172a19)
                        };
                        let w: f32 = b.size.width.into();
                        let h: f32 = b.size.height.into();
                        for x in (10..w as usize).step_by(20) {
                            for y in (10..h as usize).step_by(20) {
                                window.paint_quad(gpui::fill(
                                    Bounds::new(
                                        b.origin + point(px(x as f32), px(y as f32)),
                                        gpui::size(px(1.4), px(1.4)),
                                    ),
                                    dot,
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_scroll(cx.listener(move |this, ev: &gpui::ScrollEvent, _, cx| {
                let origin = wheel_bounds.get().origin;
                let delta: f32 = ev.delta.pixel_delta(px(18.)).y.into();
                let v = this.viewport_mut(tab_id);
                v.auto_fit = false;
                v.zoom_at(
                    (ev.position.x - origin.x).into(),
                    (ev.position.y - origin.y).into(),
                    v.zoom * (delta * 0.003).exp(),
                );
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging_canvas = None),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, _cx| {
                    let cur = this.viewport_mut(tab_id).clone();
                    this.dragging_canvas = Some((tab_id, ev.position, cur.pan_x, cur.pan_y));
                }),
            );

        if workbench {
            return self.render_board(surface, tab_id, vp, bounds, cx);
        }
        if let Some(raw_view) = view_opt {
            let enriched_view = enrich_interface_methods(raw_view, &self.facts);
            let view = &enriched_view;
            let diagram = layout_relation_view_filtered(view, vp.vertical, vp.filter);
            let focus = vp
                .feature
                .as_ref()
                .and_then(|id| view.feature_focus.get(id));
            let selected_edge = vp.selected_edge.clone();
            let hovered_edge = vp.hovered_edge.clone();
            let is_module = center_id.is_some_and(|id| id.starts_with("module:"));
            let zoom = vp.zoom;
            let pan_x = vp.pan_x;
            let pan_y = vp.pan_y;
            if hovered_edge.is_some() {
                surface = surface.cursor_pointer();
            }
            for lane in &diagram.lanes {
                let color = Theme::layer_color(lane.layer);
                surface = surface.child(
                    div()
                        .absolute()
                        .left(px(pan_x + lane.x * zoom))
                        .top(px(pan_y + lane.y * zoom))
                        .w(px(lane.width * zoom))
                        .h(px(lane.height * zoom))
                        .rounded(px(10. * zoom))
                        .bg(Theme::layer_lane_bg(lane.layer))
                        .border_1()
                        .border_color(Theme::layer_border(lane.layer))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8. * zoom))
                                .px(px(12. * zoom))
                                .h(px(34. * zoom))
                                .text_size(px(12. * zoom))
                                .text_color(color)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(Theme::layer_label(lane.layer))
                                .child(
                                    div()
                                        .text_color(Theme::text_muted())
                                        .child(lane.count.to_string()),
                                ),
                        ),
                );
            }
            let rects: HashMap<_, _> = diagram
                .nodes
                .iter()
                .map(|n| (n.node.id.as_str(), n))
                .collect();
            let corridors = super::routing::Corridors::new(&diagram, vp.vertical);
            let mut hit_targets: Vec<((String, String, String), Vec<(f32, f32)>)> = Vec::new();
            let mut segments: Vec<_> = view
                .edges
                .iter()
                .filter_map(|edge| {
                    let a = rects.get(edge.from.as_str())?;
                    let b = rects.get(edge.to.as_str())?;
                    if edge.from == edge.to {
                        return None;
                    }
                    let path = corridors.path(a, b);
                    let edge_key = (edge.from.clone(), edge.to.clone(), edge.kind.clone());
                    hit_targets.push((edge_key.clone(), path.clone()));

                    let is_selected_edge = selected_edge.as_ref() == Some(&edge_key);
                    let is_hovered_edge = hovered_edge.as_ref() == Some(&edge_key);
                    let in_feature_focus = focus.is_some_and(|f| {
                        f.edges
                            .iter()
                            .any(|[s, t]| s == &edge.from && t == &edge.to)
                    });
                    let active = is_selected_edge || in_feature_focus;
                    let dimmed = !is_hovered_edge
                        && ((selected_edge.is_some() && !is_selected_edge)
                            || (focus.is_some() && !in_feature_focus));

                    let sem_layer = super::routing::edge_semantic_layer(
                        a.node.effective_layer(),
                        b.node.effective_layer(),
                    );
                    let mut color = Theme::layer_color(sem_layer);
                    color.a = if active || is_hovered_edge {
                        1.0
                    } else if dimmed {
                        0.20
                    } else {
                        0.66
                    };
                    let style = super::routing::uml_edge_style(&edge.kind);
                    Some((path, style, active, is_hovered_edge, color))
                })
                .collect();
            let visible_edge_count = segments.len();
            segments.sort_by_key(|(_, _, active, hovered, _)| (*active, *hovered));

            let click_bounds = bounds.clone();
            let hover_bounds = bounds.clone();
            let hit_targets = std::rc::Rc::new(hit_targets);
            let hover_targets = hit_targets.clone();
            surface = surface
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    if let Some((drag_tab, start_pos, orig_x, orig_y)) = this.dragging_canvas {
                        if drag_tab == tab_id {
                            let dx: f32 = (ev.position.x - start_pos.x).into();
                            let dy: f32 = (ev.position.y - start_pos.y).into();
                            let entry = this.viewport_mut(tab_id);
                            entry.auto_fit = false;
                            entry.pan_x = orig_x + dx;
                            entry.pan_y = orig_y + dy;
                            cx.notify();
                        }
                    } else {
                        let origin = hover_bounds.get().origin;
                        let sx: f32 = (ev.position.x - origin.x).into();
                        let sy: f32 = (ev.position.y - origin.y).into();
                        let v = this.viewport_mut(tab_id);
                        let gx = (sx - v.pan_x) / v.zoom;
                        let gy = (sy - v.pan_y) / v.zoom;
                        let next_hover =
                            super::routing::hit_test_edge(&hover_targets, (gx, gy), 8.0 / v.zoom)
                                .map(|idx| hover_targets[idx].0.clone());
                        if v.hovered_edge != next_hover {
                            v.hovered_edge = next_hover;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseUpEvent, _, cx| {
                        let was_click =
                            this.dragging_canvas.is_some_and(|(drag_tab, start_pos, _, _)| {
                                drag_tab == tab_id && {
                                    let dx: f32 = (ev.position.x - start_pos.x).into();
                                    let dy: f32 = (ev.position.y - start_pos.y).into();
                                    dx.hypot(dy) < 5.0
                                }
                            });
                        this.dragging_canvas = None;
                        if was_click {
                            let origin = click_bounds.get().origin;
                            let sx: f32 = (ev.position.x - origin.x).into();
                            let sy: f32 = (ev.position.y - origin.y).into();
                            let v = this.viewport_mut(tab_id);
                            let gx = (sx - v.pan_x) / v.zoom;
                            let gy = (sy - v.pan_y) / v.zoom;
                            let hit =
                                super::routing::hit_test_edge(&hit_targets, (gx, gy), 8.0 / v.zoom);
                            if let Some(idx) = hit {
                                let key = hit_targets[idx].0.clone();
                                if v.selected_edge.as_ref() == Some(&key) {
                                    v.selected_edge = None;
                                } else {
                                    v.selected_edge = Some(key);
                                }
                            } else {
                                v.selected_edge = None;
                            }
                            cx.notify();
                        }
                    }),
                );

            surface = surface.child(
                canvas(
                    move |_, _, _| segments,
                    move |bounds, segments, window, _| {
                        use super::routing::{UmlLineStyle, UmlMarker};
                        let pos = |x: f32, y: f32| {
                            point(
                                bounds.origin.x + px(pan_x + x * zoom),
                                bounds.origin.y + px(pan_y + y * zoom),
                            )
                        };
                        for (points, style, active, hovered, color) in segments {
                            if points.len() < 2 {
                                continue;
                            }
                            if hovered || active {
                                let mut halo = PathBuilder::stroke(px(if active { 6.0 } else { 5.2 }));
                                halo.move_to(pos(points[0].0, points[0].1));
                                for &(x, y) in &points[1..] {
                                    halo.line_to(pos(x, y));
                                }
                                let mut halo_color = color;
                                halo_color.a = if active { 0.22 } else { 0.18 };
                                if let Ok(shape) = halo.build() {
                                    window.paint_path(shape, halo_color);
                                }
                            }
                            let stroke_w = if active {
                                2.4
                            } else if hovered {
                                2.15
                            } else {
                                1.45
                            };
                            let mut path = PathBuilder::stroke(px(stroke_w));
                            let (x2, y2) = points[points.len() - 1];
                            let (x1, y1) = points[points.len() - 2];
                            let seg_len = (x2 - x1).hypot(y2 - y1).max(1.0);
                            let dx = (x2 - x1) / seg_len;
                            let dy = (y2 - y1) / seg_len;

                            let trim_end: f32 = match style.marker {
                                UmlMarker::HollowTriangle => 10.0,
                                UmlMarker::SolidDiamond | UmlMarker::HollowDiamond => 12.0,
                                UmlMarker::SolidArrow => 7.0,
                                UmlMarker::OpenArrow | UmlMarker::None => 0.0,
                            };

                            match style.line {
                                UmlLineStyle::Dashed | UmlLineStyle::Dotted => {
                                    let (dash, step) = if style.line == UmlLineStyle::Dotted {
                                        (2.2, 6.0)
                                    } else {
                                        (6.0, 10.0)
                                    };
                                    for (i, pair) in points.windows(2).enumerate() {
                                        let ((x, y), (u, v)) = (pair[0], pair[1]);
                                        let length = (u - x).hypot(v - y);
                                        if length <= 0.1 {
                                            continue;
                                        }
                                        let end = if i + 2 == points.len() {
                                            (length - trim_end).max(0.0)
                                        } else {
                                            length
                                        };
                                        let at = |t: f32| {
                                            pos(
                                                x + (u - x) * t / length,
                                                y + (v - y) * t / length,
                                            )
                                        };
                                        let mut t = 0.0;
                                        while t < end {
                                            path.move_to(at(t));
                                            path.line_to(at((t + dash).min(end)));
                                            t += step;
                                        }
                                    }
                                }
                                UmlLineStyle::Solid => {
                                    path.move_to(pos(points[0].0, points[0].1));
                                    for triple in points.windows(3) {
                                        let (x, y) = triple[1];
                                        let toward = |(u, v): (f32, f32)| {
                                            let ratio = (6. / (u - x).hypot(v - y).max(1.0)).min(0.5);
                                            pos(x + (u - x) * ratio, y + (v - y) * ratio)
                                        };
                                        path.line_to(toward(triple[0]));
                                        path.cubic_bezier_to(
                                            toward(triple[2]),
                                            pos(x, y),
                                            pos(x, y),
                                        );
                                    }
                                    let ex = x2 - dx * trim_end.min(seg_len);
                                    let ey = y2 - dy * trim_end.min(seg_len);
                                    path.line_to(pos(ex, ey));
                                }
                            }

                            let tip = pos(x2, y2);
                            match style.marker {
                                UmlMarker::HollowTriangle => {
                                    let left = pos(x2 - dx * 10.0 - dy * 5.0, y2 - dy * 10.0 + dx * 5.0);
                                    let right = pos(x2 - dx * 10.0 + dy * 5.0, y2 - dy * 10.0 - dx * 5.0);
                                    path.move_to(left);
                                    path.line_to(tip);
                                    path.line_to(right);
                                    path.line_to(left);
                                }
                                UmlMarker::HollowDiamond => {
                                    let ml = pos(x2 - dx * 6.0 - dy * 4.5, y2 - dy * 6.0 + dx * 4.5);
                                    let back = pos(x2 - dx * 12.0, y2 - dy * 12.0);
                                    let mr = pos(x2 - dx * 6.0 + dy * 4.5, y2 - dy * 6.0 - dx * 4.5);
                                    path.move_to(tip);
                                    path.line_to(ml);
                                    path.line_to(back);
                                    path.line_to(mr);
                                    path.line_to(tip);
                                }
                                UmlMarker::OpenArrow => {
                                    let left = pos(x2 - dx * 8.5 - dy * 4.2, y2 - dy * 8.5 + dx * 4.2);
                                    let right = pos(x2 - dx * 8.5 + dy * 4.2, y2 - dy * 8.5 - dx * 4.2);
                                    path.move_to(left);
                                    path.line_to(tip);
                                    path.line_to(right);
                                }
                                UmlMarker::SolidArrow | UmlMarker::SolidDiamond | UmlMarker::None => {}
                            }

                            if let Ok(shape) = path.build() {
                                window.paint_path(shape, color);
                            }

                            match style.marker {
                                UmlMarker::SolidArrow => {
                                    let mut fill = PathBuilder::fill();
                                    let left = pos(x2 - dx * 9.0 - dy * 4.2, y2 - dy * 9.0 + dx * 4.2);
                                    let right = pos(x2 - dx * 9.0 + dy * 4.2, y2 - dy * 9.0 - dx * 4.2);
                                    fill.move_to(tip);
                                    fill.line_to(left);
                                    fill.line_to(right);
                                    fill.close();
                                    if let Ok(shape) = fill.build() {
                                        window.paint_path(shape, color);
                                    }
                                }
                                UmlMarker::SolidDiamond => {
                                    let mut fill = PathBuilder::fill();
                                    let ml = pos(x2 - dx * 6.0 - dy * 4.5, y2 - dy * 6.0 + dx * 4.5);
                                    let back = pos(x2 - dx * 12.0, y2 - dy * 12.0);
                                    let mr = pos(x2 - dx * 6.0 + dy * 4.5, y2 - dy * 6.0 - dx * 4.5);
                                    fill.move_to(tip);
                                    fill.line_to(ml);
                                    fill.line_to(back);
                                    fill.line_to(mr);
                                    fill.close();
                                    if let Ok(shape) = fill.build() {
                                        window.paint_path(shape, color);
                                    }
                                }
                                _ => {}
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
            let (gw, gh) = (diagram.width, diagram.height);
            let center_changed = vp.last_center.as_deref() != center_id;
            if (!vp.initialized || center_changed || vp.auto_fit) && gw > 0. {
                let entity = cx.entity();
                let next_center = center_id.map(str::to_string);
                surface = surface.child(
                    canvas(
                        move |b, window, _| {
                            let width: f32 = b.size.width.into();
                            let height: f32 = b.size.height.into();
                            if width <= 10. || height <= 10. {
                                return;
                            }
                            window.on_next_frame(move |_, cx| {
                                entity.update(cx, |app, cx| {
                                    let vp = app.viewport_mut(tab_id);
                                    let changed = vp.last_center != next_center;
                                    let resized = (width - vp.last_bounds.0).abs() > 2.
                                        || (height - vp.last_bounds.1).abs() > 2.
                                        || (gw - vp.last_content.0).abs() > 2.
                                        || (gh - vp.last_content.1).abs() > 2.;
                                    if !vp.initialized || changed || (vp.auto_fit && resized) {
                                        vp.fit(width, height, gw, gh);
                                        vp.initialized = true;
                                        vp.last_bounds = (width, height);
                                        vp.last_content = (gw, gh);
                                        if changed {
                                            vp.last_center = next_center.clone();
                                            vp.selected_edge = None;
                                            vp.hovered_edge = None;
                                        }
                                        cx.notify();
                                    }
                                })
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                );
            }

            // Top-left compact status & active selection pills
            let mut left_info = div()
                .absolute()
                .left(px(12.))
                .top(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(9.))
                .py(px(4.))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border())
                .rounded(px(6.))
                .text_size(px(11.))
                .text_color(Theme::text_muted())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(format!(
                    "{} 节点 · {} 关系",
                    diagram.nodes.len(),
                    visible_edge_count
                ));
            if let Some(feature) = &vp.feature {
                let label = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .find(|m| Some(format!("module:{}", m.id).as_str()) == center_id)
                    .and_then(|m| m.chain_ids.iter().find(|r| &r.chain_id == feature))
                    .and_then(|r| r.name.clone())
                    .or_else(|| {
                        self.facts
                            .functional_chains
                            .iter()
                            .find(|f| &f.id == feature)
                            .map(|f| f.label.clone())
                    })
                    .unwrap_or_default();
                left_info = left_info.child(
                    div()
                        .id(("clear-focus", tab_id))
                        .cursor_pointer()
                        .text_color(Theme::accent_blue())
                        .child(format!("{label}  ×"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.viewport_mut(tab_id).feature = None;
                            this.selected_feature = None;
                            cx.notify();
                        })),
                );
            }
            if let Some((from_id, to_id, kind)) = &selected_edge {
                let from_label = rects
                    .get(from_id.as_str())
                    .map(|p| p.node.label.as_str())
                    .unwrap_or(from_id.as_str());
                let to_label = rects
                    .get(to_id.as_str())
                    .map(|p| p.node.label.as_str())
                    .unwrap_or(to_id.as_str());
                let rel_name = super::routing::uml_edge_style(kind)
                    .legend_label
                    .unwrap_or(kind.as_str());
                left_info = left_info.child(
                    div()
                        .id(("clear-edge", tab_id))
                        .cursor_pointer()
                        .text_color(Theme::accent_blue())
                        .child(format!("{from_label} —[{rel_name}]→ {to_label}  ×"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.canvas_viewports
                                .entry(tab_id)
                                .or_default()
                                .selected_edge = None;
                            cx.notify();
                        })),
                );
            }

            // Top-right unified toolbar: chain depth + mount layer toggles + direction/fit/zoom icons
            let ic = Theme::text_secondary();
            let icon_dir = if vp.vertical {
                // Vertical flow icon: two stacked blocks connected vertically
                div()
                    .relative()
                    .w(px(12.0))
                    .h(px(12.0))
                    .child(
                        div()
                            .absolute()
                            .left(px(2.0))
                            .top(px(0.5))
                            .w(px(8.0))
                            .h(px(3.5))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(5.5))
                            .top(px(4.0))
                            .w(px(1.0))
                            .h(px(4.0))
                            .bg(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(2.0))
                            .top(px(8.0))
                            .w(px(8.0))
                            .h(px(3.5))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
            } else {
                // Horizontal flow icon: two side-by-side blocks connected horizontally
                div()
                    .relative()
                    .w(px(12.0))
                    .h(px(12.0))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.5))
                            .top(px(2.0))
                            .w(px(3.5))
                            .h(px(8.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(4.0))
                            .top(px(5.5))
                            .w(px(4.0))
                            .h(px(1.0))
                            .bg(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(8.0))
                            .top(px(2.0))
                            .w(px(3.5))
                            .h(px(8.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
            };
            let icon_fit = canvas_icon_fit(if vp.auto_fit {
                Theme::accent_blue()
            } else {
                ic
            });
            let icon_minus = canvas_icon_minus(ic);
            let icon_plus_zoom = canvas_icon_plus(ic);

            let fit_bounds = bounds.clone();
            let zoom_out_bounds = bounds.clone();
            let zoom_in_bounds = bounds.clone();
            let zoom_pct = (vp.zoom * 100.0).round() as i32;
            let cur_mode = vp.filter.mode;
            let show_data = vp.filter.show_data;
            let show_support = vp.filter.show_support;

            let mode_btn = |id: &'static str, label: &'static str, target_mode: CanvasNodeMode| {
                let active = cur_mode == target_mode;
                div()
                    .id((id, tab_id))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .when(active, |d| {
                        d.bg(Theme::bg_selected())
                            .text_color(Theme::accent_blue())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_workbench_mode(target_mode, tab_id);
                        cx.notify();
                    }))
                    .child(label)
            };

            let right_toolbar = div()
                .absolute()
                .right(px(12.))
                .top(px(9.))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(4.))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border())
                .rounded(px(6.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(mode_btn("mode-min", "精简", CanvasNodeMode::Minimal))
                .child(mode_btn("mode-std", "标准", CanvasNodeMode::Standard))
                .child(mode_btn("mode-full", "完整", CanvasNodeMode::Full))
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(Theme::border()))
                .child(
                    div()
                        .id(("toggle-data", tab_id))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .when(show_data, |d| {
                            d.bg(Theme::layer_tint("data"))
                                .text_color(Theme::layer_color("data"))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!show_data, |d| {
                            d.text_color(Theme::text_muted())
                                .hover(|s| s.bg(Theme::bg_hover()))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let next = !this.viewport_for(tab_id).filter.show_data;
                            this.canvas_prefs.show_data = next;
                            save_canvas_prefs(&this.canvas_prefs);
                            let v = this.viewport_mut(tab_id);
                            v.filter.show_data = next;
                            v.initialized = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(if show_data {
                                    Theme::layer_color("data")
                                } else {
                                    Theme::border_strong()
                                }),
                        )
                        .child("数据体"),
                )
                .child(
                    div()
                        .id(("toggle-support", tab_id))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .when(show_support, |d| {
                            d.bg(Theme::layer_tint("support"))
                                .text_color(Theme::layer_color("support"))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!show_support, |d| {
                            d.text_color(Theme::text_muted())
                                .hover(|s| s.bg(Theme::bg_hover()))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let next = !this.viewport_for(tab_id).filter.show_support;
                            this.canvas_prefs.show_support = next;
                            save_canvas_prefs(&this.canvas_prefs);
                            let v = this.viewport_mut(tab_id);
                            v.filter.show_support = next;
                            v.initialized = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(if show_support {
                                    Theme::layer_color("support")
                                } else {
                                    Theme::border_strong()
                                }),
                        )
                        .child("支撑层"),
                )
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(Theme::border()))
                .child(
                    div()
                        .id(("direction", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let v = this.viewport_mut(tab_id);
                            v.vertical = !v.vertical;
                            v.initialized = false;
                            cx.notify();
                        }))
                        .child(icon_dir),
                )
                .child(
                    div()
                        .id(("fit", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .when(vp.auto_fit, |d| d.bg(Theme::bg_selected()))
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let size = fit_bounds.get().size;
                            let v = this.viewport_mut(tab_id);
                            v.auto_fit = !v.auto_fit;
                            if v.auto_fit {
                                let w: f32 = size.width.into();
                                let h: f32 = size.height.into();
                                v.fit(w, h, gw, gh);
                                v.last_bounds = (w, h);
                                v.last_content = (gw, gh);
                            }
                            cx.notify();
                        }))
                        .child(icon_fit),
                )
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(Theme::border()))
                .child(
                    div()
                        .id(("zoom-out", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let size = zoom_out_bounds.get().size;
                            let cx_pt: f32 = f32::from(size.width) * 0.5;
                            let cy_pt: f32 = f32::from(size.height) * 0.5;
                            let e = this.viewport_mut(tab_id);
                            e.auto_fit = false;
                            e.zoom_at(cx_pt, cy_pt, e.zoom * 0.85);
                            cx.notify();
                        }))
                        .child(icon_minus),
                )
                .child(
                    div()
                        .px(px(2.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_secondary())
                        .child(format!("{zoom_pct}%")),
                )
                .child(
                    div()
                        .id(("zoom-in", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let size = zoom_in_bounds.get().size;
                            let cx_pt: f32 = f32::from(size.width) * 0.5;
                            let cy_pt: f32 = f32::from(size.height) * 0.5;
                            let e = this.viewport_mut(tab_id);
                            e.auto_fit = false;
                            e.zoom_at(cx_pt, cy_pt, e.zoom * 1.18);
                            cx.notify();
                        }))
                        .child(icon_plus_zoom),
                );
            let positioned = diagram.nodes;
            // UML Class / Interface cards layer
            for item in positioned {
                let n = &item.node;
                let in_feature = focus.is_some_and(|f| f.nodes.contains(&n.id));
                let in_selected_edge = selected_edge
                    .as_ref()
                    .is_some_and(|(from_id, to_id, _)| from_id == &n.id || to_id == &n.id);
                let in_hovered_edge = hovered_edge
                    .as_ref()
                    .is_some_and(|(from_id, to_id, _)| from_id == &n.id || to_id == &n.id);
                let card_dimmed = !in_hovered_edge
                    && ((focus.is_some() && !in_feature)
                        || (selected_edge.is_some() && !in_selected_edge));
                let is_center = in_feature
                    || in_selected_edge
                    || in_hovered_edge
                    || (!is_module
                        && self.inspected.is_none()
                        && view.center.as_ref().is_some_and(|c| c.id == n.id));
                let is_contract = n.is_contract();
                let layer = n.effective_layer();
                let accent = Theme::layer_color(layer);
                let header_bg = Theme::layer_tint(layer);
                let card_border = Theme::layer_border(layer);

                let node_id = n.id.clone();
                let inspected = self
                    .inspected
                    .as_ref()
                    .is_some_and(|id| id.split('#').next() == Some(&n.id));

                let mut card = div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "cnode-{tab_id}-{}",
                        n.id
                    ))))
                    .absolute()
                    .left(px(pan_x + item.x * zoom))
                    .top(px(pan_y + item.y * zoom))
                    .w(px(item.width * zoom))
                    .h(px(item.height * zoom))
                    .when(card_dimmed, |d| d.opacity(0.32))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .rounded(px(6.0))
                    .bg(Theme::bg_card())
                    .when(in_selected_edge || in_feature, |d| d.border_2())
                    .when(!in_selected_edge && !in_feature, |d| d.border_1())
                    .border_color(if in_selected_edge {
                        accent
                    } else if inspected {
                        Theme::accent_amber()
                    } else if is_center {
                        accent
                    } else {
                        card_border
                    })
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.canvas_viewports
                                .entry(tab_id)
                                .or_default()
                                .selected_edge = None;
                            this.inspect_card(&node_id, event.click_count() > 1, window, cx);
                            cx.notify();
                        }),
                    )
                    .child(div().h(px(3.5 * zoom)).w_full().bg(accent))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .px(px(8.0 * zoom))
                            .h(px(if is_contract { 53. * zoom } else { 38. * zoom }))
                            .justify_center()
                            .bg(header_bg)
                            .border_b_1()
                            .border_color(card_border)
                            .when(is_contract, |h| {
                                h.child(
                                    div()
                                        .text_size(px(9.0 * zoom))
                                        .text_color(accent)
                                        .child("«interface»"),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0 * zoom))
                                    .child(
                                        div()
                                            .text_size(px(12.0 * zoom))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .min_w_0()
                                            .truncate()
                                            .text_color(Theme::text_primary())
                                            .child(SharedString::from(n.label.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.0 * zoom))
                                            .text_color(accent)
                                            .child(Theme::layer_label(layer)),
                                    ),
                            ),
                    );

                let (visible_fields, hidden_fields) = partition_node_fields(n, vp.filter.mode);
                if !visible_fields.is_empty() {
                    let mut fbox = div()
                        .flex()
                        .flex_col()
                        .px(px(8.0 * zoom))
                        .py(px(3.0 * zoom));
                    for f in visible_fields {
                        fbox = fbox.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0 * zoom))
                                .h(px(20.0 * zoom))
                                .px(px(4.0 * zoom))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0 * zoom))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(9.5 * zoom))
                                                .text_color(accent)
                                                .child("•"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5 * zoom))
                                                .text_color(Theme::text_primary())
                                                .truncate()
                                                .child(f.name.clone()),
                                        ),
                                )
                                .when(!f.ty.is_empty(), |row| {
                                    row.child(
                                        div()
                                            .text_size(px(9.5 * zoom))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(f.ty.clone()),
                                    )
                                }),
                        );
                    }
                    if hidden_fields > 0 {
                        fbox = fbox.child(
                            div()
                                .flex()
                                .items_center()
                                .h(px(18.0 * zoom))
                                .px(px(4.0 * zoom))
                                .text_size(px(9.5 * zoom))
                                .text_color(Theme::text_muted())
                                .child(format!("… 另有 {hidden_fields} 个字段")),
                        );
                    }
                    card = card.child(fbox);
                }

                let (core_methods, helper_methods) = partition_node_methods(n, vp.filter.mode);

                if !core_methods.is_empty() || !helper_methods.is_empty() {
                    let mut mbox = div()
                        .flex()
                        .flex_col()
                        .px(px(8.0 * zoom))
                        .py(px(2.0 * zoom));
                    for m in core_methods {
                        let mid = format!("{}#{}", n.id, m.name);
                        let lit =
                            focus.map_or(!is_module && m.active, |f| f.methods.contains(&mid));
                        let picked = self.inspected.as_ref() == Some(&mid);
                        mbox = mbox.child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "cm-{tab_id}-{}-{}",
                                    n.id, m.name
                                ))))
                                .flex()
                                .items_center()
                                .gap(px(4.0 * zoom))
                                .px(px(4.0 * zoom))
                                .h(px(22. * zoom))
                                .rounded(px(3.0 * zoom))
                                .bg(if picked {
                                    gpui::rgba(0xeab30830)
                                } else if lit {
                                    Theme::bg_selected()
                                } else {
                                    Theme::bg_card()
                                })
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.inspect_card(
                                            &mid,
                                            event.click_count() > 1,
                                            window,
                                            cx,
                                        );
                                        cx.notify();
                                    },
                                ))
                                .child(
                                    div()
                                        .text_size(px(10.0 * zoom))
                                        .text_color(Theme::accent_green())
                                        .child("ƒ"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0 * zoom))
                                        .text_color(if lit {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_primary()
                                        })
                                        .truncate()
                                        .child(if m.name.contains('(') {
                                            m.name.clone()
                                        } else {
                                            format!("{}()", m.name)
                                        }),
                                ),
                        );
                    }
                    if !helper_methods.is_empty() {
                        mbox = mbox.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0 * zoom))
                                .h(px(18.0 * zoom))
                                .mt(px(2.0 * zoom))
                                .pt(px(2.0 * zoom))
                                .border_t_1()
                                .border_color(Theme::border())
                                .text_size(px(9.0 * zoom))
                                .text_color(Theme::text_muted())
                                .child(format!("内部辅助 · {}", helper_methods.len())),
                        );
                        for m in helper_methods {
                            let mid = format!("{}#{}", n.id, m.name);
                            let lit =
                                focus.map_or(!is_module && m.active, |f| f.methods.contains(&mid));
                            let picked = self.inspected.as_ref() == Some(&mid);
                            mbox = mbox.child(
                                div()
                                    .id(ElementId::Name(SharedString::from(format!(
                                        "ch-{tab_id}-{}-{}",
                                        n.id, m.name
                                    ))))
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0 * zoom))
                                    .pl(px(8.0 * zoom))
                                    .pr(px(4.0 * zoom))
                                    .h(px(20. * zoom))
                                    .rounded(px(3.0 * zoom))
                                    .bg(if picked {
                                        gpui::rgba(0xeab30830)
                                    } else if lit {
                                        Theme::bg_selected()
                                    } else {
                                        Theme::bg_card()
                                    })
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(
                                        move |this, event: &gpui::ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.inspect_card(
                                                &mid,
                                                event.click_count() > 1,
                                                window,
                                                cx,
                                            );
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(10.0 * zoom))
                                            .text_color(Theme::text_muted())
                                            .child("−"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5 * zoom))
                                            .text_color(if lit {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .truncate()
                                            .child(if m.name.contains('(') {
                                                m.name.clone()
                                            } else {
                                                format!("{}()", m.name)
                                            }),
                                    ),
                            );
                        }
                    }
                    card = card.child(mbox);
                }

                surface = surface.child(card);
            }
            surface = surface.child(left_info).child(right_toolbar);
        } else {
            surface = surface
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    if let Some((drag_tab, start_pos, orig_x, orig_y)) = this.dragging_canvas {
                        if drag_tab == tab_id {
                            let dx: f32 = (ev.position.x - start_pos.x).into();
                            let dy: f32 = (ev.position.y - start_pos.y).into();
                            let entry = this.viewport_mut(tab_id);
                            entry.auto_fit = false;
                            entry.pan_x = orig_x + dx;
                            entry.pan_y = orig_y + dy;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, _cx| {
                        this.dragging_canvas = None;
                    }),
                )
                .child(
                    div()
                        .flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(Theme::text_muted())
                        .child(if is_loading {
                            "正在加载关系画布…"
                        } else if !self.connected {
                            "未连接服务端 · 启动或连接本机 codial-server 后即可查看关系画布"
                        } else {
                            "在右侧「工程目录」中选择任意类、接口或方法以展开关系画布"
                        }),
                );
        }

        surface
    }

    fn render_statusbar(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(24.0))
            .px(px(10.0))
            .bg(Theme::bg_topbar())
            .border_t_1()
            .border_color(Theme::border())
            .text_size(px(11.0))
            .text_color(Theme::text_muted())
            .child(SharedString::from(self.status_message.clone()))
            .child(SharedString::from(
                self.selected_node_id
                    .clone()
                    .unwrap_or_else(|| "拖拽画布平移 · 点击节点切换中心".into()),
            ))
    }
    fn render_left_sidebar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let ic = Theme::text_secondary();
        let icon_collapse_left = div()
            .relative()
            .w(px(13.0))
            .h(px(11.0))
            .rounded(px(2.0))
            .border_1()
            .border_color(ic)
            .child(
                div()
                    .absolute()
                    .left(px(3.5))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(1.0))
                    .bg(ic),
            );

        div()
            .w(px(self.left_sidebar_width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .bg(Theme::bg_panel())
            .child(
                div()
                    .h(px(34.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .bg(Theme::bg_panel_header())
                    .border_b_1()
                    .border_color(Theme::border())
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("工程目录"),
                    )
                    .child(
                        div()
                            .id("collapse-left-sidebar-btn")
                            .w(px(22.0))
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.left_sidebar_collapsed = true;
                                cx.notify();
                            }))
                            .child(icon_collapse_left),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_project_tree_tab(cx)),
            )
    }

    pub(super) fn open_bottom_panel(&mut self, tab: BottomPanelTab) {
        self.bottom_panel_open = true;
        self.bottom_panel_tab = tab;
    }

    fn render_center_with_bottom_panel(
        &self,
        center_node: &PaneNode,
        center_path: Vec<bool>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mut col = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();

        if !(self.bottom_panel_open && self.bottom_panel_maximized) {
            col = col.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.render_pane_node(center_node, center_path, cx)),
            );
        }

        if self.bottom_panel_open && !self.bottom_panel_maximized {
            let init_h = self.bottom_panel_height;
            col = col.child(
                div()
                    .id("bottom-panel-divider")
                    .h(px(4.0))
                    .w_full()
                    .flex_none()
                    .cursor_row_resize()
                    .bg(Theme::border())
                    .hover(|s| s.bg(Theme::accent_blue()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.bottom_resizing = Some((ev.position.y.into(), init_h));
                        }),
                    ),
            );
        }

        col.child(self.render_bottom_panel(cx)).into_any_element()
    }

    fn render_bottom_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let spec_summary = self.bottom_panel_spec_summary();
        if !self.bottom_panel_open {
            return div()
                .id("bottom-panel-collapsed")
                .h(px(26.0))
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .px(px(10.0))
                .bg(Theme::bg_panel_header())
                .border_t_1()
                .border_color(Theme::border())
                .text_size(px(11.5))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(
                            div()
                                .id("bottom-bar-open-spec")
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_bottom_panel(BottomPanelTab::Spec);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_muted())
                                        .child("▴"),
                                )
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child("Spec"),
                                )
                                .when(!spec_summary.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_muted())
                                            .child(spec_summary.clone()),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id("bottom-bar-open-docs")
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .text_color(Theme::text_secondary())
                                .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_bottom_panel(BottomPanelTab::Docs);
                                    cx.notify();
                                }))
                                .child("常驻文档"),
                        ),
                )
                .child(
                    div()
                        .id("bottom-bar-expand-hint")
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bottom_panel_open = true;
                            cx.notify();
                        }))
                        .child("展开"),
                )
                .into_any_element();
        }

        let is_spec = self.bottom_panel_tab == BottomPanelTab::Spec;
        let is_docs = self.bottom_panel_tab == BottomPanelTab::Docs;
        let maximized = self.bottom_panel_maximized;

        let tab_btn = |id: &'static str,
                       label: &'static str,
                       badge: Option<String>,
                       active: bool,
                       tab: BottomPanelTab,
                       cx: &mut Context<Self>| {
            div()
                .id(id)
                .h_full()
                .flex()
                .items_center()
                .gap(px(5.0))
                .px(px(8.0))
                .cursor_pointer()
                .border_b_2()
                .border_color(if active {
                    Theme::accent_blue()
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_size(px(11.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    Theme::text_primary()
                } else {
                    Theme::text_secondary()
                })
                .hover(|s| s.text_color(Theme::text_primary()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.bottom_panel_tab = tab;
                    cx.notify();
                }))
                .child(label)
                .when_some(badge, |d, text| {
                    d.child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(Theme::text_muted())
                            .child(text),
                    )
                })
        };

        let header = div()
            .h(px(30.0))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .bg(Theme::bg_panel_header())
            .border_b_1()
            .border_color(Theme::border())
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .min_w_0()
                    .child(tab_btn(
                        "bottom-tab-spec",
                        "Spec",
                        (!spec_summary.is_empty()).then_some(spec_summary),
                        is_spec,
                        BottomPanelTab::Spec,
                        cx,
                    ))
                    .child(tab_btn(
                        "bottom-tab-docs",
                        "常驻文档",
                        None,
                        is_docs,
                        BottomPanelTab::Docs,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("bottom-panel-maximize")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom_panel_maximized = !this.bottom_panel_maximized;
                                cx.notify();
                            }))
                            .child(if maximized { "还原" } else { "最大化" }),
                    )
                    .child(
                        div()
                            .id("bottom-panel-close")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom_panel_open = false;
                                this.bottom_panel_maximized = false;
                                cx.notify();
                            }))
                            .child("收起"),
                    ),
            );

        let body = match self.bottom_panel_tab {
            BottomPanelTab::Spec => self.render_spec_bottom_panel(cx),
            BottomPanelTab::Docs => self.notes_panel(cx),
        };

        let mut panel = div()
            .id("center-bottom-panel")
            .w_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(Theme::bg_panel())
            .overflow_hidden();

        if maximized {
            panel = panel.flex_1();
        } else {
            panel = panel.flex_none().h(px(self.bottom_panel_height));
        }

        panel
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }
}

impl Render for CodialApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_inspector();
        self.follow_note();
        let total_width: f32 = window.bounds().size.width.into();
        let left_occupied = if self.left_sidebar_collapsed {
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
            && matches!(second.as_ref(),PaneNode::Leaf(g) if g.tabs.iter().any(|t|!matches!(t.kind,TabKind::Canvas{..})))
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
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if let Some((start_x, init_w)) = this.left_resizing {
                    let cur: f32 = ev.position.x.into();
                    this.left_sidebar_width = (init_w + (cur - start_x)).clamp(180.0, 440.0);
                    cx.notify();
                    return;
                }
                if let Some((start_y, init_h)) = this.bottom_resizing {
                    let cur: f32 = ev.position.y.into();
                    this.bottom_panel_height = (init_h + (start_y - cur)).clamp(150.0, 640.0);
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
                cx.listener(|this, _, _, _| {
                    this.resizing = None;
                    this.left_resizing = None;
                    this.bottom_resizing = None;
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
                    .child(if self.left_sidebar_collapsed {
                        let ic = Theme::text_secondary();
                        let icon_expand_left = div()
                            .relative()
                            .w(px(13.0))
                            .h(px(11.0))
                            .rounded(px(2.0))
                            .border_1()
                            .border_color(ic)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(3.5))
                                    .top(px(0.0))
                                    .bottom(px(0.0))
                                    .w(px(1.0))
                                    .bg(ic),
                            );
                        div()
                            .w(px(28.0))
                            .h_full()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_center()
                            .pt(px(7.0))
                            .bg(Theme::bg_panel_header())
                            .border_r_1()
                            .border_color(Theme::border())
                            .child(
                                div()
                                    .id("expand-left-sidebar-btn")
                                    .w(px(22.0))
                                    .h(px(22.0))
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
                                    .w(px(4.0))
                                    .h_full()
                                    .flex_none()
                                    .cursor_col_resize()
                                    .bg(Theme::border())
                                    .hover(|s| s.bg(Theme::accent_blue()))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                                            this.left_resizing = Some((ev.position.x.into(), init_w));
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
                                        let ic = Theme::text_secondary();
                                        let icon_expand = div()
                                            .relative()
                                            .w(px(13.0))
                                            .h(px(11.0))
                                            .rounded(px(2.0))
                                            .border_1()
                                            .border_color(ic)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .right(px(3.5))
                                                    .top(px(0.0))
                                                    .bottom(px(0.0))
                                                    .w(px(1.0))
                                                    .bg(ic),
                                            );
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
                                                    .w(px(28.0))
                                                    .h_full()
                                                    .flex_none()
                                                    .flex()
                                                    .flex_col()
                                                    .items_center()
                                                    .pt(px(7.0))
                                                    .bg(Theme::bg_panel_header())
                                                    .border_l_1()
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
                                                            .hover(|s| s.bg(Theme::bg_hover()))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.sidebar_collapsed = false;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(icon_expand),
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
            .when(self.add_project_modal_open, |d| {
                d.child(gpui::deferred(self.render_add_project_modal(cx)).with_priority(10))
            })
            .when_some(self.render_agent_login_modal(cx), |d, modal| {
                d.child(gpui::deferred(modal).with_priority(10))
            })
            .when_some(self.render_settings_confirm_modal(cx), |d, modal| {
                d.child(gpui::deferred(modal).with_priority(11))
            })
    }
}
