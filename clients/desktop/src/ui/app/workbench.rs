use crate::ui::components::{Icon, glyph, icon, labeled};
use super::*;
use crate::api::types::{BoardModule, Workbench};
use std::collections::BTreeMap;

const LANE: f32 = 410.;
const CARD: f32 = 264.;
const HEAD: f32 = 60.;
const ROW: f32 = 28.;
type Pt = (f32, f32);
type WireKey = (String, String);

/// Both gestures light up the same scene. Only a card click changes the inspector.
struct Focus {
    project: String,
    module: String,
    source: FocusSource,
}

enum FocusSource {
    Card { feature: Option<String> },
    DomainList { domain: String },
    ProjectList { project: String },
}

impl Focus {
    fn matches(&self, m: &BoardModule) -> bool {
        self.project == m.project_id && self.module == m.id
    }

    fn feature(&self) -> Option<&str> {
        match &self.source {
            FocusSource::Card { feature } => feature.as_deref(),
            FocusSource::DomainList { .. } | FocusSource::ProjectList { .. } => None,
        }
    }

    fn valid(&self, g: &Workbench) -> bool {
        g.modules.iter().any(|m| {
            self.matches(m)
                && self
                    .feature()
                    .is_none_or(|id| m.features.iter().any(|f| f.id == id))
        }) && match &self.source {
            FocusSource::Card { .. } => true,
            FocusSource::ProjectList { project } => self.project == *project,
            FocusSource::DomainList { domain } => g.business_domains.iter().any(|d| {
                d.id == *domain
                    && d.members
                        .iter()
                        .any(|m| m.project_id == self.project && m.module_id == self.module)
            }),
        }
    }
}

pub(super) struct State {
    pub(super) mode: CanvasNodeMode,
    overrides: HashSet<String>,
    focus: Option<Focus>,
    focus_domain: Option<String>,
    show_internal: bool,
    hover_wire: Option<WireKey>,
    selected_wire: Option<WireKey>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            mode: CanvasNodeMode::Standard,
            overrides: HashSet::new(),
            focus: None,
            focus_domain: None,
            show_internal: false,
            hover_wire: None,
            selected_wire: None,
        }
    }
}
impl State {
    pub(super) fn inspector_target(&self) -> Option<(&str, Option<&str>)> {
        let focus = self.focus.as_ref()?;
        match &focus.source {
            FocusSource::Card { feature } => Some((&focus.module, feature.as_deref())),
            FocusSource::DomainList { .. } | FocusSource::ProjectList { .. } => None,
        }
    }

    pub(super) fn clear_focus(&mut self) {
        self.focus = None;
        self.focus_domain = None;
        self.hover_wire = None;
        self.selected_wire = None;
    }

    #[allow(dead_code)]
    pub(super) fn domain_highlighted(&self, domain: &str) -> bool {
        self.focus_domain.as_deref() == Some(domain)
    }

    #[allow(dead_code)]
    pub(super) fn toggle_domain(&mut self, domain: &str) {
        let clear = self.domain_highlighted(domain);
        self.focus = None;
        self.hover_wire = None;
        self.selected_wire = None;
        self.focus_domain = (!clear).then(|| domain.to_owned());
    }

    pub(super) fn member_highlighted(&self, domain: &str, project: &str, module: &str) -> bool {
        self.focus.as_ref().is_some_and(|f| {
            f.project == project
                && f.module == module
                && matches!(&f.source, FocusSource::DomainList { domain: id } if id == domain)
        })
    }

    pub(super) fn toggle_member(&mut self, domain: &str, project: &str, module: &str) {
        let clear = self.member_highlighted(domain, project, module);
        self.focus_domain = None;
        self.hover_wire = None;
        self.selected_wire = None;
        self.focus = (!clear).then(|| Focus {
            project: project.to_owned(),
            module: module.to_owned(),
            source: FocusSource::DomainList {
                domain: domain.to_owned(),
            },
        });
    }

    pub(super) fn project_module_highlighted(&self, project: &str, module: &str) -> bool {
        self.focus.as_ref().is_some_and(|f| {
            f.project == project
                && f.module == module
                && matches!(&f.source, FocusSource::ProjectList { project: id } if id == project)
        })
    }

    pub(super) fn toggle_project_module(&mut self, project: &str, module: &str) {
        let clear = self.project_module_highlighted(project, module);
        self.focus_domain = None;
        self.hover_wire = None;
        self.selected_wire = None;
        self.focus = (!clear).then(|| Focus {
            project: project.to_owned(),
            module: module.to_owned(),
            source: FocusSource::ProjectList {
                project: project.to_owned(),
            },
        });
    }

    pub(super) fn focus_card(&mut self, project: &str, module: &str, feature: Option<String>) {
        self.focus_domain = None;
        self.selected_wire = None;
        self.focus = Some(Focus {
            project: project.to_owned(),
            module: module.to_owned(),
            source: FocusSource::Card { feature },
        });
    }
    /// Whether a module card is showing *all* features (Full) vs *used* features (Standard)
    /// vs collapsed (Minimal), honoring per-card toggle overrides.
    pub(super) fn card_mode(&self, id: &str) -> CanvasNodeMode {
        let toggled = self.overrides.contains(id);
        match (self.mode, toggled) {
            (CanvasNodeMode::Minimal, false) => CanvasNodeMode::Minimal,
            (CanvasNodeMode::Minimal, true) => CanvasNodeMode::Full,
            (CanvasNodeMode::Standard, false) => CanvasNodeMode::Standard,
            (CanvasNodeMode::Standard, true) => CanvasNodeMode::Full,
            (CanvasNodeMode::Full, false) => CanvasNodeMode::Full,
            (CanvasNodeMode::Full, true) => CanvasNodeMode::Minimal,
        }
    }
    #[cfg(test)]
    pub(super) fn is_open(&self, id: &str) -> bool {
        self.card_mode(id) != CanvasNodeMode::Minimal
    }
    pub(super) fn toggle_card(&mut self, id: &str) {
        if !self.overrides.remove(id) {
            self.overrides.insert(id.to_owned());
        }
    }
    pub(super) fn set_open(&mut self, id: &str, open: bool) {
        let default_open = self.mode != CanvasNodeMode::Minimal;
        if open == default_open {
            self.overrides.remove(id);
        } else {
            self.overrides.insert(id.to_owned());
        }
    }
    pub(super) fn set_mode(&mut self, mode: CanvasNodeMode) {
        self.mode = mode;
        self.overrides.clear();
    }
    pub fn sync(&mut self, active_graph: Option<&Workbench>) {
        let mode = self.mode;
        let Some(ref_graph) = active_graph else {
            *self = Self {
                mode,
                ..Self::default()
            };
            return;
        };
        let ids: HashSet<_> = ref_graph
            .modules
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        self.overrides.retain(|m| ids.contains(m.as_str()));
        if self.focus.as_ref().is_some_and(|focus| !focus.valid(ref_graph)) {
            self.focus = None;
        }
        if self.focus_domain.as_ref().is_some_and(|did| {
            !ref_graph.business_domains.iter().any(|d| &d.id == did)
        }) {
            self.focus_domain = None;
        }
        self.hover_wire = None;
        if let Some((a, b)) = &self.selected_wire {
            if !ids.contains(a.as_str()) || !ids.contains(b.as_str()) {
                self.selected_wire = None;
            }
        }
    }
}

struct Wire {
    key: WireKey,
    points: Vec<Pt>,
    internal: bool,
    active: bool,
    hovered: bool,
    selected: bool,
    count: usize,
}
struct Scene {
    /// Display column -> original `g.projects` index (topologically ordered left-to-right).
    lane_order: Vec<usize>,
    cards: Vec<Pt>,
    /// Visible feature indices (into `g.modules[i].features`) per module according to active mode.
    visible_features: Vec<Vec<usize>>,
    counts: Vec<usize>,
    w: f32,
    h: f32,
    wires: Vec<Wire>,
    lit: HashSet<usize>,
    features: HashSet<String>,
}

fn sample_cubic(p0: Pt, c1: Pt, c2: Pt, p3: Pt, steps: usize) -> Vec<Pt> {
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.0
            + 3.0 * u * u * t * c1.0
            + 3.0 * u * t * t * c2.0
            + t * t * t * p3.0;
        let y = u * u * u * p0.1
            + 3.0 * u * u * t * c1.1
            + 3.0 * u * t * t * c2.1
            + t * t * t * p3.1;
        pts.push((x, y));
    }
    pts
}

