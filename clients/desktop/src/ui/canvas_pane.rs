use crate::api::types::{
    FactsSnapshot, RelationField, RelationMethod, RelationNode, RelationView,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone)]
pub struct PositionedNode {
    pub node: RelationNode,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasNodeMode {
    Minimal,
    #[default]
    Standard,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasDisplayFilter {
    #[serde(default)]
    pub mode: CanvasNodeMode,
    #[serde(default = "default_show_data")]
    pub show_data: bool,
    #[serde(default)]
    pub show_support: bool,
}

fn default_show_data() -> bool {
    true
}

impl Default for CanvasDisplayFilter {
    fn default() -> Self {
        Self {
            mode: CanvasNodeMode::Standard,
            show_data: true,
            show_support: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CanvasViewport {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub vertical: bool,
    pub initialized: bool,
    pub auto_fit: bool,
    pub last_bounds: (f32, f32),
    pub last_content: (f32, f32),
    pub last_center: Option<String>,
    pub feature: Option<String>,
    pub selected_edge: Option<(String, String, String)>,
    pub hovered_edge: Option<(String, String, String)>,
    pub filter: CanvasDisplayFilter,
}

impl Default for CanvasViewport {
    fn default() -> Self {
        Self {
            pan_x: 32.0,
            pan_y: 56.0,
            zoom: 1.0,
            vertical: false,
            initialized: false,
            auto_fit: true,
            last_bounds: (0.0, 0.0),
            last_content: (0.0, 0.0),
            last_center: None,
            feature: None,
            selected_edge: None,
            hovered_edge: None,
            filter: CanvasDisplayFilter::default(),
        }
    }
}

impl CanvasViewport {
    pub fn zoom_at(&mut self, x: f32, y: f32, scale: f32) {
        let next = scale.clamp(0.2, 2.0);
        self.pan_x = x - (x - self.pan_x) * next / self.zoom;
        self.pan_y = y - (y - self.pan_y) * next / self.zoom;
        self.zoom = next;
    }
    pub fn fit(&mut self, width: f32, height: f32, graph_w: f32, graph_h: f32) {
        self.fit_with_padding(width, height, graph_w, graph_h, 48., 96., 12., 40.);
    }
    pub fn fit_compact(&mut self, width: f32, height: f32, graph_w: f32, graph_h: f32) {
        self.fit_with_padding(width, height, graph_w, graph_h, 12., 12., 6., 6.);
    }
    fn fit_with_padding(
        &mut self,
        width: f32,
        height: f32,
        graph_w: f32,
        graph_h: f32,
        pad_x: f32,
        pad_y: f32,
        min_x: f32,
        min_y: f32,
    ) {
        self.zoom = ((width - pad_x).max(1.) / graph_w.max(1.))
            .min((height - pad_y).max(1.) / graph_h.max(1.))
            .clamp(0.15, 1.25);
        self.pan_x = ((width - graph_w * self.zoom) / 2.).max(min_x);
        self.pan_y = ((height - graph_h * self.zoom) / 2.).max(min_y);
    }
}

pub struct Lane {
    pub layer: &'static str,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub count: usize,
}

#[derive(Default)]
pub struct Diagram {
    pub nodes: Vec<PositionedNode>,
    pub lanes: Vec<Lane>,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MountSlot {
    LeftEntry,
    MidEf,
    MidFb,
    RightFoundation,
    BelowFunction,
    TopGlobal,
}

const CONTRACT_W: f32 = 204.0;
const TRUNK_W: f32 = 242.0;
const MOUNT_W: f32 = 208.0;
const CARD_GAP_Y: f32 = 22.0;
const CARD_GAP_X: f32 = 28.0;
const LANE_GAP: f32 = 44.0;
const CORRIDOR_COL_GAP: f32 = 36.0;
const BAND_GAP: f32 = 52.0;
const LANE_PAD_X: f32 = 12.0;
const LANE_HEAD_H: f32 = 38.0;
const LANE_PAD_BOTTOM: f32 = 16.0;

fn is_mount_layer(layer: &str) -> bool {
    matches!(layer, "data" | "support" | "unclassified")
}

fn normalize_trunk_layer(layer: &str) -> Option<&'static str> {
    match layer {
        "entry" => Some("entry"),
        "function" => Some("function"),
        "foundation" | "table" => Some("foundation"),
        _ => None,
    }
}

fn mount_layer_order(layer: &str) -> u8 {
    match layer {
        "data" => 0,
        "support" => 1,
        _ => 2,
    }
}

/// Split a node's methods into `(core_methods, helper_methods)` according to the
/// active depth mode:
/// - `Minimal`: hide all methods (class/interface name only)
/// - `Standard`: show core methods only (hide internal helper methods)
/// - `Full`: show all methods (core methods + helper methods, visually partitioned)
pub fn partition_node_methods<'a>(
    n: &'a RelationNode,
    mode: CanvasNodeMode,
) -> (Vec<&'a RelationMethod>, Vec<&'a RelationMethod>) {
    match mode {
        CanvasNodeMode::Minimal => (Vec::new(), Vec::new()),
        CanvasNodeMode::Standard => {
            let core = n
                .siblings
                .iter()
                .filter(|m| n.is_contract() || !m.helper)
                .collect();
            (core, Vec::new())
        }
        CanvasNodeMode::Full => {
            let mut core = Vec::new();
            let mut helpers = Vec::new();
            for m in &n.siblings {
                if n.is_contract() || !m.helper {
                    core.push(m);
                } else {
                    helpers.push(m);
                }
            }
            (core, helpers)
        }
    }
}

/// Ensure interface (`«interface»`) nodes always carry their declared methods
/// (falling back to `facts.units` and implementing classes' `service_contracts`)
/// and mark all interface methods as non-helper core methods.
pub fn enrich_interface_methods(view: &RelationView, facts: &FactsSnapshot) -> RelationView {
    let unit_by_id: HashMap<&str, &crate::api::types::CodeUnit> =
        facts.units.iter().map(|u| (u.id.as_str(), u)).collect();
    let mut binding_methods: HashMap<&str, BTreeMap<String, String>> = HashMap::new();
    for u in &facts.units {
        for b in &u.signals.service_contracts {
            if b.interface_id.is_empty() {
                continue;
            }
            let entry = binding_methods.entry(b.interface_id.as_str()).or_default();
            for (k, decl) in &b.methods {
                entry.entry(k.clone()).or_insert_with(|| decl.clone());
            }
        }
    }

    let mut used_method_ids: HashSet<&str> = HashSet::new();
    for e in &view.edges {
        if e.from.contains('#') {
            used_method_ids.insert(e.from.as_str());
        }
        if e.to.contains('#') {
            used_method_ids.insert(e.to.as_str());
        }
    }

    let enrich_node = |n: &RelationNode| -> RelationNode {
        let mut out = n.clone();
        let unit = unit_by_id.get(n.id.as_str()).copied();
        let is_iface = out.is_contract() || unit.is_some_and(|u| u.is_java_interface());
        if is_iface {
            if out.unit_kind.as_deref() != Some("contract") {
                out.unit_kind = Some("contract".into());
            }
            if out.siblings.is_empty() {
                if let Some(u) = unit {
                    if !u.methods.is_empty() {
                        out.siblings = u
                            .methods
                            .iter()
                            .enumerate()
                            .map(|(order, m)| {
                                let name = m.method_key().to_string();
                                RelationMethod {
                                    id: format!("{}#{name}", out.id),
                                    unit_id: out.id.clone(),
                                    name,
                                    order,
                                    on_chain: false,
                                    active: false,
                                    helper: false,
                                }
                            })
                            .collect();
                    }
                }
                if out.siblings.is_empty() {
                    if let Some(methods) = binding_methods.get(out.id.as_str()) {
                        out.siblings = methods
                            .values()
                            .enumerate()
                            .map(|(order, name)| RelationMethod {
                                id: format!("{}#{name}", out.id),
                                unit_id: out.id.clone(),
                                name: name.clone(),
                                order,
                                on_chain: false,
                                active: false,
                                helper: false,
                            })
                            .collect();
                    }
                }
            }
            for m in &mut out.siblings {
                m.helper = false;
            }
        }
        for m in &mut out.siblings {
            if used_method_ids.contains(m.id.as_str()) {
                m.on_chain = true;
            }
        }
        out
    };

    RelationView {
        feature_focus: view.feature_focus.clone(),
        center: view.center.as_ref().map(enrich_node),
        nodes: view.nodes.iter().map(enrich_node).collect(),
        edges: view.edges.clone(),
        mounts: view.mounts.clone(),
    }
}

/// Select visible fields for data-layer cards according to the active depth mode:
/// - `Minimal`: hide all fields (class/type name only)
/// - `Standard`: show up to 6 fields with a compact overflow count
/// - `Full`: show all declared fields
pub fn partition_node_fields<'a>(
    n: &'a RelationNode,
    mode: CanvasNodeMode,
) -> (Vec<&'a RelationField>, usize) {
    if n.effective_layer() != "data" || n.fields.is_empty() {
        return (Vec::new(), 0);
    }
    match mode {
        CanvasNodeMode::Minimal => (Vec::new(), 0),
        CanvasNodeMode::Standard => {
            const STANDARD_CAP: usize = 6;
            let visible: Vec<_> = n.fields.iter().take(STANDARD_CAP).collect();
            let hidden = n.fields.len().saturating_sub(STANDARD_CAP);
            (visible, hidden)
        }
        CanvasNodeMode::Full => (n.fields.iter().collect(), 0),
    }
}

fn card_height(n: &RelationNode, mode: CanvasNodeMode) -> f32 {
    let (core, helpers) = partition_node_methods(n, mode);
    let (fields, hidden_fields) = partition_node_fields(n, mode);
    let base = if n.is_contract() { 60.0 } else { 44.0 };
    let field_h = if fields.is_empty() {
        0.0
    } else {
        let rows = fields.len() as f32 * 20.0;
        let more = if hidden_fields > 0 { 18.0 } else { 0.0 };
        rows + more + 6.0
    };
    let core_h = core.len() as f32 * 22.0;
    let helper_h = if helpers.is_empty() {
        0.0
    } else {
        18.0 + helpers.len() as f32 * 20.0
    };
    let method_pad = if !core.is_empty() || !helpers.is_empty() {
        6.0
    } else {
        0.0
    };
    base + field_h + core_h + helper_h + method_pad
}

fn resolve_node_id<'a>(
    raw: &'a str,
    nodes: &HashMap<&'a str, &'a RelationNode>,
) -> Option<&'a str> {
    if nodes.contains_key(raw) {
        return Some(raw);
    }
    if let Some((base, _)) = raw.split_once('#') {
        if nodes.contains_key(base) {
            return Some(base);
        }
    }
    None
}

/// Classify mount nodes (data / support / unclassified) into 6 semantic slots
/// based on which trunk layers (entry / function / foundation) their connected
/// mount subgraph touches:
/// - only entry -> LeftEntry (left of entry)
/// - entry + function -> MidEf (between entry and function)
/// - function + foundation -> MidFb (between function and foundation)
/// - only foundation -> RightFoundation (right of foundation)
/// - only function -> BelowFunction (below function)
/// - all 3 layers / entry+foundation / unattached -> TopGlobal (above main canvas)
pub fn classify_mount_slots<'a>(
    nodes: &HashMap<&'a str, &'a RelationNode>,
    view: &'a RelationView,
) -> HashMap<&'a str, MountSlot> {
    let mut touched: HashMap<&'a str, BTreeSet<&'static str>> = HashMap::new();
    for (&id, &node) in nodes {
        if is_mount_layer(node.effective_layer()) {
            touched.entry(id).or_default();
        }
    }

    let mut mount_adj: HashMap<&'a str, BTreeSet<&'a str>> = HashMap::new();
    for &id in touched.keys() {
        mount_adj.entry(id).or_default();
    }

    let mut connect_pair = |u: &'a str, v: &'a str| {
        if u == v {
            return;
        }
        let (Some(&nu), Some(&nv)) = (nodes.get(u), nodes.get(v)) else {
            return;
        };
        let lu = nu.effective_layer();
        let lv = nv.effective_layer();
        let u_mount = is_mount_layer(lu);
        let v_mount = is_mount_layer(lv);
        if u_mount && v_mount {
            mount_adj.entry(u).or_default().insert(v);
            mount_adj.entry(v).or_default().insert(u);
        } else if u_mount {
            if let Some(tl) = normalize_trunk_layer(lv) {
                touched.entry(u).or_default().insert(tl);
            }
        } else if v_mount {
            if let Some(tl) = normalize_trunk_layer(lu) {
                touched.entry(v).or_default().insert(tl);
            }
        }
    };

    for e in &view.edges {
        if let (Some(u), Some(v)) = (
            resolve_node_id(&e.from, nodes),
            resolve_node_id(&e.to, nodes),
        ) {
            connect_pair(u, v);
        }
    }

    for m in &view.mounts {
        let Some(u) = resolve_node_id(&m.unit_id, nodes) else {
            continue;
        };
        for ref_id in [&m.from, &m.to, &m.host].into_iter().flatten() {
            if let Some(v) = resolve_node_id(ref_id, nodes) {
                connect_pair(u, v);
            }
        }
    }

    // Connected mount chains (e.g. DTO -> Converter -> BO) inherit the union of
    // trunk layers touched by the whole component.
    let mut visited: HashSet<&'a str> = HashSet::new();
    let mount_ids: Vec<&'a str> = touched.keys().copied().collect();
    for start in mount_ids {
        if !visited.insert(start) {
            continue;
        }
        let mut comp = Vec::new();
        let mut union: BTreeSet<&'static str> = BTreeSet::new();
        let mut queue = VecDeque::from([start]);
        while let Some(cur) = queue.pop_front() {
            comp.push(cur);
            if let Some(set) = touched.get(cur) {
                union.extend(set.iter().copied());
            }
            if let Some(neighbors) = mount_adj.get(cur) {
                for &next in neighbors {
                    if visited.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
        if comp.len() > 1 && !union.is_empty() {
            for id in comp {
                touched.entry(id).or_default().extend(union.iter().copied());
            }
        }
    }

    let mut out = HashMap::new();
    for (id, set) in touched {
        let has_e = set.contains("entry");
        let has_f = set.contains("function");
        let has_b = set.contains("foundation");
        let slot = match (has_e, has_f, has_b) {
            (true, false, false) => MountSlot::LeftEntry,
            (true, true, false) => MountSlot::MidEf,
            (false, true, true) => MountSlot::MidFb,
            (false, false, true) => MountSlot::RightFoundation,
            (false, true, false) => MountSlot::BelowFunction,
            _ => MountSlot::TopGlobal,
        };
        out.insert(id, slot);
    }
    out
}

/// Split inter-layer corridor mount nodes (MidEf / MidFb) into 1..N columns
/// following internal chain hops from left-trunk-adjacent seeds toward right trunk.
fn group_corridor_columns<'a>(
    ids: &[&'a str],
    left_trunk: &'static str,
    right_trunk: &'static str,
    nodes: &HashMap<&'a str, &'a RelationNode>,
    view: &'a RelationView,
) -> Vec<Vec<&'a str>> {
    if ids.is_empty() {
        return Vec::new();
    }
    let id_set: HashSet<&'a str> = ids.iter().copied().collect();
    let mut internal_adj: HashMap<&'a str, BTreeSet<&'a str>> = HashMap::new();
    for &id in ids {
        internal_adj.entry(id).or_default();
    }
    let mut touches_left: HashSet<&'a str> = HashSet::new();
    let mut touches_right: HashSet<&'a str> = HashSet::new();
    let mut has_internal_edge = false;

    let mut record = |u: &'a str, v: &'a str| {
        if u == v {
            return;
        }
        let u_in = id_set.contains(u);
        let v_in = id_set.contains(v);
        if u_in && v_in {
            internal_adj.entry(u).or_default().insert(v);
            internal_adj.entry(v).or_default().insert(u);
            has_internal_edge = true;
        } else if u_in {
            if let Some(tl) = nodes.get(v).and_then(|n| normalize_trunk_layer(n.effective_layer()))
            {
                if tl == left_trunk {
                    touches_left.insert(u);
                }
                if tl == right_trunk {
                    touches_right.insert(u);
                }
            }
        } else if v_in {
            if let Some(tl) = nodes.get(u).and_then(|n| normalize_trunk_layer(n.effective_layer()))
            {
                if tl == left_trunk {
                    touches_left.insert(v);
                }
                if tl == right_trunk {
                    touches_right.insert(v);
                }
            }
        }
    };

    for e in &view.edges {
        if let (Some(u), Some(v)) = (
            resolve_node_id(&e.from, nodes),
            resolve_node_id(&e.to, nodes),
        ) {
            record(u, v);
        }
    }
    for m in &view.mounts {
        if let Some(u) = resolve_node_id(&m.unit_id, nodes) {
            for ref_id in [&m.from, &m.to, &m.host].into_iter().flatten() {
                if let Some(v) = resolve_node_id(ref_id, nodes) {
                    record(u, v);
                }
            }
        }
    }

    if !has_internal_edge {
        return vec![ids.to_vec()];
    }

    let mut seeds: Vec<&'a str> = ids
        .iter()
        .copied()
        .filter(|id| touches_left.contains(id) && !touches_right.contains(id))
        .collect();
    if seeds.is_empty() {
        seeds = ids
            .iter()
            .copied()
            .filter(|id| {
                touches_left.contains(id) && !internal_adj.get(id).is_none_or(BTreeSet::is_empty)
            })
            .collect();
    }
    if seeds.is_empty() {
        if let Some(&first_conn) = ids
            .iter()
            .find(|id| !internal_adj.get(*id).is_none_or(BTreeSet::is_empty))
        {
            seeds.push(first_conn);
        } else {
            seeds.push(ids[0]);
        }
    }

    let mut col_of: HashMap<&'a str, usize> = HashMap::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();
    for s in seeds {
        col_of.insert(s, 0);
        queue.push_back(s);
    }

    let mut max_col = 0usize;
    while let Some(cur) = queue.pop_front() {
        let cur_col = col_of[cur];
        if let Some(neighbors) = internal_adj.get(cur) {
            for &next in neighbors {
                if !col_of.contains_key(next) {
                    let next_col = cur_col + 1;
                    col_of.insert(next, next_col);
                    max_col = max_col.max(next_col);
                    queue.push_back(next);
                }
            }
        }
    }

    for &id in ids {
        if !col_of.contains_key(id) {
            let col = if touches_right.contains(id) && !touches_left.contains(id) {
                max_col
            } else {
                0
            };
            col_of.insert(id, col);
        }
    }

    let mut cols: Vec<Vec<&'a str>> = vec![Vec::new(); max_col + 1];
    for &id in ids {
        cols[col_of[id]].push(id);
    }
    cols.into_iter().filter(|c| !c.is_empty()).collect()
}

fn sort_mount_ids<'a>(ids: &mut [&'a str], nodes: &HashMap<&'a str, &'a RelationNode>) {
    ids.sort_by_key(|&id| {
        let n = nodes[id];
        (
            mount_layer_order(n.effective_layer()),
            n.depth,
            n.label.as_str(),
            n.id.as_str(),
        )
    });
}

