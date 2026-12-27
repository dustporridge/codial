#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabKind {
    Workbench,
    Canvas {
        /// Optional node id centered in this canvas tab.
        center_id: Option<String>,
        title: String,
    },
    Code {
        project_id: String,
        rel_path: String,
        title: String,
        preview: bool,
    },
    Agent,
    AgentSettings,
    AgentSessions,
}

impl TabKind {
    pub fn label(&self) -> String {
        match self {
            TabKind::Workbench => crate::tr!("tab-workbench"),
            TabKind::Canvas { title, .. } => title.clone(),
            TabKind::Code { title, .. } => title.clone(),
            TabKind::Agent => crate::tr!("tab-agent"),
            TabKind::AgentSessions => crate::tr!("tab-agent-sessions"),
            TabKind::AgentSettings => crate::tr!("tab-agent-settings"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PaneTab {
    pub id: u64,
    pub kind: TabKind,
}

#[derive(Debug, Clone)]
pub struct PaneGroup {
    pub id: u64,
    pub tabs: Vec<PaneTab>,
    pub active_tab: usize,
}

impl PaneGroup {
    pub fn active(&self) -> Option<&PaneTab> {
        self.tabs.get(self.active_tab)
    }

    pub fn active_mut(&mut self) -> Option<&mut PaneTab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// Primary canvas tabs (Workbench + the first project/module Canvas in the same pane)
    /// stay pinned at the front and cannot be closed.
    pub fn is_tab_pinned(&self, idx: usize) -> bool {
        let Some(tab) = self.tabs.get(idx) else {
            return false;
        };
        match tab.kind {
            TabKind::Workbench => true,
            TabKind::Canvas { .. } => {
                let has_workbench = self.tabs.iter().any(|t| t.kind == TabKind::Workbench);
                has_workbench
                    && self
                        .tabs
                        .iter()
                        .position(|t| matches!(t.kind, TabKind::Canvas { .. }))
                        == Some(idx)
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum PaneNode {
    Leaf(PaneGroup),
    Split {
        axis: SplitAxis,
        /// Fraction of space given to `first` (0.2..=0.8).
        ratio: f32,
        first: Box<PaneNode>,
        second: Box<PaneNode>,
    },
}

#[derive(Debug, Clone)]
pub struct PaneLayout {
    pub root: PaneNode,
    pub active_pane_id: u64,
    next_id: u64,
}

impl PaneLayout {
    /// Default Codial workbench layout:
    /// Center (72%): Workspace canvas (+ contextual right sub-pane for Inspector / UI Design)
    /// Right (28%): Dedicated Agent pane (Agent Chat + Sessions + Agent Settings).
    pub fn default_workbench() -> Self {
        let mut next_id = 1u64;
        let mut alloc = || {
            let id = next_id;
            next_id += 1;
            id
        };

        let canvas_pane_id = alloc();
        let canvas_tab_id = alloc();
        let right_pane_id = alloc();

        let root = PaneNode::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.72,
            first: Box::new(PaneNode::Leaf(PaneGroup {
                id: canvas_pane_id,
                tabs: vec![PaneTab {
                    id: canvas_tab_id,
                    kind: TabKind::Workbench,
                }],
                active_tab: 0,
            })),
            second: Box::new(PaneNode::Leaf(PaneGroup {
                id: right_pane_id,
                tabs: vec![
                    PaneTab {
                        id: alloc(),
                        kind: TabKind::Agent,
                    },
                    PaneTab {
                        id: alloc(),
                        kind: TabKind::AgentSessions,
                    },
                    PaneTab {
                        id: alloc(),
                        kind: TabKind::AgentSettings,
                    },
                ],
                active_tab: 0,
            })),
        };

        Self {
            root,
            active_pane_id: canvas_pane_id,
            next_id,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn select_tab(&mut self, pane_id: u64, tab_index: usize) {
        self.active_pane_id = pane_id;
        if let Some(group) = find_pane_mut(&mut self.root, pane_id) {
            if tab_index < group.tabs.len() {
                group.active_tab = tab_index;
            }
        }
    }

    pub fn add_tab(&mut self, pane_id: u64, kind: TabKind) {
        let tab_id = self.alloc_id();
        if let Some(group) = find_pane_mut(&mut self.root, pane_id) {
            group.tabs.push(PaneTab { id: tab_id, kind });
            group.active_tab = group.tabs.len() - 1;
            self.active_pane_id = pane_id;
        }
    }

    pub fn split_pane(&mut self, pane_id: u64, axis: SplitAxis, new_tab: TabKind) {
        let new_pane_id = self.alloc_id();
        let new_tab_id = self.alloc_id();
        let new_leaf = PaneNode::Leaf(PaneGroup {
            id: new_pane_id,
            tabs: vec![PaneTab {
                id: new_tab_id,
                kind: new_tab,
            }],
            active_tab: 0,
        });
        if split_node(&mut self.root, pane_id, axis, new_leaf) {
            self.active_pane_id = new_pane_id;
        }
    }

    /// Splits the currently active tab out of `pane_id` into a new sibling pane along `axis`.
    /// When `pane_id` has multiple tabs, the active tab is moved into the new pane and all other
    /// tabs stay in the original pane. When `pane_id` has only one tab, it is duplicated so the
    /// original pane is never left empty.
    pub fn split_active_tab(&mut self, pane_id: u64, axis: SplitAxis) {
        let extracted = {
            let Some(group) = find_pane_mut(&mut self.root, pane_id) else {
                return;
            };
            if group.tabs.is_empty() {
                return;
            }
            if group.tabs.len() > 1 {
                let idx = group.active_tab.min(group.tabs.len() - 1);
                let tab = group.tabs.remove(idx);
                if group.active_tab >= group.tabs.len() {
                    group.active_tab = group.tabs.len() - 1;
                }
                Ok(tab)
            } else {
                Err(group.tabs[0].kind.clone())
            }
        };

        let moved_tab = match extracted {
            Ok(tab) => tab,
            Err(kind) => PaneTab {
                id: self.alloc_id(),
                kind,
            },
        };
        let new_pane_id = self.alloc_id();
        let new_leaf = PaneNode::Leaf(PaneGroup {
            id: new_pane_id,
            tabs: vec![moved_tab],
            active_tab: 0,
        });
        if split_node(&mut self.root, pane_id, axis, new_leaf) {
            self.active_pane_id = new_pane_id;
        }
    }

    pub fn close_tab(&mut self, pane_id: u64, tab_index: usize) {
        let total_tabs = count_tabs(&self.root);
        if total_tabs <= 1 {
            return; // Keep at least one tab open
        }
        let mut remove_pane = false;
        if let Some(group) = find_pane_mut(&mut self.root, pane_id) {
            if tab_index < group.tabs.len() {
                if group.is_tab_pinned(tab_index) {
                    return;
                }
                group.tabs.remove(tab_index);
                if group.tabs.is_empty() {
                    remove_pane = true;
                } else if group.active_tab >= group.tabs.len() {
                    group.active_tab = group.tabs.len() - 1;
                }
            }
        }
        if remove_pane {
            if let Some(next_root) = remove_empty_pane(self.root.clone(), pane_id) {
                self.root = next_root;
            }
            if let Some(first_id) = first_pane_id(&self.root) {
                self.active_pane_id = first_id;
            }
        }
    }

    /// Updates the currently focused canvas tab (or first available canvas tab) to show `center_id`.
    pub fn focus_canvas_center(&mut self, center_id: String, title: String) -> Option<u64> {
        // 1. Prefer active pane if its active tab is a Canvas
        if let Some(group) = find_pane_mut(&mut self.root, self.active_pane_id) {
            if let Some(tab) = group.active_mut() {
                if let TabKind::Canvas {
                    center_id: ref mut cid,
                    title: ref mut t,
                } = tab.kind
                {
                    *cid = Some(center_id);
                    *t = title;
                    return Some(tab.id);
                }
            }
        }
        // 2. Otherwise update the first canvas tab in the layout
        if let Some(id) = update_first_canvas_tab(&mut self.root, center_id.clone(), title.clone())
        {
            return Some(id);
        }
        let kind = TabKind::Canvas { center_id: Some(center_id), title };
        // Keep primary Canvas right after Workbench (before any Code tabs).
        if let Some((pane, wb_idx)) = locate_canvas_tab(&self.root, true) {
            let tab_id = self.alloc_id();
            if let Some(group) = find_pane_mut(&mut self.root, pane) {
                let insert_at = (wb_idx + 1).min(group.tabs.len());
                group.tabs.insert(insert_at, PaneTab { id: tab_id, kind });
                group.active_tab = insert_at;
                self.active_pane_id = pane;
                return Some(tab_id);
            }
        } else {
            self.split_pane(self.active_pane_id, SplitAxis::Horizontal, kind);
        }
        find_pane_mut(&mut self.root, self.active_pane_id)?
            .active()
            .map(|t| t.id)
    }

    pub fn workbench_active(&self) -> bool {
        find_pane(&self.root, self.active_pane_id)
            .and_then(PaneGroup::active)
            .is_some_and(|t| t.kind == TabKind::Workbench)
    }

    pub fn show_workbench(&mut self) {
        if let Some((p, i)) = locate_canvas_tab(&self.root, true) {
            self.select_tab(p, i)
        } else if let Some((p, _)) = locate_canvas_tab(&self.root, false) {
            self.add_tab(p, TabKind::Workbench)
        } else {
            self.split_pane(
                self.active_pane_id,
                SplitAxis::Horizontal,
                TabKind::Workbench,
            )
        }
    }

    pub fn open_code_tab(
        &mut self,
        project_id: String,
        rel_path: String,
        title: String,
        pin: bool,
    ) -> Option<u64> {
        fn find_existing(
            n: &mut PaneNode,
            project_id: &str,
            rel_path: &str,
            pin: bool,
        ) -> Option<(u64, usize, u64)> {
            match n {
                PaneNode::Split { first, second, .. } => {
                    find_existing(first, project_id, rel_path, pin)
                        .or_else(|| find_existing(second, project_id, rel_path, pin))
                }
                PaneNode::Leaf(g) => g.tabs.iter_mut().enumerate().find_map(|(i, t)| match &mut t.kind {
                    TabKind::Code {
                        project_id: pid,
                        rel_path: rp,
                        preview,
                        ..
                    } if pid == project_id && rp == rel_path => {
                        if pin {
                            *preview = false;
                        }
                        Some((g.id, i, t.id))
                    }
                    _ => None,
                }),
            }
        }
        if let Some((pane_id, idx, tab_id)) =
            find_existing(&mut self.root, &project_id, &rel_path, pin)
        {
            self.select_tab(pane_id, idx);
            return Some(tab_id);
        }
        let target_pane = locate_canvas_tab(&self.root, true)
            .or_else(|| locate_canvas_tab(&self.root, false))
            .map(|(p, _)| p)
            .unwrap_or(self.active_pane_id);
        if !pin
            && let Some(group) = find_pane_mut(&mut self.root, target_pane)
            && let Some((idx, tab)) = group.tabs.iter_mut().enumerate().find(|(_, t)| {
                matches!(t.kind, TabKind::Code { preview: true, .. })
            })
        {
            tab.kind = TabKind::Code {
                project_id,
                rel_path,
                title,
                preview: true,
            };
            let tab_id = tab.id;
            group.active_tab = idx;
            self.active_pane_id = target_pane;
            return Some(tab_id);
        }
        let kind = TabKind::Code {
            project_id,
            rel_path,
            title,
            preview: !pin,
        };
        self.add_tab(target_pane, kind);
        find_pane(&self.root, target_pane)
            .and_then(PaneGroup::active)
            .map(|t| t.id)
    }

    pub fn pin_code_tab(&mut self, pane_id: u64, tab_index: usize) {
        if let Some(group) = find_pane_mut(&mut self.root, pane_id)
            && let Some(tab) = group.tabs.get_mut(tab_index)
            && let TabKind::Code { preview, .. } = &mut tab.kind
        {
            *preview = false;
        }
    }
    pub fn sessions_visible(&self) -> bool {
        fn visible(n: &PaneNode) -> bool {
            match n {
                PaneNode::Split { first, second, .. } => visible(first) || visible(second),
                PaneNode::Leaf(g) => g.active().is_some_and(|t| t.kind == TabKind::AgentSessions),
            }
        }
        visible(&self.root)
    }
    pub fn show_sessions(&mut self) {
        self.show_panel(TabKind::AgentSessions);
    }
    pub fn show_settings(&mut self) {
        self.show_panel(TabKind::AgentSettings);
    }
    pub fn show_agent(&mut self) {
        self.show_panel(TabKind::Agent);
    }
    fn show_panel(&mut self, kind: TabKind) {
        fn show(n: &mut PaneNode, kind: &TabKind) -> bool {
            match n {
                PaneNode::Split { first, second, .. } => show(first, kind) || show(second, kind),
                PaneNode::Leaf(g) => {
                    if let Some(index) = g.tabs.iter().position(|t| &t.kind == kind) {
                        g.active_tab = index;
                        true
                    } else {
                        false
                    }
                }
            }
        }
        if !show(&mut self.root, &kind) {
            fn sidebar(n: &PaneNode) -> Option<u64> {
                match n {
                    PaneNode::Split { first, second, .. } => {
                        sidebar(second).or_else(|| sidebar(first))
                    }
                    PaneNode::Leaf(g) => g
                        .tabs
                        .iter()
                        .any(|t| {
                            !matches!(
                                t.kind,
                                TabKind::Canvas { .. }
                                    | TabKind::Workbench
                                    | TabKind::Code { .. }
                            )
                        })
                        .then_some(g.id),
                }
            }
            if let Some(id) = sidebar(&self.root) {
                self.add_tab(id, kind);
            } else {
                self.split_pane(self.active_pane_id, SplitAxis::Horizontal, kind);
            }
        }
    }

    pub fn canvas_centers(&self) -> Vec<String> {
        fn walk(n: &PaneNode, ids: &mut Vec<String>) {
            match n {
                PaneNode::Split { first, second, .. } => {
                    walk(first, ids);
                    walk(second, ids);
                }
                PaneNode::Leaf(g) => {
                    for t in &g.tabs {
                        if let TabKind::Canvas {
                            center_id: Some(id),
                            ..
                        } = &t.kind
                        {
                            ids.push(id.clone());
                        }
                    }
                }
            }
        }
        let mut ids = Vec::new();
        walk(&self.root, &mut ids);
        ids
    }

    pub fn active_canvas(&mut self) -> Option<(u64, Option<&str>)> {
        let t = find_pane_mut(&mut self.root, self.active_pane_id)?.active()?;
        if t.kind == TabKind::Workbench {
            return Some((t.id, None));
        }
        if let TabKind::Canvas { center_id, .. } = &t.kind {
            Some((t.id, center_id.as_deref()))
        } else {
            None
        }
    }
    pub fn active_canvas_center(&self) -> Option<&str> {
        if self.workbench_active() {
            return None;
        }
        if let Some(group) = find_pane(&self.root, self.active_pane_id) {
            if let Some(PaneTab {
                kind: TabKind::Canvas { center_id, .. },
                ..
            }) = group.active()
            {
                return center_id.as_deref();
            }
        }
        find_first_canvas_center(&self.root)
    }
}

fn locate_canvas_tab(node: &PaneNode, board: bool) -> Option<(u64, usize)> {
    match node {
        PaneNode::Split { first, second, .. } => {
            locate_canvas_tab(first, board).or_else(|| locate_canvas_tab(second, board))
        }
        PaneNode::Leaf(g) => g
            .tabs
            .iter()
            .position(|t| {
                if board {
                    t.kind == TabKind::Workbench
                } else {
                    matches!(t.kind, TabKind::Canvas { .. })
                }
            })
            .map(|i| (g.id, i)),
    }
}

fn find_pane(node: &PaneNode, pane_id: u64) -> Option<&PaneGroup> {
    match node {
        PaneNode::Leaf(g) if g.id == pane_id => Some(g),
        PaneNode::Leaf(_) => None,
        PaneNode::Split { first, second, .. } => {
            find_pane(first, pane_id).or_else(|| find_pane(second, pane_id))
        }
    }
}

fn find_pane_mut(node: &mut PaneNode, pane_id: u64) -> Option<&mut PaneGroup> {
    match node {
        PaneNode::Leaf(g) if g.id == pane_id => Some(g),
        PaneNode::Leaf(_) => None,
        PaneNode::Split { first, second, .. } => {
            find_pane_mut(first, pane_id).or_else(|| find_pane_mut(second, pane_id))
        }
    }
}

fn split_node(node: &mut PaneNode, pane_id: u64, axis: SplitAxis, new_leaf: PaneNode) -> bool {
    match node {
        PaneNode::Leaf(g) if g.id == pane_id => {
            let existing = PaneNode::Leaf(g.clone());
            *node = PaneNode::Split {
                axis,
                ratio: 0.5,
                first: Box::new(existing),
                second: Box::new(new_leaf),
            };
            true
        }
        PaneNode::Leaf(_) => false,
        PaneNode::Split { first, second, .. } => {
            split_node(first, pane_id, axis, new_leaf.clone())
                || split_node(second, pane_id, axis, new_leaf)
        }
    }
}

fn count_tabs(node: &PaneNode) -> usize {
    match node {
        PaneNode::Leaf(g) => g.tabs.len(),
        PaneNode::Split { first, second, .. } => count_tabs(first) + count_tabs(second),
    }
}

fn remove_empty_pane(node: PaneNode, target_pane_id: u64) -> Option<PaneNode> {
    match node {
        PaneNode::Leaf(g) => {
            if g.id == target_pane_id && g.tabs.is_empty() {
                None
            } else {
                Some(PaneNode::Leaf(g))
            }
        }
        PaneNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let left = remove_empty_pane(*first, target_pane_id);
            let right = remove_empty_pane(*second, target_pane_id);
            match (left, right) {
                (Some(l), Some(r)) => Some(PaneNode::Split {
                    axis,
                    ratio,
                    first: Box::new(l),
                    second: Box::new(r),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

fn first_pane_id(node: &PaneNode) -> Option<u64> {
    match node {
        PaneNode::Leaf(g) => Some(g.id),
        PaneNode::Split { first, second, .. } => {
            first_pane_id(first).or_else(|| first_pane_id(second))
        }
    }
}

fn update_first_canvas_tab(node: &mut PaneNode, center_id: String, title: String) -> Option<u64> {
    match node {
        PaneNode::Leaf(g) => {
            if matches!(g.active().map(|t| &t.kind), Some(TabKind::Canvas { .. })) {
                let t = g.active_mut()?;
                t.kind = TabKind::Canvas {
                    center_id: Some(center_id),
                    title,
                };
                return Some(t.id);
            }
            for (idx, tab) in g.tabs.iter_mut().enumerate() {
                if let TabKind::Canvas {
                    center_id: ref mut cid,
                    title: ref mut t,
                } = tab.kind
                {
                    g.active_tab = idx;
                    *cid = Some(center_id);
                    *t = title;
                    return Some(tab.id);
                }
            }
            None
        }
        PaneNode::Split { first, second, .. } => {
            update_first_canvas_tab(first, center_id.clone(), title.clone())
                .or_else(|| update_first_canvas_tab(second, center_id, title))
        }
    }
}

fn find_first_canvas_center(node: &PaneNode) -> Option<&str> {
    match node {
        PaneNode::Leaf(g) => g
            .active()
            .into_iter()
            .chain(&g.tabs)
            .find_map(|t| match &t.kind {
                TabKind::Canvas { center_id, .. } => center_id.as_deref(),
                _ => None,
            }),
        PaneNode::Split { first, second, .. } => {
            find_first_canvas_center(first).or_else(|| find_first_canvas_center(second))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_close_pane_preserves_tree_integrity() {
        let mut layout = PaneLayout::default_workbench();
        let initial_active = layout.active_pane_id;
        let original_tabs = count_tabs(&layout.root);
        let PaneNode::Split { second, .. } = &layout.root else {
            panic!("expected sidebar")
        };
        let PaneNode::Leaf(sidebar) = second.as_ref() else {
            panic!("expected tabs")
        };
        let tabs = sidebar.tabs.iter().map(|t| &t.kind).collect::<Vec<_>>();
        assert_eq!(tabs, [&TabKind::Agent, &TabKind::AgentSessions, &TabKind::AgentSettings]);
        layout.split_pane(
            initial_active,
            SplitAxis::Vertical,
            TabKind::Canvas {
                center_id: None,
                title: "画布 2".into(),
            },
        );
        let new_pane = layout.active_pane_id;
        assert_ne!(new_pane, initial_active);

        layout.close_tab(new_pane, 0);
        // After closing the only tab in the split pane, tree collapses cleanly.
        assert_eq!(count_tabs(&layout.root), original_tabs);
    }
}

#[test]
fn tree_opens_target_in_visible_canvas_and_recovers_closed_tabs() {
    let mut layout = PaneLayout::default_workbench();
    let left = layout.active_pane_id;
    layout.focus_canvas_center("one".into(), "one".into());
    layout.add_tab(
        left,
        TabKind::Canvas {
            center_id: Some("two".into()),
            title: "two".into(),
        },
    );
    layout.select_tab(3, 0);
    assert_eq!(layout.active_canvas_center(), Some("two"));
    layout.focus_canvas_center("three".into(), "three".into());
    assert_eq!(layout.canvas_centers(), ["one", "three"]);
    layout.close_tab(left, 2);
    layout.close_tab(left, 1);
    layout.close_tab(left, 0);
    assert!(
        layout
            .focus_canvas_center("four".into(), "four".into())
            .is_some()
    );
    assert_eq!(layout.active_canvas_center(), Some("four"));
}

#[test]
fn workbench_is_reused_and_can_return_from_module() {
    let mut layout = PaneLayout::default_workbench();
    assert!(layout.workbench_active());
    let initial = count_tabs(&layout.root);
    layout.show_workbench();
    assert_eq!(count_tabs(&layout.root), initial);
    layout.focus_canvas_center("module:a".into(), "认证".into());
    let count = count_tabs(&layout.root);
    assert_eq!(count, initial + 1);
    assert_eq!(layout.active_canvas_center(), Some("module:a"));
    assert!(!layout.workbench_active());
    layout.show_workbench();
    assert!(layout.workbench_active());
    assert_eq!(layout.active_canvas_center(), None);
    layout.focus_canvas_center("project:a".into(), "工程".into());
    layout.show_workbench();
    assert_eq!(count_tabs(&layout.root), count);
}

#[test]
fn agent_and_settings_switch_cleanly_in_right_pane() {
    let mut layout = PaneLayout::default_workbench();
    let count = count_tabs(&layout.root);
    layout.show_settings();
    layout.show_sessions();
    assert!(layout.sessions_visible());
    layout.show_agent();
    assert!(!layout.sessions_visible());
    assert_eq!(count_tabs(&layout.root), count);
    layout.split_pane(layout.active_pane_id, SplitAxis::Horizontal, TabKind::Agent);
    assert_eq!(count_tabs(&layout.root), count + 1);
}

#[test]
fn split_active_tab_moves_active_tab_and_keeps_siblings() {
    let mut layout = PaneLayout::default_workbench();
    let right_pane_id = match &layout.root {
        PaneNode::Split { second, .. } => first_pane_id(second).unwrap(),
        _ => unreachable!(),
    };
    // Default right pane has Agent (0), AgentSessions (1), AgentSettings (2)
    layout.select_tab(right_pane_id, 0); // Activate Agent
    let agent_tab_id = find_pane(&layout.root, right_pane_id)
        .unwrap()
        .active()
        .unwrap()
        .id;
    layout.split_active_tab(right_pane_id, SplitAxis::Horizontal);

    // Original pane keeps AgentSessions and AgentSettings
    let orig = find_pane(&layout.root, right_pane_id).unwrap();
    assert_eq!(orig.tabs.len(), 2);
    assert!(orig.tabs.iter().all(|t| t.kind != TabKind::Agent));

    // New active pane holds the exact moved Agent tab
    let moved = find_pane(&layout.root, layout.active_pane_id).unwrap();
    assert_eq!(moved.tabs.len(), 1);
    assert_eq!(moved.tabs[0].id, agent_tab_id);
    assert_eq!(moved.tabs[0].kind, TabKind::Agent);

    // Splitting a single-tab pane duplicates it without emptying the original
    let single_pane_id = layout.active_pane_id;
    layout.split_active_tab(single_pane_id, SplitAxis::Vertical);
    assert_eq!(find_pane(&layout.root, single_pane_id).unwrap().tabs.len(), 1);
    assert_eq!(
        find_pane(&layout.root, layout.active_pane_id)
            .unwrap()
            .tabs
            .len(),
        1
    );
}