/// Topologically sort projects left-to-right (upstream callers on left, downstream providers on right).
fn compute_lane_order(g: &Workbench, active_edges: &[&crate::api::types::BoardEdge]) -> Vec<usize> {
    let n = g.projects.len();
    if n <= 1 {
        return (0..n).collect();
    }
    let proj_idx: HashMap<&str, usize> = g
        .projects
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    let feat_proj: HashMap<&str, usize> = g
        .modules
        .iter()
        .filter_map(|m| {
            let pi = *proj_idx.get(m.project_id.as_str())?;
            Some(m.features.iter().map(move |f| (f.id.as_str(), pi)))
        })
        .flatten()
        .collect();

    let mut out_adj: Vec<HashSet<usize>> = vec![HashSet::new(); n];
    let mut in_deg = vec![0usize; n];
    let mut edge_weight = vec![(0usize, 0usize); n]; // (out, in)
    for e in active_edges {
        let (Some(&a), Some(&b)) = (feat_proj.get(e.from.as_str()), feat_proj.get(e.to.as_str()))
        else {
            continue;
        };
        if a == b {
            continue;
        }
        edge_weight[a].0 += 1;
        edge_weight[b].1 += 1;
        if out_adj[a].insert(b) {
            in_deg[b] += 1;
        }
    }

    // Kahn's topological layering with longest-path depth; cycles fall back to net flow.
    let mut depth = vec![0usize; n];
    let mut deg = in_deg.clone();
    let mut queue: std::collections::VecDeque<usize> = (0..n)
        .filter(|&i| deg[i] == 0 && (edge_weight[i].0 > 0 || edge_weight[i].1 > 0))
        .collect();
    let mut visited = vec![false; n];
    while let Some(u) = queue.pop_front() {
        visited[u] = true;
        for &v in &out_adj[u] {
            depth[v] = depth[v].max(depth[u] + 1);
            deg[v] = deg[v].saturating_sub(1);
            if deg[v] == 0 {
                queue.push_back(v);
            }
        }
    }
    let max_depth = depth.iter().copied().max().unwrap_or(0);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let isolated_a = edge_weight[a].0 == 0 && edge_weight[a].1 == 0;
        let isolated_b = edge_weight[b].0 == 0 && edge_weight[b].1 == 0;
        let rank_a = if isolated_a {
            max_depth + 2
        } else if visited[a] {
            depth[a]
        } else {
            max_depth + 1
        };
        let rank_b = if isolated_b {
            max_depth + 2
        } else if visited[b] {
            depth[b]
        } else {
            max_depth + 1
        };
        let flow_a = edge_weight[a].1 as isize - edge_weight[a].0 as isize;
        let flow_b = edge_weight[b].1 as isize - edge_weight[b].0 as isize;
        rank_a
            .cmp(&rank_b)
            .then_with(|| flow_a.cmp(&flow_b))
            .then_with(|| a.cmp(&b))
    });
    order
}

/// Compute multi-column topological layout for modules within a single project:
/// upstream callers on the left, downstream providers on the right, and isolated
/// modules wrapped into balanced columns so large projects never collapse into one tall strip.
fn compute_module_columns(
    n: usize,
    active_edges: &[&crate::api::types::BoardEdge],
    feat_to_mod: &HashMap<&str, usize>,
) -> Vec<Vec<usize>> {
    if n == 0 {
        return Vec::new();
    }
    let mut out_adj: Vec<HashSet<usize>> = vec![HashSet::new(); n];
    let mut in_deg = vec![0usize; n];
    let mut has_edge = vec![false; n];
    for e in active_edges {
        let (Some(&a), Some(&b)) =
            (feat_to_mod.get(e.from.as_str()), feat_to_mod.get(e.to.as_str()))
        else {
            continue;
        };
        if a == b {
            continue;
        }
        has_edge[a] = true;
        has_edge[b] = true;
        if out_adj[a].insert(b) {
            in_deg[b] += 1;
        }
    }

    let mut depth = vec![0usize; n];
    let mut deg = in_deg;
    let mut queue: std::collections::VecDeque<usize> = (0..n)
        .filter(|&i| has_edge[i] && deg[i] == 0)
        .collect();
    let mut visited = vec![false; n];
    while let Some(u) = queue.pop_front() {
        visited[u] = true;
        for &v in &out_adj[u] {
            depth[v] = depth[v].max(depth[u] + 1);
            deg[v] = deg[v].saturating_sub(1);
            if deg[v] == 0 {
                queue.push_back(v);
            }
        }
    }

    let max_depth = (0..n)
        .filter(|&i| visited[i])
        .map(|i| depth[i])
        .max()
        .unwrap_or(0);
    let mut raw_cols: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut isolated = Vec::new();
    for i in 0..n {
        if !has_edge[i] {
            isolated.push(i);
        } else if visited[i] {
            raw_cols.entry(depth[i]).or_default().push(i);
        } else {
            raw_cols.entry(max_depth + 1).or_default().push(i);
        }
    }

    let mut cols: Vec<Vec<usize>> = raw_cols.into_values().collect();
    if !isolated.is_empty() {
        if cols.is_empty() {
            let num_cols = ((isolated.len() as f32).sqrt().ceil() as usize).clamp(1, 4);
            let per_col = isolated.len().div_ceil(num_cols);
            for chunk in isolated.chunks(per_col) {
                cols.push(chunk.to_vec());
            }
        } else {
            let max_connected_h = cols.iter().map(Vec::len).max().unwrap_or(4).max(4);
            for chunk in isolated.chunks(max_connected_h) {
                cols.push(chunk.to_vec());
            }
        }
    }
    cols
}