fn sort_trunk_nodes<'a>(bucket: &mut [&'a RelationNode]) {
    bucket.sort_by_key(|n| (n.depth, n.label.as_str(), n.id.as_str()));
}

/// Lay out a group of mount cards in a grid with fixed max items per primary line.
/// Returns `(placed_local_nodes, total_width, total_height)`.
fn layout_mount_grid(
    ids: &[&str],
    nodes: &HashMap<&str, &RelationNode>,
    max_cols: usize,
    mode: CanvasNodeMode,
) -> (Vec<PositionedNode>, f32, f32) {
    if ids.is_empty() {
        return (Vec::new(), 0.0, 0.0);
    }
    let cols = max_cols.max(1).min(ids.len());
    let mut placed = Vec::with_capacity(ids.len());
    let mut y = 0.0f32;
    let mut max_w = 0.0f32;
    for chunk in ids.chunks(cols) {
        let mut x = 0.0f32;
        let mut row_h = 0.0f32;
        for &id in chunk {
            let n = nodes[id];
            let h = card_height(n, mode);
            placed.push(PositionedNode {
                node: n.clone(),
                x,
                y,
                width: MOUNT_W,
                height: h,
            });
            x += MOUNT_W + CARD_GAP_X;
            row_h = row_h.max(h);
        }
        max_w = max_w.max((x - CARD_GAP_X).max(0.0));
        y += row_h + CARD_GAP_Y;
    }
    let total_h = (y - CARD_GAP_Y).max(0.0);
    (placed, max_w, total_h)
}