fn layout(g: &Workbench, state: &State, multi_col_modules: bool) -> Scene {
    let allow_internal = state.show_internal || g.projects.len() <= 1;
    let feat_to_mod: HashMap<&str, usize> = g
        .modules
        .iter()
        .enumerate()
        .flat_map(|(mi, m)| m.features.iter().map(move |f| (f.id.as_str(), mi)))
        .collect();

    // 1. Pre-filter edges (cross-project vs internal).
    let active_edges: Vec<&crate::api::types::BoardEdge> = g
        .edges
        .iter()
        .filter(|e| {
            let (Some(&ma), Some(&mb)) =
                (feat_to_mod.get(e.from.as_str()), feat_to_mod.get(e.to.as_str()))
            else {
                return false;
            };
            let internal = g.modules[ma].project_id == g.modules[mb].project_id;
            !internal || allow_internal
        })
        .collect();

    // 2. Collect features actually used by active edges (for Standard mode).
    let mut used_features: HashSet<&str> = HashSet::new();
    let mut mod_neighbors: Vec<Vec<usize>> = vec![Vec::new(); g.modules.len()];
    for e in &active_edges {
        used_features.insert(e.from.as_str());
        used_features.insert(e.to.as_str());
        if let (Some(&ma), Some(&mb)) =
            (feat_to_mod.get(e.from.as_str()), feat_to_mod.get(e.to.as_str()))
        {
            mod_neighbors[ma].push(mb);
            mod_neighbors[mb].push(ma);
        }
    }

    // 3. Determine visible features per module according to Minimal / Standard / Full.
    let visible_features: Vec<Vec<usize>> = g
        .modules
        .iter()
        .map(|m| match state.card_mode(&m.id) {
            CanvasNodeMode::Minimal => Vec::new(),
            CanvasNodeMode::Full => (0..m.features.len()).collect(),
            CanvasNodeMode::Standard => m
                .features
                .iter()
                .enumerate()
                .filter(|(_, f)| used_features.contains(f.id.as_str()))
                .map(|(idx, _)| idx)
                .collect(),
        })
        .collect();

    // 4. Compute columns: per-project lanes in multi-project workbench, or module topology columns in single-project view.
    let (lane_order, mut cols) = if multi_col_modules {
        (
            Vec::new(),
            compute_module_columns(g.modules.len(), &active_edges, &feat_to_mod),
        )
    } else {
        let lane_order = compute_lane_order(g, &active_edges);
        let mut proj_col: HashMap<&str, usize> = HashMap::new();
        for (col, &orig_idx) in lane_order.iter().enumerate() {
            proj_col.insert(g.projects[orig_idx].id.as_str(), col);
        }
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); lane_order.len()];
        for (mi, m) in g.modules.iter().enumerate() {
            if let Some(&col) = proj_col.get(m.project_id.as_str()) {
                cols[col].push(mi);
            }
        }
        (lane_order, cols)
    };

    // 5. Run 4-pass barycenter ordering across columns to minimize edge crossings.
    let mut mod_col_pre = vec![0usize; g.modules.len()];
    for (c, col_mods) in cols.iter().enumerate() {
        for &mi in col_mods {
            mod_col_pre[mi] = c;
        }
    }
    for col_mods in &mut cols {
        col_mods.sort_by_key(|&mi| (mod_neighbors[mi].is_empty(), mi));
    }
    let mut mod_rank = vec![0.0f32; g.modules.len()];
    let update_ranks = |cols: &[Vec<usize>], mod_rank: &mut [f32]| {
        for col_mods in cols {
            for (pos, &mi) in col_mods.iter().enumerate() {
                mod_rank[mi] = pos as f32;
            }
        }
    };
    update_ranks(&cols, &mut mod_rank);
    for pass in 0..4 {
        let iter_cols: Vec<usize> = if pass % 2 == 0 {
            (0..cols.len()).collect()
        } else {
            (0..cols.len()).rev().collect()
        };
        for c in iter_cols {
            let mut scored: Vec<(bool, f32, usize)> = cols[c]
                .iter()
                .map(|&mi| {
                    let mut sum = 0.0f32;
                    let mut cnt = 0usize;
                    for &nb in &mod_neighbors[mi] {
                        if mod_col_pre[nb] != c {
                            sum += mod_rank[nb];
                            cnt += 1;
                        }
                    }
                    if cnt == 0 {
                        (true, mod_rank[mi], mi)
                    } else {
                        (false, sum / cnt as f32, mi)
                    }
                })
                .collect();
            scored.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.total_cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            cols[c] = scored.into_iter().map(|(_, _, mi)| mi).collect();
            update_ranks(&cols, &mut mod_rank);
        }
    }

    // 6. Place module cards and register feature ports.
    let col_w = if multi_col_modules { 360. } else { LANE };
    let num_cols = cols.len();
    let mut heights = vec![68.; num_cols];
    let mut counts = vec![0; num_cols];
    let mut cards = vec![(0., 0.); g.modules.len()];
    let mut mod_col = vec![0usize; g.modules.len()];
    let mut ports: HashMap<&str, (usize, usize, &str)> = HashMap::new();
    let mut lit = HashSet::new();
    let mut features = HashSet::new();
    let mut domain_members: HashSet<usize> = HashSet::new();
    let mut domain_features: HashSet<&str> = HashSet::new();
    if let Some(did) = state.focus_domain.as_deref()
        && let Some(dom) = g.business_domains.iter().find(|d| d.id == did)
    {
        for mem in &dom.members {
            if let Some((mi, m)) = g
                .modules
                .iter()
                .enumerate()
                .find(|(_, m)| m.project_id == mem.project_id && m.id == mem.module_id)
            {
                domain_members.insert(mi);
                lit.insert(mi);
                for f in &m.features {
                    if mem.scope == "all" || mem.chain_ids.contains(&f.id) {
                        domain_features.insert(f.id.as_str());
                        features.insert(f.id.clone());
                    }
                }
            }
        }
    }

    for (col, col_mods) in cols.iter().enumerate() {
        for &mi in col_mods {
            let m = &g.modules[mi];
            let vis = &visible_features[mi];
            counts[col] += 1;
            mod_col[mi] = col;
            cards[mi] = (col as f32 * col_w + (col_w - CARD) / 2., heights[col]);
            heights[col] += HEAD
                + if m.progress.is_null() { 0. } else { 36. }
                + 22.
                + ROW * vis.len() as f32;
            let vis_pos: HashMap<usize, usize> = vis
                .iter()
                .enumerate()
                .map(|(row_idx, &feat_idx)| (feat_idx, row_idx + 1))
                .collect();
            for (feat_idx, f) in m.features.iter().enumerate() {
                let row = vis_pos.get(&feat_idx).copied().unwrap_or(0);
                ports.insert(&f.id, (mi, row, &f.name));
            }
            if state.focus.as_ref().is_some_and(|f| f.matches(m)) {
                lit.insert(mi);
            }
        }
    }

    // 7. Group edges between `(a, r, b, t, internal)`.
    let mut groups: BTreeMap<(usize, usize, usize, usize, bool), (bool, bool, bool, Vec<String>)> =
        BTreeMap::new();
    for edge in &active_edges {
        let (Some(&(a, r, from)), Some(&(b, t, to))) =
            (ports.get(edge.from.as_str()), ports.get(edge.to.as_str()))
        else {
            continue;
        };
        if a == b && r == t {
            continue;
        }
        let internal = g.modules[a].project_id == g.modules[b].project_id;
        let wire_key = (g.modules[a].id.clone(), g.modules[b].id.clone());
        let wire_selected = state.selected_wire.as_ref() == Some(&wire_key);
        let wire_hovered = state.hover_wire.as_ref() == Some(&wire_key);
        let active = wire_selected
            || state
                .focus
                .as_ref()
                .is_some_and(|focus| match focus.feature() {
                    Some(id) => id == edge.from || id == edge.to,
                    None => focus.matches(&g.modules[a]) || focus.matches(&g.modules[b]),
                })
            || (!domain_members.is_empty()
                && domain_features.contains(edge.from.as_str())
                && domain_features.contains(edge.to.as_str()));
        if active || wire_hovered {
            lit.extend([a, b]);
            features.extend([edge.from.clone(), edge.to.clone()]);
        }
        let item = groups
            .entry((a, r, b, t, internal))
            .or_insert((false, false, false, Vec::new()));
        item.0 |= active;
        item.1 |= wire_hovered;
        item.2 |= wire_selected;
        item.3.push(format!("{} → {}  ·  {}", from, to, edge.label));
    }

    // 8. Port fanning: spread multiple collapsed (row == 0) wires cleanly across card header height.
    let base_y = |mi: usize, row: usize| -> f32 {
        let (_, y) = cards[mi];
        if row == 0 {
            y + HEAD / 2.
        } else {
            y + HEAD + (row as f32 - 0.5) * ROW
        }
    };
    let entries: Vec<_> = groups.into_iter().collect();
    let mut out_slots: HashMap<(usize, i8), Vec<(f32, usize)>> = HashMap::new();
    let mut in_slots: HashMap<(usize, i8), Vec<(f32, usize)>> = HashMap::new();
    for (idx, ((a, r, b, t, _), _)) in entries.iter().enumerate() {
        let xa = cards[*a].0;
        let xb = cards[*b].0;
        let out_side: i8 = if xa <= xb { 1 } else { -1 };
        let in_side: i8 = if xa == xb || xa > xb { 1 } else { -1 };
        if *r == 0 {
            out_slots
                .entry((*a, out_side))
                .or_default()
                .push((base_y(*b, *t), idx));
        }
        if *t == 0 {
            in_slots
                .entry((*b, in_side))
                .or_default()
                .push((base_y(*a, *r), idx));
        }
    }
    let mut out_offset = vec![0.0f32; entries.len()];
    let mut in_offset = vec![0.0f32; entries.len()];
    let assign_fan = |slots: HashMap<(usize, i8), Vec<(f32, usize)>>, offsets: &mut [f32]| {
        for (_, mut list) in slots {
            if list.len() <= 1 {
                continue;
            }
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let span = (HEAD - 20.0).min((list.len() - 1) as f32 * 8.0);
            let step = span / (list.len() - 1) as f32;
            for (rank, (_, idx)) in list.into_iter().enumerate() {
                offsets[idx] = -span / 2.0 + rank as f32 * step;
            }
        }
    };
    assign_fan(out_slots, &mut out_offset);
    assign_fan(in_slots, &mut in_offset);

    // 9. Route wires using smooth cubic Bezier curves.
    let mut wires = Vec::with_capacity(entries.len());
    let mut long_tracks = 0usize;
    for (idx, ((a, r, b, t, internal), (active, hovered, selected, labels))) in
        entries.into_iter().enumerate()
    {
        let (xa, _) = cards[a];
        let (xb, _) = cards[b];
        let ya = base_y(a, r) + out_offset[idx];
        let yb = base_y(b, t) + in_offset[idx];
        let col_diff = mod_col[a].abs_diff(mod_col[b]);

        let points = if col_diff == 0 {
            // Same-lane internal link: smooth right-side C-curve.
            let sx = xa + CARD;
            let ex = xb + CARD;
            let bulge = (32.0 + (ya - yb).abs() * 0.16).clamp(32.0, 96.0);
            sample_cubic((sx, ya), (sx + bulge, ya), (ex + bulge, yb), (ex, yb), 14)
        } else if col_diff == 1 {
            // Adjacent lanes: clean horizontal-tangent S-curve.
            let dir = if xa < xb { 1.0 } else { -1.0 };
            let sx = if dir > 0.0 { xa + CARD } else { xa };
            let ex = if dir > 0.0 { xb } else { xb + CARD };
            let dx = (ex - sx).abs();
            let handle = (dx * 0.46).clamp(36.0, 110.0);
            sample_cubic(
                (sx, ya),
                (sx + dir * handle, ya),
                (ex - dir * handle, yb),
                (ex, yb),
                16,
            )
        } else {
            // Multi-lane skip: arched curve above cards with distinct vertical clearance.
            let dir = if xa < xb { 1.0 } else { -1.0 };
            let sx = if dir > 0.0 { xa + CARD } else { xa };
            let ex = if dir > 0.0 { xb } else { xb + CARD };
            let track_y = 46.0 + (long_tracks as f32) * 8.0;
            long_tracks += 1;
            let mid_x = (sx + ex) * 0.5;
            let mut pts = sample_cubic(
                (sx, ya),
                (sx + dir * 44.0, ya),
                (sx + dir * 28.0, track_y),
                (mid_x, track_y),
                10,
            );
            let tail = sample_cubic(
                (mid_x, track_y),
                (ex - dir * 28.0, track_y),
                (ex - dir * 44.0, yb),
                (ex, yb),
                10,
            );
            pts.extend(tail.into_iter().skip(1));
            pts
        };

        wires.push(Wire {
            key: (g.modules[a].id.clone(), g.modules[b].id.clone()),
            points,
            internal,
            active,
            hovered,
            selected,
            count: labels.len(),
        });
    }
    wires.sort_by_key(|w| (w.active, w.hovered, w.selected));
    Scene {
        lane_order,
        cards,
        visible_features,
        counts,
        w: col_w * num_cols.max(1) as f32,
        h: heights.into_iter().fold(170., f32::max),
        wires,
        lit,
        features,
    }
}