/// Lay out a single vertical stack of mount cards (one column).
fn layout_mount_column(
    ids: &[&str],
    nodes: &HashMap<&str, &RelationNode>,
    mode: CanvasNodeMode,
) -> (Vec<PositionedNode>, f32, f32) {
    layout_mount_grid(ids, nodes, 1, mode)
}

#[cfg(test)]
pub fn layout_relation_view(view: &RelationView, vertical: bool) -> Diagram {
    layout_relation_view_filtered(
        view,
        vertical,
        CanvasDisplayFilter {
            mode: CanvasNodeMode::Full,
            show_data: true,
            show_support: true,
        },
    )
}

pub fn layout_relation_view_filtered(
    view: &RelationView,
    vertical: bool,
    filter: CanvasDisplayFilter,
) -> Diagram {
    let center_id = view.center.as_ref().map(|c| c.id.as_str());
    let mut nodes: HashMap<&str, &RelationNode> = HashMap::new();
    for n in view.center.iter().chain(&view.nodes) {
        let is_center = center_id == Some(n.id.as_str());
        let layer = n.effective_layer();
        if !is_center {
            if layer == "data" && !filter.show_data {
                continue;
            }
            if layer == "support" && !filter.show_support {
                continue;
            }
        }
        nodes.insert(n.id.as_str(), n);
    }
    if nodes.is_empty() {
        return Diagram::default();
    }

    let slots = classify_mount_slots(&nodes, view);
    let mut slot_ids: HashMap<MountSlot, Vec<&str>> = HashMap::new();
    for (&id, &slot) in &slots {
        slot_ids.entry(slot).or_default().push(id);
    }
    for ids in slot_ids.values_mut() {
        sort_mount_ids(ids, &nodes);
    }

    let collect_trunk = |layer: &'static str| -> (Vec<&RelationNode>, Vec<&RelationNode>) {
        let mut contracts = Vec::new();
        let mut impls = Vec::new();
        for &n in nodes.values().filter(|n| n.effective_layer() == layer) {
            let is_contract_with_impl = n.is_contract()
                && view
                    .edges
                    .iter()
                    .any(|e| e.kind == "implements" && e.to == n.id);
            if is_contract_with_impl {
                contracts.push(n);
            } else {
                impls.push(n);
            }
        }
        sort_trunk_nodes(&mut contracts);
        sort_trunk_nodes(&mut impls);
        (contracts, impls)
    };

    let (entry_contracts, entry_impls) = collect_trunk("entry");
    let (func_contracts, func_impls) = collect_trunk("function");
    let (found_contracts, found_impls) = collect_trunk("foundation");

    let left_entry = slot_ids.remove(&MountSlot::LeftEntry).unwrap_or_default();
    let mid_ef_ids = slot_ids.remove(&MountSlot::MidEf).unwrap_or_default();
    let mid_fb_ids = slot_ids.remove(&MountSlot::MidFb).unwrap_or_default();
    let right_found = slot_ids
        .remove(&MountSlot::RightFoundation)
        .unwrap_or_default();
    let below_func = slot_ids
        .remove(&MountSlot::BelowFunction)
        .unwrap_or_default();
    let top_global = slot_ids.remove(&MountSlot::TopGlobal).unwrap_or_default();

    let mid_ef_cols = group_corridor_columns(&mid_ef_ids, "entry", "function", &nodes, view);
    let mid_fb_cols = group_corridor_columns(&mid_fb_ids, "function", "foundation", &nodes, view);

    if vertical {
        layout_vertical(
            &nodes,
            filter.mode,
            entry_contracts,
            entry_impls,
            func_contracts,
            func_impls,
            found_contracts,
            found_impls,
            left_entry,
            mid_ef_cols,
            mid_fb_cols,
            right_found,
            below_func,
            top_global,
        )
    } else {
        layout_horizontal(
            &nodes,
            filter.mode,
            entry_contracts,
            entry_impls,
            func_contracts,
            func_impls,
            found_contracts,
            found_impls,
            left_entry,
            mid_ef_cols,
            mid_fb_cols,
            right_found,
            below_func,
            top_global,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_horizontal(
    nodes: &HashMap<&str, &RelationNode>,
    mode: CanvasNodeMode,
    entry_contracts: Vec<&RelationNode>,
    entry_impls: Vec<&RelationNode>,
    func_contracts: Vec<&RelationNode>,
    func_impls: Vec<&RelationNode>,
    found_contracts: Vec<&RelationNode>,
    found_impls: Vec<&RelationNode>,
    left_entry: Vec<&str>,
    mid_ef_cols: Vec<Vec<&str>>,
    mid_fb_cols: Vec<Vec<&str>>,
    right_found: Vec<&str>,
    below_func: Vec<&str>,
    top_global: Vec<&str>,
) -> Diagram {
    let mut diagram = Diagram::default();

    // 1. Measure TopGlobal band (above the entire trunk).
    let (top_nodes, top_w, top_h) = layout_mount_grid(&top_global, nodes, 4, mode);
    let trunk_y = if top_nodes.is_empty() {
        0.0
    } else {
        top_h + BAND_GAP
    };

    // 2. Place main horizontal axis:
    //    [left_entry] -> [entry] -> [mid_ef cols...] -> [function] -> [mid_fb cols...] -> [foundation] -> [right_found]
    let mut cursor_x = 0.0f32;
    let mut trunk_max_h = 0.0f32;
    let mut func_span_x: Option<(f32, f32)> = None;

    let place_mount_cols =
        |cols: &[Vec<&str>], cursor_x: &mut f32, trunk_max_h: &mut f32, out: &mut Vec<PositionedNode>| {
            for (ci, col) in cols.iter().enumerate() {
                if col.is_empty() {
                    continue;
                }
                if ci > 0 {
                    *cursor_x += CORRIDOR_COL_GAP;
                }
                let (placed, col_w, col_h) = layout_mount_column(col, nodes, mode);
                for mut p in placed {
                    p.x += *cursor_x;
                    p.y += trunk_y + LANE_HEAD_H;
                    out.push(p);
                }
                *trunk_max_h = (*trunk_max_h).max(LANE_HEAD_H + col_h + LANE_PAD_BOTTOM);
                *cursor_x += col_w;
            }
        };

    let place_trunk_layer = |layer: &'static str,
                             contracts: &[&RelationNode],
                             impls: &[&RelationNode],
                             cursor_x: &mut f32,
                             trunk_max_h: &mut f32,
                             out_nodes: &mut Vec<PositionedNode>,
                             out_lanes: &mut Vec<Lane>|
     -> Option<(f32, f32)> {
        if contracts.is_empty() && impls.is_empty() {
            return None;
        }
        let start_x = *cursor_x;
        if !contracts.is_empty() {
            let mut y = trunk_y + LANE_HEAD_H;
            for n in contracts {
                let h = card_height(n, mode);
                out_nodes.push(PositionedNode {
                    node: (*n).clone(),
                    x: *cursor_x + LANE_PAD_X,
                    y,
                    width: CONTRACT_W,
                    height: h,
                });
                y += h + CARD_GAP_Y;
            }
            let col_w = CONTRACT_W + LANE_PAD_X * 2.0;
            let col_h = (y - trunk_y - CARD_GAP_Y).max(LANE_HEAD_H) + LANE_PAD_BOTTOM;
            *trunk_max_h = (*trunk_max_h).max(col_h);
            *cursor_x += col_w + 28.0;
        }
        if !impls.is_empty() {
            let lane_x = *cursor_x;
            let mut y = trunk_y + LANE_HEAD_H;
            for n in impls {
                let h = card_height(n, mode);
                out_nodes.push(PositionedNode {
                    node: (*n).clone(),
                    x: lane_x + LANE_PAD_X,
                    y,
                    width: TRUNK_W,
                    height: h,
                });
                y += h + CARD_GAP_Y;
            }
            let lane_w = TRUNK_W + LANE_PAD_X * 2.0;
            let lane_h = (y - trunk_y - CARD_GAP_Y).max(LANE_HEAD_H) + LANE_PAD_BOTTOM;
            out_lanes.push(Lane {
                layer,
                x: lane_x,
                y: trunk_y,
                width: lane_w,
                height: lane_h,
                count: impls.len(),
            });
            *trunk_max_h = (*trunk_max_h).max(lane_h);
            *cursor_x += lane_w;
        }
        Some((start_x, *cursor_x))
    };

    // Left of entry
    if !left_entry.is_empty() {
        place_mount_cols(&[left_entry], &mut cursor_x, &mut trunk_max_h, &mut diagram.nodes);
        cursor_x += LANE_GAP;
    }

    // Entry lane
    if place_trunk_layer(
        "entry",
        &entry_contracts,
        &entry_impls,
        &mut cursor_x,
        &mut trunk_max_h,
        &mut diagram.nodes,
        &mut diagram.lanes,
    )
    .is_some()
    {
        cursor_x += LANE_GAP;
    }

    // Mid Entry-Function corridor (DTO -> Converter -> BO ...)
    if !mid_ef_cols.is_empty() {
        place_mount_cols(&mid_ef_cols, &mut cursor_x, &mut trunk_max_h, &mut diagram.nodes);
        cursor_x += LANE_GAP;
    }

    // Function lane
    if let Some(span) = place_trunk_layer(
        "function",
        &func_contracts,
        &func_impls,
        &mut cursor_x,
        &mut trunk_max_h,
        &mut diagram.nodes,
        &mut diagram.lanes,
    ) {
        func_span_x = Some(span);
        cursor_x += LANE_GAP;
    }

    // Mid Function-Foundation corridor
    if !mid_fb_cols.is_empty() {
        place_mount_cols(&mid_fb_cols, &mut cursor_x, &mut trunk_max_h, &mut diagram.nodes);
        cursor_x += LANE_GAP;
    }

    // Foundation lane
    if place_trunk_layer(
        "foundation",
        &found_contracts,
        &found_impls,
        &mut cursor_x,
        &mut trunk_max_h,
        &mut diagram.nodes,
        &mut diagram.lanes,
    )
    .is_some()
    {
        cursor_x += LANE_GAP;
    }

    // Right of foundation
    if !right_found.is_empty() {
        place_mount_cols(&[right_found], &mut cursor_x, &mut trunk_max_h, &mut diagram.nodes);
    }

    let trunk_w = diagram
        .nodes
        .iter()
        .map(|n| n.x + n.width)
        .chain(diagram.lanes.iter().map(|l| l.x + l.width))
        .fold(0.0f32, f32::max);

    // 3. Place TopGlobal centered over the trunk width.
    if !top_nodes.is_empty() {
        let top_x = ((trunk_w - top_w) * 0.5).max(0.0);
        for mut p in top_nodes {
            p.x += top_x;
            diagram.nodes.push(p);
        }
    }

    // 4. Place BelowFunction directly under the function lane.
    if !below_func.is_empty() {
        let (below_nodes, below_w, _below_h) = layout_mount_grid(&below_func, nodes, 3, mode);
        let below_y = trunk_y + trunk_max_h + BAND_GAP;
        let anchor_cx = func_span_x
            .map(|(a, b)| (a + b) * 0.5)
            .unwrap_or(trunk_w * 0.5);
        let below_x = (anchor_cx - below_w * 0.5).max(0.0);
        for mut p in below_nodes {
            p.x += below_x;
            p.y += below_y;
            diagram.nodes.push(p);
        }
    }

    finalize_bounds(&mut diagram);
    diagram
}

#[allow(clippy::too_many_arguments)]
fn layout_vertical(
    nodes: &HashMap<&str, &RelationNode>,
    mode: CanvasNodeMode,
    entry_contracts: Vec<&RelationNode>,
    entry_impls: Vec<&RelationNode>,
    func_contracts: Vec<&RelationNode>,
    func_impls: Vec<&RelationNode>,
    found_contracts: Vec<&RelationNode>,
    found_impls: Vec<&RelationNode>,
    left_entry: Vec<&str>,
    mid_ef_cols: Vec<Vec<&str>>,
    mid_fb_cols: Vec<Vec<&str>>,
    right_found: Vec<&str>,
    below_func: Vec<&str>,
    top_global: Vec<&str>,
) -> Diagram {
    let mut diagram = Diagram::default();

    // Vertical mode: trunk flows top -> bottom (entry -> function -> foundation).
    // TopGlobal sits to the left of the vertical trunk; BelowFunction sits to the right of function.
    let (global_nodes, global_w, _global_h) = layout_mount_column(&top_global, nodes, mode);
    let trunk_x = if global_nodes.is_empty() {
        0.0
    } else {
        global_w + BAND_GAP
    };

    let mut cursor_y = 0.0f32;
    let mut trunk_max_w = 0.0f32;
    let mut func_span_y: Option<(f32, f32)> = None;

    let place_mount_rows =
        |rows: &[Vec<&str>], cursor_y: &mut f32, trunk_max_w: &mut f32, out: &mut Vec<PositionedNode>| {
            for (ri, row) in rows.iter().enumerate() {
                if row.is_empty() {
                    continue;
                }
                if ri > 0 {
                    *cursor_y += CORRIDOR_COL_GAP;
                }
                let (placed, row_w, row_h) = layout_mount_grid(row, nodes, 4, mode);
                for mut p in placed {
                    p.x += trunk_x + LANE_PAD_X;
                    p.y += *cursor_y;
                    out.push(p);
                }
                *trunk_max_w = (*trunk_max_w).max(row_w + LANE_PAD_X * 2.0);
                *cursor_y += row_h;
            }
        };

    let place_trunk_row = |layer: &'static str,
                           contracts: &[&RelationNode],
                           impls: &[&RelationNode],
                           cursor_y: &mut f32,
                           trunk_max_w: &mut f32,
                           out_nodes: &mut Vec<PositionedNode>,
                           out_lanes: &mut Vec<Lane>|
     -> Option<(f32, f32)> {
        if contracts.is_empty() && impls.is_empty() {
            return None;
        }
        let start_y = *cursor_y;
        if !contracts.is_empty() {
            let mut x = trunk_x + LANE_PAD_X;
            let mut row_h = 0.0f32;
            for n in contracts {
                let h = card_height(n, mode);
                out_nodes.push(PositionedNode {
                    node: (*n).clone(),
                    x,
                    y: *cursor_y + LANE_HEAD_H,
                    width: CONTRACT_W,
                    height: h,
                });
                x += CONTRACT_W + CARD_GAP_X;
                row_h = row_h.max(h);
            }
            *trunk_max_w = (*trunk_max_w).max(x - trunk_x - CARD_GAP_X + LANE_PAD_X);
            *cursor_y += LANE_HEAD_H + row_h + LANE_PAD_BOTTOM + 20.0;
        }
        if !impls.is_empty() {
            let lane_y = *cursor_y;
            let mut x = trunk_x + LANE_PAD_X;
            let mut row_h = 0.0f32;
            for n in impls {
                let h = card_height(n, mode);
                out_nodes.push(PositionedNode {
                    node: (*n).clone(),
                    x,
                    y: lane_y + LANE_HEAD_H,
                    width: TRUNK_W,
                    height: h,
                });
                x += TRUNK_W + CARD_GAP_X;
                row_h = row_h.max(h);
            }
            let lane_w = (x - trunk_x - CARD_GAP_X).max(TRUNK_W) + LANE_PAD_X * 2.0;
            let lane_h = LANE_HEAD_H + row_h + LANE_PAD_BOTTOM;
            out_lanes.push(Lane {
                layer,
                x: trunk_x,
                y: lane_y,
                width: lane_w,
                height: lane_h,
                count: impls.len(),
            });
            *trunk_max_w = (*trunk_max_w).max(lane_w);
            *cursor_y += lane_h;
        }
        Some((start_y, *cursor_y))
    };

    if !left_entry.is_empty() {
        place_mount_rows(&[left_entry], &mut cursor_y, &mut trunk_max_w, &mut diagram.nodes);
        cursor_y += LANE_GAP;
    }

    if place_trunk_row(
        "entry",
        &entry_contracts,
        &entry_impls,
        &mut cursor_y,
        &mut trunk_max_w,
        &mut diagram.nodes,
        &mut diagram.lanes,
    )
    .is_some()
    {
        cursor_y += LANE_GAP;
    }

    if !mid_ef_cols.is_empty() {
        place_mount_rows(&mid_ef_cols, &mut cursor_y, &mut trunk_max_w, &mut diagram.nodes);
        cursor_y += LANE_GAP;
    }

    if let Some(span) = place_trunk_row(
        "function",
        &func_contracts,
        &func_impls,
        &mut cursor_y,
        &mut trunk_max_w,
        &mut diagram.nodes,
        &mut diagram.lanes,
    ) {
        func_span_y = Some(span);
        cursor_y += LANE_GAP;
    }

    if !mid_fb_cols.is_empty() {
        place_mount_rows(&mid_fb_cols, &mut cursor_y, &mut trunk_max_w, &mut diagram.nodes);
        cursor_y += LANE_GAP;
    }

    if place_trunk_row(
        "foundation",
        &found_contracts,
        &found_impls,
        &mut cursor_y,
        &mut trunk_max_w,
        &mut diagram.nodes,
        &mut diagram.lanes,
    )
    .is_some()
    {
        cursor_y += LANE_GAP;
    }

    if !right_found.is_empty() {
        place_mount_rows(&[right_found], &mut cursor_y, &mut trunk_max_w, &mut diagram.nodes);
    }

    for p in global_nodes {
        diagram.nodes.push(p);
    }

    if !below_func.is_empty() {
        let (below_nodes, _below_w, below_h) = layout_mount_column(&below_func, nodes, mode);
        let below_x = trunk_x + trunk_max_w + BAND_GAP;
        let anchor_cy = func_span_y.map(|(a, b)| (a + b) * 0.5).unwrap_or(0.0);
        let below_y = (anchor_cy - below_h * 0.5).max(0.0);
        for mut p in below_nodes {
            p.x += below_x;
            p.y += below_y;
            diagram.nodes.push(p);
        }
    }

    finalize_bounds(&mut diagram);
    diagram
}

fn finalize_bounds(diagram: &mut Diagram) {
    diagram.width = diagram
        .nodes
        .iter()
        .map(|n| n.x + n.width)
        .chain(diagram.lanes.iter().map(|l| l.x + l.width))
        .fold(0.0f32, f32::max);
    diagram.height = diagram
        .nodes
        .iter()
        .map(|n| n.y + n.height)
        .chain(diagram.lanes.iter().map(|l| l.y + l.height))
        .fold(0.0f32, f32::max);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_no_overlap(diagram: &Diagram) {
        for (i, a) in diagram.nodes.iter().enumerate() {
            for b in &diagram.nodes[i + 1..] {
                assert!(
                    a.x + a.width <= b.x
                        || b.x + b.width <= a.x
                        || a.y + a.height <= b.y
                        || b.y + b.height <= a.y,
                    "overlap between {} and {}",
                    a.node.id,
                    b.node.id
                );
            }
        }
    }

    #[test]
    fn interfaces_precede_owners_and_cards_do_not_overlap() {
        let view: RelationView = serde_json::from_value(serde_json::json!({
            "nodes":[
                {"id":"A","layer":"foundation"},
                {"id":"B","layer":"foundation"},
                {"id":"I","unitKind":"contract","layer":"foundation"},
                {"id":"D","role":{"category":"data"}},
                {"id":"S","role":{"category":"support"}}
            ],
            "edges":[{"from":"A","to":"I","kind":"implements"}]
        }))
        .unwrap();
        for vertical in [false, true] {
            let diagram = layout_relation_view(&view, vertical);
            assert_eq!(diagram.lanes.len(), 1);
            let iface = diagram.nodes.iter().find(|n| n.node.id == "I").unwrap();
            let impl_a = diagram.nodes.iter().find(|n| n.node.id == "A").unwrap();
            if vertical {
                assert!(iface.y < impl_a.y);
            } else {
                assert!(iface.x < impl_a.x);
            }
            assert_no_overlap(&diagram);
        }
    }

    #[test]
    fn six_mount_slots_and_interlayer_chain_columns_align() {
        let view: RelationView = serde_json::from_value(serde_json::json!({
            "nodes":[
                {"id":"ctrl","layer":"entry","label":"OrderController"},
                {"id":"svc","layer":"function","label":"OrderService"},
                {"id":"repo","layer":"foundation","label":"OrderMapper"},
                {"id":"entryVo","role":{"category":"data"},"label":"EntryReq"},
                {"id":"dto","role":{"category":"data"},"label":"OrderDto"},
                {"id":"conv","role":{"category":"support"},"label":"OrderConverter"},
                {"id":"bo","role":{"category":"data"},"label":"OrderBo"},
                {"id":"po","role":{"category":"data"},"label":"OrderPo"},
                {"id":"exitCfg","role":{"category":"support"},"label":"DbConfig"},
                {"id":"fnUtil","role":{"category":"support"},"label":"PriceCalc"},
                {"id":"globalCtx","role":{"category":"support"},"label":"TraceContext"}
            ],
            "edges":[
                {"from":"ctrl","to":"entryVo","kind":"uses"},
                {"from":"ctrl","to":"dto","kind":"uses"},
                {"from":"dto","to":"conv","kind":"uses"},
                {"from":"conv","to":"bo","kind":"uses"},
                {"from":"bo","to":"svc","kind":"uses"},
                {"from":"svc","to":"po","kind":"uses"},
                {"from":"po","to":"repo","kind":"uses"},
                {"from":"repo","to":"exitCfg","kind":"uses"},
                {"from":"svc","to":"fnUtil","kind":"uses"},
                {"from":"ctrl","to":"globalCtx","kind":"uses"},
                {"from":"svc","to":"globalCtx","kind":"uses"},
                {"from":"repo","to":"globalCtx","kind":"uses"}
            ]
        }))
        .unwrap();

        let diagram = layout_relation_view(&view, false);
        let by_id: HashMap<&str, &PositionedNode> = diagram
            .nodes
            .iter()
            .map(|n| (n.node.id.as_str(), n))
            .collect();

        // Entry-only left of entry
        assert!(by_id["entryVo"].x + by_id["entryVo"].width < by_id["ctrl"].x);
        // Chain ctrl -> dto -> conv -> bo -> svc ordered left-to-right between entry and function
        assert!(by_id["ctrl"].x < by_id["dto"].x);
        assert!(by_id["dto"].x < by_id["conv"].x);
        assert!(by_id["conv"].x < by_id["bo"].x);
        assert!(by_id["bo"].x < by_id["svc"].x);
        // Function-foundation bridge between svc and repo
        assert!(by_id["svc"].x < by_id["po"].x);
        assert!(by_id["po"].x < by_id["repo"].x);
        // Foundation-only right of foundation
        assert!(by_id["repo"].x + by_id["repo"].width < by_id["exitCfg"].x);
        // Function-only below function
        assert!(by_id["fnUtil"].y > by_id["svc"].y + by_id["svc"].height);
        // All-3-layers global above trunk
        assert!(by_id["globalCtx"].y + by_id["globalCtx"].height < by_id["ctrl"].y);
        assert_no_overlap(&diagram);

        // Vertical mode also has zero overlaps
        let v_diagram = layout_relation_view(&view, true);
        assert_no_overlap(&v_diagram);
    }

    #[test]
    fn zoom_preserves_pointer_anchor() {
        let mut v = CanvasViewport::default();
        v.zoom_at(132., 156., 1.5);
        assert_eq!(v.pan_x + 100. * v.zoom, 132.);
        assert_eq!(v.pan_y + 100. * v.zoom, 156.);
    }

    #[test]
    fn display_filter_controls_mounts_and_method_depth() {
        let view: RelationView = serde_json::from_value(serde_json::json!({
            "center": {
                "id": "svc",
                "layer": "function",
                "siblings": [
                    {"id":"svc#run","name":"run","onChain":true,"helper":false},
                    {"id":"svc#helper","name":"helper","onChain":false,"helper":true}
                ]
            },
            "nodes": [
                {"id": "dto", "role": {"category": "data"}},
                {"id": "util", "role": {"category": "support"}}
            ],
            "edges": [
                {"from": "svc", "to": "dto", "kind": "uses"},
                {"from": "svc", "to": "util", "kind": "uses"}
            ]
        }))
        .unwrap();

        let d_default = layout_relation_view_filtered(&view, false, CanvasDisplayFilter::default());
        assert!(d_default.nodes.iter().any(|n| n.node.id == "dto"));
        assert!(!d_default.nodes.iter().any(|n| n.node.id == "util"));

        let d_min = layout_relation_view_filtered(
            &view,
            false,
            CanvasDisplayFilter {
                mode: CanvasNodeMode::Minimal,
                show_data: false,
                show_support: false,
            },
        );
        assert_eq!(d_min.nodes.len(), 1);
        let d_full = layout_relation_view_filtered(
            &view,
            false,
            CanvasDisplayFilter {
                mode: CanvasNodeMode::Full,
                show_data: true,
                show_support: true,
            },
        );
        assert_eq!(d_full.nodes.len(), 3);
        let h_min = d_min.nodes[0].height;
        let h_full = d_full.nodes.iter().find(|n| n.node.id == "svc").unwrap().height;
        assert!(h_min < h_full);
    }

    #[test]
    fn full_partitions_helpers_and_interface_methods_are_enriched() {
        let view: RelationView = serde_json::from_value(serde_json::json!({
            "nodes": [
                {
                    "id": "p:OrderService",
                    "unitKind": "contract",
                    "layer": "function",
                    "label": "OrderService",
                    "siblings": []
                },
                {
                    "id": "p:OrderServiceImpl",
                    "layer": "function",
                    "label": "OrderServiceImpl",
                    "siblings": [
                        {"id":"p:OrderServiceImpl#create","name":"create","helper":false,"onChain":true},
                        {"id":"p:OrderServiceImpl#validate","name":"validate","helper":true,"onChain":true}
                    ]
                }
            ],
            "edges": [
                {"from": "p:OrderServiceImpl", "to": "p:OrderService", "kind": "implements"}
            ]
        }))
        .unwrap();
        let facts: FactsSnapshot = serde_json::from_value(serde_json::json!({
            "units": [
                {
                    "id": "p:OrderServiceImpl",
                    "stack": "java",
                    "symbol": "OrderServiceImpl",
                    "signals": {
                        "interface": false,
                        "serviceContracts": [
                            {
                                "unitId": "p:OrderService",
                                "interfaceName": "OrderService",
                                "methods": { "create": "create" }
                            }
                        ]
                    }
                }
            ]
        }))
        .unwrap();

        let enriched = enrich_interface_methods(&view, &facts);
        let iface = enriched
            .nodes
            .iter()
            .find(|n| n.id == "p:OrderService")
            .unwrap();
        assert_eq!(iface.siblings.len(), 1);
        assert_eq!(iface.siblings[0].name, "create");
        assert!(!iface.siblings[0].helper);

        let impl_node = enriched
            .nodes
            .iter()
            .find(|n| n.id == "p:OrderServiceImpl")
            .unwrap();
        let (min_core, min_helpers) = partition_node_methods(impl_node, CanvasNodeMode::Minimal);
        assert!(min_core.is_empty());
        assert!(min_helpers.is_empty());

        let (full_core, full_helpers) = partition_node_methods(impl_node, CanvasNodeMode::Full);
        assert_eq!(full_core.len(), 1);
        assert_eq!(full_helpers.len(), 1);
    }
}