fn button(label: impl Into<SharedString>, on: bool) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    div()
        .id(ElementId::Name(label.clone()))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
        .text_size(px(11.))
        .when(on, |d| {
            d.bg(Theme::bg_selected())
                .text_color(Theme::accent_blue())
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!on, |d| {
            d.text_color(Theme::text_secondary())
                .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
        })
        .child(label)
}

impl CodialApp {
    fn board_row(
        &self,
        m: &BoardModule,
        feature: Option<String>,
        lit: bool,
        project_view: Option<&str>,
        z: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = m.id.clone();
        let project = m.project_id.clone();
        let name = m.name.clone();
        let keep_project = project_view.map(str::to_owned);
        let key = SharedString::from(format!("board-row-{project:?}-{id:?}-{feature:?}"));
        let selected = self
            .board
            .focus
            .as_ref()
            .is_some_and(|f| f.matches(m) && f.feature() == feature.as_deref());
        div()
            .id(key)
            .flex()
            .items_center()
            .flex_none()
            .gap(px(7. * z))
            .px(px(10. * z))
            .cursor_pointer()
            .text_size(px(12. * z))
            .text_color(if selected || lit {
                Theme::accent_blue()
            } else {
                Theme::text_primary()
            })
            .when(selected, |d| d.bg(Theme::bg_selected()))
            .hover(|s| s.bg(Theme::bg_hover()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                if e.click_count() > 1 {
                    this.open_module(&id, &name, feature.clone());
                } else if let Some(pid) = keep_project.as_deref() {
                    if feature.is_none() {
                        this.board.toggle_project_module(pid, &id);
                    } else {
                        this.board.focus_card(&project, &id, feature.clone());
                    }
                    this.selected_node_id = Some(format!("project:{pid}"));
                    this.selected_feature = feature.clone();
                    this.inspected = None;
                } else {
                    this.board.focus_card(&project, &id, feature.clone());
                    this.selected_node_id = Some(format!("module:{id}"));
                    this.selected_feature = feature.clone();
                    this.inspected = None;
                    this.select_design_module(&project, &id);
                }
                cx.notify();
            }))
    }

    fn project_board_view(&self, project_id: &str) -> Option<Workbench> {
        let g = self.facts.workbench.as_ref()?;
        let modules: Vec<_> = g
            .modules
            .iter()
            .filter(|m| m.project_id == project_id)
            .cloned()
            .collect();
        let features: HashSet<_> = modules
            .iter()
            .flat_map(|m| m.features.iter().map(|f| &f.id))
            .collect();
        let mut projects: Vec<_> = g
            .projects
            .iter()
            .filter(|p| p.id == project_id)
            .cloned()
            .collect();
        if projects.is_empty() {
            let name = self
                .tree
                .iter()
                .find(|p| p.project_id == project_id)
                .map(|p| p.project_name.clone())
                .unwrap_or_else(|| project_id.to_owned());
            projects.push(crate::api::types::BoardProject {
                id: project_id.to_owned(),
                name,
            });
        }
        Some(Workbench {
            revision: g.revision.clone(),
            projects,
            edges: g
                .edges
                .iter()
                .filter(|e| features.contains(&e.from) && features.contains(&e.to))
                .cloned()
                .collect(),
            modules,
            ..Default::default()
        })
    }

    pub(super) fn render_project_board(
        &self,
        project_id: &str,
        surface: gpui::Stateful<gpui::Div>,
        tab: u64,
        vp: CanvasViewport,
        bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let Some(g) = self.project_board_view(project_id) else {
            return surface.child(
                div()
                    .p(px(36.))
                    .text_color(Theme::text_secondary())
                    .child(crate::i18n::t("workbench-loading-modules")),
            );
        };
        let board_key = Some(format!("project-board:{project_id}"));
        self.render_board_scene(
            &g,
            &g,
            None,
            board_key,
            Some(project_id),
            surface,
            tab,
            vp,
            bounds,
            cx,
        )
    }

    pub(super) fn render_board(
        &self,
        surface: gpui::Stateful<gpui::Div>,
        tab: u64,
        vp: CanvasViewport,
        bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if !self.has_workspace() {
            let mut empty = div().size_full().flex().flex_col().items_center().justify_center()
                .gap(px(12.)).text_color(Theme::text_secondary()).text_size(px(13.));
            if self.connected && !self.loading {
                empty = empty.child(crate::i18n::t("bench-choose-root"))
                    .child(agent::button("empty-choose-root", "新建或打开工作区", true, cx,
                        |s, cx| s.open_directory_form(DirectoryMode::Workspace, cx)));
            } else {
                empty = empty.child(crate::i18n::t("bench-loading"));
            }
            return surface.child(empty);
        }
        let Some(g) = self.facts.workbench.as_ref() else {
            return surface.child(crate::i18n::t("bench-loading-projects"));
        };
        if g.projects.is_empty() {
            let empty_view = div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .text_color(Theme::text_secondary())
                .text_size(px(13.))
                .child(format!("「{}」还没有工程", self.current_workspace_name()))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(Theme::text_muted())
                        .child(crate::i18n::t("bench-get-started")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .when(self.can_add_project(), |v| {
                            v.child(agent::button(
                                "empty-import",
                                "导入工程",
                                true,
                                cx,
                                |s, cx| s.open_directory_form(DirectoryMode::Import, cx),
                            ))
                            .child(agent::button(
                                "empty-create",
                                "新建工程",
                                false,
                                cx,
                                |s, cx| s.open_directory_form(DirectoryMode::Create, cx),
                            ))
                        })
                        .child(agent::button(
                            "empty-open-spec",
                            "打开 Spec",
                            false,
                            cx,
                            |s, _| {
                                s.open_canvas_spec();
                                s.spec_request("list", String::new(), serde_json::Value::Null);
                            },
                        )),
                );
            return surface.child(empty_view).when(!(self.bottom_panel_open && self.bottom_panel_tab == BottomPanelTab::Spec), |s| {
                s.child(
                    div()
                        .absolute()
                        .top(px(10.))
                        .right(px(10.))
                        .flex()
                        .items_center()
                        .p(px(3.))
                        .rounded(px(7.))
                        .bg(Theme::bg_popover())
                        .border_1()
                        .border_color(Theme::border())
                        .shadow_sm()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.render_canvas_inspector_toggle_btn(tab, cx)),
                )
            });
        }
        let source = g;
        if let Some(dm) = self.ui_design.design_mode.as_ref() {
            if let Some(single) = self.project_board_view(&dm.project_id) {
                let board_key = Some(format!("workbench:design:{}", dm.project_id));
                return self.render_board_scene(
                    &single,
                    &single,
                    None,
                    board_key,
                    None,
                    surface,
                    tab,
                    vp,
                    bounds,
                    cx,
                );
            }
        }
        let domain = self.domains.selected(g);
        let filtered = self.domains.project(g);
        let view = filtered.as_ref().unwrap_or(g);
        let board_key = Some(format!(
            "workbench:{}:{}",
            domain.map(|d| d.id.as_str()).unwrap_or("all"),
            self.domains.outside
        ));
        self.render_board_scene(source, view, domain, board_key, None, surface, tab, vp, bounds, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_board_scene(
        &self,
        source: &Workbench,
        g: &Workbench,
        domain: Option<&crate::api::types::BusinessDomain>,
        board_key: Option<String>,
        project_view: Option<&str>,
        mut surface: gpui::Stateful<gpui::Div>,
        tab: u64,
        vp: CanvasViewport,
        bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let state = &self.board;
        let scene = layout(g, state, project_view.is_some());
        let (z, dx, dy) = (vp.zoom, vp.pan_x, vp.pan_y);
        if state.hover_wire.is_some() {
            surface = surface.cursor_pointer();
        }
        let (gw, gh) = (scene.w, scene.h);
        if (!vp.initialized || vp.last_center != board_key || vp.auto_fit) && gw > 0. {
            let entity = cx.entity();
            let next_key = board_key.clone();
            surface = surface.child(
                canvas(
                    move |b, window, cx| {
                        let w: f32 = b.size.width.into();
                        let h: f32 = b.size.height.into();
                        if w <= 10. || h <= 10. {
                            return;
                        }
                        window.defer(cx, move |_, cx| {
                            entity.update(cx, |app, cx| {
                                let v = app.viewport_mut(tab);
                                let changed = v.last_center != next_key;
                                let resized = (w - v.last_bounds.0).abs() > 2.
                                    || (h - v.last_bounds.1).abs() > 2.
                                    || (gw - v.last_content.0).abs() > 2.
                                    || (gh - v.last_content.1).abs() > 2.;
                                if !v.initialized || changed || (v.auto_fit && resized) {
                                    v.fit(w, h, gw, gh);
                                    v.pan_y = v.pan_y.max(54.);
                                    v.initialized = true;
                                    v.last_bounds = (w, h);
                                    v.last_content = (gw, gh);
                                    v.last_center = next_key.clone();
                                    cx.notify();
                                }
                            });
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        }
        let x = |v: f32| px(dx + v * z);
        let y = |v: f32| px(dy + v * z);
        if project_view.is_some() && g.modules.is_empty() {
            surface = surface.child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(Theme::text_muted())
                    .child(crate::i18n::t("workbench-empty-modules")),
            );
        }
        for (col, &orig_idx) in scene.lane_order.iter().enumerate() {
            let p = &g.projects[orig_idx];
            let n = scene.counts[col];
            let lane_pid = p.id.clone();
            let lane_pname = p.name.clone();
            let lane_pid_btn = p.id.clone();
            let lane_pname_btn = p.name.clone();
            let in_design = self
                .ui_design
                .design_mode
                .as_ref()
                .is_some_and(|dm| dm.project_id == p.id);
            surface = surface.child(
                div()
                    .id(SharedString::from(format!("wb-lane-{}", p.id)))
                    .absolute()
                    .left(x(col as f32 * LANE + 6.))
                    .top(y(0.))
                    .w(px((LANE - 12.) * z))
                    .h(px(scene.h * z))
                    .rounded(px(9. * z))
                    .border_1()
                    .border_color(if in_design {
                        Theme::accent_purple()
                    } else {
                        Theme::border()
                    })
                    .bg(Theme::bg_app())
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.project_context_menu = None;
                            this.ui_design.lane_context_menu = Some((
                                lane_pid.clone(),
                                lane_pname.clone(),
                                ev.position,
                            ));
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9. * z))
                            .px(px(14. * z))
                            .h(px(39. * z))
                            .bg(Theme::bg_panel_header())
                            .text_size(px(13. * z))
                            .text_color(if in_design {
                                Theme::accent_purple()
                            } else {
                                Theme::accent_blue()
                            })
                            .child(icon(if in_design { Icon::Design } else { Icon::Package }))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(p.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11. * z))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{n} 个模块")),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("wb-lane-design-{}", p.id)))
                                    .px(px(6. * z))
                                    .py(px(2. * z))
                                    .rounded(px(4. * z))
                                    .cursor_pointer()
                                    .text_size(px(10.5 * z))
                                    .when(in_design, |d| {
                                        d.bg(Theme::accent_purple_dim())
                                            .text_color(Theme::accent_purple())
                                    })
                                    .when(!in_design, |d| {
                                        d.text_color(Theme::text_secondary())
                                            .hover(|s| {
                                                s.bg(Theme::bg_hover())
                                                    .text_color(Theme::accent_purple())
                                            })
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if in_design {
                                            this.exit_design_mode();
                                        } else {
                                            this.enter_design_mode(
                                                lane_pid_btn.clone(),
                                                lane_pname_btn.clone(),
                                            );
                                        }
                                        cx.notify();
                                    }))
                                    .child(labeled(Icon::Design,if in_design { crate::i18n::t("uidesign-exit") } else { crate::i18n::t("workbench-design") })),
                            ),
                    )
                    .when(n == 0, |d| {
                        d.child(
                            div()
                                .p(px(26. * z))
                                .text_size(px(12. * z))
                                .text_color(Theme::text_muted())
                                .child(crate::i18n::t("bench-no-modules")),
                        )
                    }),
            );
        }
        let focus =
            state.focus.is_some() || state.focus_domain.is_some() || state.selected_wire.is_some();
        let wires = std::rc::Rc::new(scene.wires);
        let lines = wires.clone();
        surface = surface.child(
            canvas(
                move |_, _, _| lines,
                move |b, lines, window, _| {
                    let pos = |(x, y): Pt| b.origin + point(px(dx + x * z), px(dy + y * z));
                    for w in lines.iter() {
                        let emphasized = w.selected || w.hovered || w.active;
                        let mut color = if emphasized {
                            Theme::accent_blue()
                        } else if w.internal {
                            Theme::text_muted()
                        } else {
                            Theme::accent_blue()
                        };
                        if focus && !emphasized {
                            color.a = 0.09;
                        } else if !emphasized {
                            color.a = if w.internal { 0.28 } else { 0.34 };
                        }
                        if w.hovered || w.selected {
                            let mut halo_color = color;
                            halo_color.a = 0.24;
                            let mut halo = PathBuilder::stroke(px(if w.selected { 7.0 } else { 6.0 }));
                            for pair in w.points.windows(2) {
                                halo.move_to(pos(pair[0]));
                                halo.line_to(pos(pair[1]));
                            }
                            if let Ok(hp) = halo.build() {
                                window.paint_path(hp, halo_color);
                            }
                        }
                        let stroke_w = if w.selected {
                            2.8
                        } else if w.hovered || w.active {
                            2.3
                        } else if w.internal {
                            1.2
                        } else {
                            1.5
                        };
                        let mut path = PathBuilder::stroke(px(stroke_w));
                        let dashed = w.internal;
                        for pair in w.points.windows(2) {
                            let [(x, y), (a, b)] = [pair[0], pair[1]];
                            let len = (x - a).hypot(y - b);
                            if len < 0.1 {
                                continue;
                            }
                            if dashed {
                                let mut k = 0.;
                                let at =
                                    |f: f32| pos((x + (a - x) * f / len, y + (b - y) * f / len));
                                while k < len {
                                    path.move_to(at(k));
                                    path.line_to(at((k + 5.).min(len)));
                                    k += 9.;
                                }
                            } else {
                                path.move_to(pos((x, y)));
                                path.line_to(pos((a, b)));
                            }
                        }
                        let &(ex, ey) = w.points.last().unwrap();
                        let &(px0, py0) = &w.points[w.points.len().saturating_sub(2)];
                        let dx_arr = px0 - ex;
                        let dy_arr = py0 - ey;
                        let arr_len = dx_arr.hypot(dy_arr).max(0.001);
                        let ux = dx_arr / arr_len;
                        let uy = dy_arr / arr_len;
                        let nx = -uy;
                        let ny = ux;
                        path.move_to(pos((ex + ux * 7. + nx * 3.8, ey + uy * 7. + ny * 3.8)));
                        path.line_to(pos((ex, ey)));
                        path.line_to(pos((ex + ux * 7. - nx * 3.8, ey + uy * 7. - ny * 3.8)));
                        if let Ok(p) = path.build() {
                            window.paint_path(p, color);
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        );
        for w in wires.iter().filter(|w| w.count > 1) {
            let mid = w.points[w.points.len() / 2];
            let emphasized = w.selected || w.hovered || w.active;
            if focus && !emphasized {
                continue;
            }
            surface = surface.child(
                div()
                    .absolute()
                    .left(x(mid.0 - 9.))
                    .top(y(mid.1 - 8.))
                    .px(px(4. * z))
                    .py(px(1. * z))
                    .rounded(px(8. * z))
                    .border_1()
                    .border_color(if emphasized {
                        Theme::accent_blue()
                    } else {
                        Theme::border()
                    })
                    .bg(Theme::bg_panel())
                    .text_size(px(10. * z))
                    .text_color(if emphasized {
                        Theme::accent_blue()
                    } else {
                        Theme::text_secondary()
                    })
                    .child(w.count.to_string()),
            );
        }
        for (i, m) in g.modules.iter().enumerate() {
            let (a, b) = scene.cards[i];
            if b == 0. {
                continue;
            }
            let vis_indices = &scene.visible_features[i];
            let open = !vis_indices.is_empty();
            let lit = scene.lit.contains(&i);
            let chosen = state.focus.as_ref().is_some_and(|f| f.matches(m))
                || state.focus_domain.as_deref().is_some_and(|did| {
                    g.business_domains.iter().any(|d| {
                        d.id == did
                            && d.members
                                .iter()
                                .any(|mem| mem.project_id == m.project_id && mem.module_id == m.id)
                    })
                });
            let key = m.id.clone();
            let member = domain.and_then(|d| {
                d.members
                    .iter()
                    .find(|v| v.module_id == m.id && v.project_id == m.project_id)
            });
            let total = source
                .modules
                .iter()
                .find(|original| original.id == m.id && original.project_id == m.project_id)
                .map_or(m.features.len(), |original| original.features.len());
            let external = domain.is_some() && member.is_none();
            let more = self.domains.extra.contains(&m.id);
            let label = if domain.is_none() {
                format!(
                    "{} 功能    {} 入口    {} 出口",
                    m.features.len(),
                    m.entries,
                    m.exits
                )
            } else if external {
                format!("域外依赖  ·  {} / {} 功能", m.features.len(), total)
            } else {
                format!("{} / {} 功能", m.features.len(), total)
            };
            let docs_id = m.id.clone();
            let changed = self.facts.impact["affectedModules"]
                .as_array()
                .is_some_and(|v| v.iter().any(|id| id == &m.id));
            let mut card = div()
                .absolute()
                .left(x(a))
                .top(y(b))
                .w(px(CARD * z))
                .rounded(px(9. * z))
                .shadow_sm()
                .border_1()
                .border_color(if chosen {
                    Theme::accent_blue()
                } else if lit {
                    Theme::accent_cyan()
                } else {
                    Theme::border_strong()
                })
                .when(focus && !lit, |d| d.opacity(0.53))
                .bg(Theme::bg_card())
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    self.board_row(m, None, lit, project_view, z, cx)
                        .h(px(HEAD * z))
                        .when(!chosen, |v| v.bg(Theme::bg_card_header()))
                        .child(
                            div()
                                .id(SharedString::from(format!("expand-{key}")))
                                .px(px(5. * z))
                                .py(px(9. * z))
                                .rounded(px(4.))
                                .text_color(Theme::accent_blue())
                                .hover(|s| s.bg(Theme::bg_selected()))
                                .child(icon(if open { Icon::Down } else { Icon::Right }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.board.toggle_card(&key);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4. * z))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(13. * z))
                                        .child(if changed {
                                            format!("•  {}", m.name)
                                        } else {
                                            m.name.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11. * z))
                                        .text_color(Theme::text_muted())
                                        .when(external, |s| s.text_color(Theme::accent_amber()))
                                        .child(label),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("spec-{docs_id}")))
                                .py(px(5. * z))
                                .px(px(5. * z))
                                .rounded(px(5. * z))
                                .bg(Theme::bg_selected())
                                .text_color(Theme::accent_blue())
                                .text_size(px(11. * z))
                                .child(crate::i18n::t("bench-docs"))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.selected_node_id = Some(format!("module:{docs_id}"));
                                    cx.notify();
                                })),
                        )
                        .when(
                            member.is_some_and(|v| v.scope == "selected")
                                && (more || total > m.features.len()),
                            |row| {
                                let id = m.id.clone();
                                row.child(
                                    div()
                                        .id(SharedString::from(format!("extra-{id}")))
                                        .px(px(5. * z))
                                        .py(px(6. * z))
                                        .rounded(px(4.))
                                        .text_size(px(11. * z))
                                        .text_color(Theme::accent_blue())
                                        .hover(|s| s.bg(Theme::bg_selected()))
                                        .child(if more {
                                            "收起其他".to_owned()
                                        } else {
                                            format!("+{} 功能", total - m.features.len())
                                        })
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            if !s.domains.extra.remove(&id) {
                                                s.domains.extra.insert(id.clone());
                                            }
                                            s.board.set_open(&id, true);
                                            s.board.focus = None;
                                            s.sync_selection();
                                            cx.notify();
                                        })),
                                )
                            },
                        ),
                );
            for &feat_idx in vis_indices {
                let f = &m.features[feat_idx];
                let hot = scene.features.contains(&f.id);
                card = card.child(
                    self.board_row(m, Some(f.id.clone()), hot, project_view, z, cx)
                        .h(px(ROW * z))
                        .border_t_1()
                        .border_color(Theme::border())
                        .child(
                            div()
                                .text_color(if hot {
                                    Theme::accent_blue()
                                } else {
                                    Theme::text_muted()
                                })
                                .child("ƒ"),
                        )
                        .child(div().flex_1().truncate().child(f.name.clone())),
                );
            }
            if !m.progress.is_null() {
                let p = &m.progress;
                let done = p["done"].as_u64().unwrap_or(0);
                let total = p["total"].as_u64().unwrap_or(0);
                let color = if p["status"] == "review" {
                    Theme::accent_amber()
                } else {
                    Theme::accent_green()
                };
                let id = m.id.clone();
                let dev = id.clone();
                card = card.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .h(px(36. * z))
                        .bg(Theme::bg_card_header())
                        .border_t_1()
                        .border_color(Theme::border())
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .text_size(px(11. * z))
                                .text_color(color)
                                .px(px(10. * z))
                                .gap(px(6. * z))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .id(SharedString::from(format!("req-{id}")))
                                        .flex_1()
                                        .truncate()
                                        .cursor_pointer()
                                        .child(format!(
                                            "{}  {}",
                                            if p["status"] == "review" {
                                                "待验收"
                                            } else {
                                                "进行中"
                                            },
                                            p["title"].as_str().unwrap_or("")
                                        ))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.selected_node_id = Some(format!("module:{id}"));
                                            s.specs.tab = "spec";
                                            s.specs.pane_mode = "docs";
                                            s.open_canvas_spec();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("dev-{dev}")))
                                        .cursor_pointer()
                                        .child(format!("{done} / {total}"))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.selected_node_id = Some(format!("module:{dev}"));
                                            s.specs.tab = "execution";
                                            s.specs.pane_mode = "docs";
                                            s.open_canvas_spec();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .h(px(3. * z))
                                .w(px((CARD - 2.) * z * done as f32 / total.max(1) as f32))
                                .bg(color),
                        ),
                );
            }
            surface = surface.child(card);
        }
        let (width, height) = (scene.w, scene.h);
        let hit_wire = |wires: &[Wire], x: f32, y: f32, zoom: f32| -> Option<WireKey> {
            let pad = 6. / zoom.max(0.2);
            wires
                .iter()
                .rev()
                .find(|w| {
                    w.points.windows(2).any(|p| {
                        let (a, b) = p[0];
                        let (u, v) = p[1];
                        x >= a.min(u) - pad
                            && x <= a.max(u) + pad
                            && y >= b.min(v) - pad
                            && y <= b.max(v) + pad
                    })
                })
                .map(|w| w.key.clone())
        };
        let hover_bounds = bounds.clone();
        let click_bounds = bounds.clone();
        let click_wires = wires.clone();
        let keep_project_blank = project_view.map(str::to_owned);
        surface = surface
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if let Some((drag_tab, start_pos, orig_x, orig_y)) = this.dragging_canvas {
                    if drag_tab == tab {
                        let ddx: f32 = (e.position.x - start_pos.x).into();
                        let ddy: f32 = (e.position.y - start_pos.y).into();
                        let entry = this.viewport_mut(tab);
                        entry.auto_fit = false;
                        entry.pan_x = orig_x + ddx;
                        entry.pan_y = orig_y + ddy;
                        cx.notify();
                        return;
                    }
                }
                let origin = hover_bounds.get().origin;
                let v = this.viewport_mut(tab);
                let x = (f32::from(e.position.x - origin.x) - v.pan_x) / v.zoom;
                let y = (f32::from(e.position.y - origin.y) - v.pan_y) / v.zoom;
                let next_key = hit_wire(&wires, x, y, v.zoom);
                if this.board.hover_wire != next_key {
                    this.board.hover_wire = next_key;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseUpEvent, _, cx| {
                    let was_click =
                        this.dragging_canvas.is_some_and(|(drag_tab, start_pos, _, _)| {
                            drag_tab == tab && {
                                let ddx: f32 = (e.position.x - start_pos.x).into();
                                let ddy: f32 = (e.position.y - start_pos.y).into();
                                ddx.hypot(ddy) < 5.0
                            }
                        });
                    this.dragging_canvas = None;
                    if was_click {
                        let origin = click_bounds.get().origin;
                        let v = this.viewport_mut(tab);
                        let x = (f32::from(e.position.x - origin.x) - v.pan_x) / v.zoom;
                        let y = (f32::from(e.position.y - origin.y) - v.pan_y) / v.zoom;
                        if let Some(wk) = hit_wire(&click_wires, x, y, v.zoom) {
                            if this.board.selected_wire.as_ref() == Some(&wk) {
                                this.board.selected_wire = None;
                            } else {
                                this.board.selected_wire = Some(wk);
                                this.board.focus = None;
                                this.board.focus_domain = None;
                            }
                        } else {
                            this.board.focus = None;
                            this.board.focus_domain = None;
                            this.board.selected_wire = None;
                            this.selected_feature = None;
                            if let Some(pid) = keep_project_blank.as_deref() {
                                this.selected_node_id = Some(format!("project:{pid}"));
                            } else {
                                this.selected_node_id = None;
                            }
                            this.inspected = None;
                        }
                        cx.notify();
                    }
                }),
            );
        let cur_board_mode = state.mode;
        let project_hud_title = project_view.map(|pid| {
            g.projects
                .first()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pid.to_owned())
        });
        let left_hud = div()
            .id("board-left-hud")
            .occlude()
            .absolute()
            .left(px(12.))
            .top(px(9.))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(Theme::border())
            .bg(Theme::bg_popover())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(project_view.is_none() && domain.is_some(), |v| {
                v.child(button("全部", false).flex().items_center().child(icon(Icon::Left)).flex_none().on_click(cx.listener(
                    |this, _, _, cx| {
                        this.enter_workbench_domain(None);
                        cx.notify();
                    },
                )))
            })
            .when_some(project_hud_title, |v, pname| {
                v.child(
                    div()
                        .max_w(px(180.))
                        .truncate()
                        .px(px(4.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(11.5))
                        .text_color(Theme::text_primary())
                        .child(format!("工程 · {pname}")),
                )
            })
            .when_some(domain, |v, d| {
                v.child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::accent_blue())
                        .text_size(px(11.5))
                        .child(d.name.clone()),
                )
            })
            .when(project_view.is_some(), |v| {
                v.child(
                    div()
                        .flex_none()
                        .px(px(4.))
                        .text_size(px(11.))
                        .text_color(Theme::text_secondary())
                        .child(format!("{} 模块", g.modules.len())),
                )
            })
            .when(project_view.is_none(), |v| {
                let design_open = self.mode_picker_menu == Some(ModePickerMenu::Design);
                v.when(domain.is_some(), |d| {
                    d.child(div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(Theme::border()))
                })
                .child(
                    div()
                        .id("wb-hud-mode-design")
                        .flex_none()
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(if design_open {
                            Theme::accent_purple_dim()
                        } else {
                            gpui::rgba(0x00000000)
                        })
                        .text_size(px(11.))
                        .text_color(if design_open {
                            Theme::accent_purple()
                        } else {
                            Theme::text_secondary()
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_mode_picker(ModePickerMenu::Design);
                            cx.notify();
                        }))
                        .flex().items_center().gap(px(4.)).child(labeled(Icon::Design,crate::tr!("workbench-enter-ui-design"))).child(icon(Icon::Down)),
                )
            });

        let ic = Theme::text_secondary();
        let zoom_out_bounds = bounds.clone();
        let zoom_in_bounds = bounds.clone();
        let fit_bounds = bounds.clone();
        let right_hud = div()
            .id("board-right-hud")
            .occlude()
            .absolute()
            .right(px(12.))
            .top(px(9.))
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(Theme::border())
            .bg(Theme::bg_popover())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(domain.is_some(), |d| {
                d.child(
                    button(crate::tr!("canvas-filter-external"), self.domains.outside)
                        .flex_none()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.domains.outside ^= true;
                            this.board.focus = None;
                            this.board.selected_wire = None;
                            if let Some(v) = this.canvas_viewports.get_mut(&tab) {
                                v.initialized = false;
                            }
                            this.sync_selection();
                            cx.notify();
                        })),
                )
            })
            .when(project_view.is_none(), |d| {
                d.child(
                    button(crate::tr!("canvas-filter-intra"), state.show_internal)
                        .flex_none()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.board.show_internal ^= true;
                            cx.notify();
                        })),
                )
            })
            .when(domain.is_some() || project_view.is_none(), |d| {
                d.child(div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(Theme::border()))
            })
            .child(
                div()
                    .id(("board-zoom-out", tab))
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
                        let v = this.viewport_mut(tab);
                        v.auto_fit = false;
                        v.zoom_at(
                            f32::from(size.width) * 0.5,
                            f32::from(size.height) * 0.5,
                            v.zoom * 0.85,
                        );
                        cx.notify();
                    }))
                    .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("canvas-zoom-out")))
                    .child(glyph(Icon::ZoomOut, ic)),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(2.))
                    .text_color(Theme::text_secondary())
                    .text_size(px(11.))
                    .child(format!("{:.0}%", z * 100.)),
            )
            .child(
                div()
                    .id(("board-zoom-in", tab))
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
                        let v = this.viewport_mut(tab);
                        v.auto_fit = false;
                        v.zoom_at(
                            f32::from(size.width) * 0.5,
                            f32::from(size.height) * 0.5,
                            v.zoom * 1.18,
                        );
                        cx.notify();
                    }))
                    .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("canvas-zoom-in")))
                    .child(glyph(Icon::ZoomIn, ic)),
            )
            .child(div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(Theme::border()))
            .child(
                div()
                    .id(("board-fit", tab))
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
                        let v = this.viewport_mut(tab);
                        v.auto_fit = !v.auto_fit;
                        if v.auto_fit {
                            let w: f32 = size.width.into();
                            let h: f32 = size.height.into();
                            v.fit(w, h, width, height);
                            v.pan_y = v.pan_y.max(54.);
                            v.initialized = true;
                            v.last_bounds = (w, h);
                            v.last_content = (width, height);
                        }
                        cx.notify();
                    }))
                    .tooltip(crate::ui::tree_pane::tooltip(crate::tr!("canvas-fit-view")))
                    .child(glyph(Icon::FitView, if vp.auto_fit {
                        Theme::accent_blue()
                    } else {
                        ic
                    })),
            )
            .child(div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(Theme::border()))
            .child(self.render_node_mode_picker_btn(tab, cur_board_mode, cx))
            .when(!(self.bottom_panel_open && self.bottom_panel_tab == BottomPanelTab::Spec), |d| {
                d.child(div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(Theme::border()))
                    .child(self.render_canvas_inspector_toggle_btn(tab, cx))
            });

        surface
            .child(left_hud)
            .child(right_hud)
            .when_some(
                self.render_node_mode_dropdown_menu(tab, cur_board_mode, cx),
                |s, menu| s.child(menu),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Workbench {
        serde_json::from_value(serde_json::json!({
 "projects":[{"id":"web","name":"frontend"},{"id":"api","name":"backend"}],
 "modules":[{"projectId":"web","id":"a","name":"登录","entries":1,"exits":2,"features":[{"id":"f","name":"login"},{"id":"g","name":"logout"}]},
 {"projectId":"api","id":"b","name":"认证","entries":1,"exits":0,"features":[{"id":"h","name":"auth"}]}],
 "edges":[{"from":"f","to":"h","label":"login"},{"from":"g","to":"h","label":"logout"},{"from":"f","to":"g","label":"internal"}]
 })).unwrap()
    }
    #[test]
    fn member_highlight_keeps_domain_inspector_and_card_positions() {
        let mut g = sample();
        g.business_domains.push(
            serde_json::from_value(serde_json::json!({
                "id":"login", "members":[{"projectId":"web","moduleId":"a","scope":"all"},
                                          {"projectId":"api","moduleId":"b","scope":"all"}]
            }))
            .unwrap(),
        );
        let mut state = State::default();
        let before = layout(&g, &state, false);
        state.selected_wire = Some(("a".into(), "b".into()));
        state.toggle_member("login", "web", "a");
        state.sync(Some(&g));
        assert!(state.selected_wire.is_none());
        assert!(state.member_highlighted("login", "web", "a"));
        assert!(!state.member_highlighted("login", "api", "a"));
        assert_eq!(state.inspector_target(), None);
        let focused = layout(&g, &state, false);
        assert_eq!(before.cards, focused.cards);
        assert_eq!(focused.lit, HashSet::from([0, 1]));
        assert_eq!(focused.features.len(), 3);
        assert!(focused.wires.iter().all(|wire| wire.active));
        state.toggle_member("login", "api", "b");
        assert!(!state.member_highlighted("login", "web", "a"));
        assert!(state.member_highlighted("login", "api", "b"));
        assert!(layout(&g, &state, false).wires.iter().all(|wire| wire.active));
        state.toggle_member("login", "api", "b");
        assert!(state.focus.is_none());
        assert!(layout(&g, &state, false).lit.is_empty());
        state.toggle_member("login", "web", "a");
        g.business_domains[0].members.remove(0);
        state.sync(Some(&g));
        assert!(state.focus.is_none());
        state.focus_card("api", "b", Some("h".into()));
        assert_eq!(state.inspector_target(), Some(("b", Some("h"))));
    }

    #[test]
    fn domain_list_highlight_is_project_scoped_and_respects_edge_filters() {
        let mut g = sample();
        g.modules.push(
            serde_json::from_value(serde_json::json!({
                "id":"a","projectId":"api","name":"Other","features":[],"entries":0,"exits":0
            }))
            .unwrap(),
        );
        let mut state = State::default();
        state.toggle_member("d", "api", "a");
        let scene = layout(&g, &state, false);
        assert_eq!(scene.lit, HashSet::from([2]));
        assert!(!scene.wires.iter().any(|w| w.active));
        state.toggle_member("d", "web", "a");
        let scene = layout(&g, &state, false);
        assert!(!scene.lit.contains(&2));
        assert!(scene.wires.iter().all(|w| !w.internal));
    }

    #[test]
    fn aggregation_focus_and_partial_expansion() {
        let g = sample();
        let mut s = State::default();
        // Default is Standard: only features used by active cross-project edges are shown.
        let std_scene = layout(&g, &s, false);
        assert_eq!(std_scene.lane_order, vec![0, 1]);
        assert_eq!(std_scene.visible_features[0], vec![0, 1]);
        assert_eq!(std_scene.visible_features[1], vec![0]);
        assert_eq!(std_scene.wires.len(), 2);

        // Minimal collapses cards and aggregates the 2 cross-project edges into 1 wire.
        s.set_mode(CanvasNodeMode::Minimal);
        let collapsed = layout(&g, &s, false);
        assert_eq!(collapsed.wires.len(), 1);
        assert_eq!(collapsed.wires[0].count, 2);

        // Enabling internal edges + expanding card "a" reveals all 3 edges with distinct ports.
        s.show_internal = true;
        s.toggle_card("a");
        let open = layout(&g, &s, false);
        assert_eq!(open.wires.len(), 3);
        assert_ne!(open.wires[0].points[0], open.wires[2].points[0]);

        s.focus_card("web", "a", Some("f".into()));
        let focused = layout(&g, &s, false);
        assert_eq!(open.cards, focused.cards);
        assert_eq!(focused.wires.len(), 3);
        assert_eq!(focused.wires.iter().filter(|w| w.active).count(), 2);
        assert!(focused.features.contains("h") && focused.features.contains("g"));

        s.set_mode(CanvasNodeMode::Full);
        assert!(s.is_open("a") && s.is_open("b"));
        s.sync(Some(&Workbench::default()));
        assert_eq!(s.mode, CanvasNodeMode::Full);
        assert!(s.overrides.is_empty() && s.focus.is_none());
    }

    #[test]
    fn project_list_highlight_lights_module_and_connected_nodes() {
        let mut g: Workbench = serde_json::from_value(serde_json::json!({
            "projects":[{"id":"web","name":"frontend"}],
            "modules":[
                {"projectId":"web","id":"a","name":"登录","entries":1,"exits":1,"features":[{"id":"f","name":"login"}]},
                {"projectId":"web","id":"b","name":"会话","entries":1,"exits":0,"features":[{"id":"g","name":"session"}]},
                {"projectId":"web","id":"c","name":"设置","entries":1,"exits":0,"features":[{"id":"h","name":"settings"}]}
            ],
            "edges":[{"from":"f","to":"g","label":"calls"}]
        }))
        .unwrap();
        let mut state = State::default();
        state.toggle_project_module("web", "a");
        assert!(state.project_module_highlighted("web", "a"));
        state.sync(Some(&g));
        assert!(state.project_module_highlighted("web", "a"));
        let scene = layout(&g, &state, true);
        // Connected upstream "a" sits left of downstream "b", and isolated "c" sits in the next column.
        assert!(scene.cards[0].0 < scene.cards[1].0);
        assert!(scene.cards[1].0 < scene.cards[2].0);
        assert_eq!(scene.lit, HashSet::from([0, 1]));
        assert!(!scene.lit.contains(&2));
        assert!(scene.wires.iter().all(|w| w.active));
        state.toggle_project_module("web", "a");
        assert!(!state.project_module_highlighted("web", "a"));
        assert!(layout(&g, &state, true).lit.is_empty());
        state.toggle_project_module("web", "a");
        g.modules.retain(|m| m.id != "a");
        state.sync(Some(&g));
        assert!(state.focus.is_none());
    }

    #[test]
    fn workbench_domain_list_highlight_lights_domain_members_and_edges() {
        let mut g = sample();
        g.modules.push(
            serde_json::from_value(serde_json::json!({
                "id":"c","projectId":"api","name":"其他","features":[{"id":"x","name":"x"}],"entries":0,"exits":0
            }))
            .unwrap(),
        );
        g.business_domains.push(
            serde_json::from_value(serde_json::json!({
                "id":"login",
                "members":[
                    {"projectId":"web","moduleId":"a","scope":"all"},
                    {"projectId":"api","moduleId":"b","scope":"all"}
                ]
            }))
            .unwrap(),
        );
        let mut state = State::default();
        state.toggle_domain("login");
        assert!(state.domain_highlighted("login"));
        state.sync(Some(&g));
        let scene = layout(&g, &state, false);
        assert_eq!(scene.lit, HashSet::from([0, 1]));
        assert!(!scene.lit.contains(&2));
        assert!(scene.wires.iter().all(|w| w.active));
        state.toggle_domain("login");
        assert!(!state.domain_highlighted("login"));
        assert!(layout(&g, &state, false).lit.is_empty());
    }
}
