use super::*;
use crate::api::types::{BusinessDomain, Workbench};

#[derive(Default)]
pub(super) struct Browser {
    pub active: Option<String>,
    pub outside: bool,
    pub extra: HashSet<String>,
}

impl Browser {
    pub fn sync(&mut self, g: Option<&Workbench>) {
        if let Some(g) = g {
            if self
                .active
                .as_ref()
                .is_some_and(|id| !g.business_domains.iter().any(|d| &d.id == id))
            {
                self.active = None;
            }
        }
    }

    pub fn selected<'a>(&self, g: &'a Workbench) -> Option<&'a BusinessDomain> {
        g.business_domains
            .iter()
            .find(|d| Some(&d.id) == self.active.as_ref())
    }

    pub fn project(&self, g: &Workbench) -> Option<Workbench> {
        let domain = self.selected(g)?;
        let mut ids = HashSet::new();
        let mut members = HashSet::new();
        for member in &domain.members {
            if let Some(m) = g
                .modules
                .iter()
                .find(|m| m.id == member.module_id && m.project_id == member.project_id)
            {
                members.insert((&m.project_id, &m.id));
                ids.extend(
                    m.features
                        .iter()
                        .filter(|f| {
                            member.scope == "all"
                                || member.chain_ids.contains(&f.id)
                                || self.extra.contains(&m.id)
                        })
                        .map(|f| &f.id),
                );
            }
        }
        let mut visible = ids.clone();
        let edges = g
            .edges
            .iter()
            .filter(|e| {
                let (a, b) = (ids.contains(&e.from), ids.contains(&e.to));
                if self.outside && (a || b) {
                    visible.extend([&e.from, &e.to]);
                    true
                } else {
                    a && b
                }
            })
            .cloned()
            .collect();
        let modules: Vec<_> = g
            .modules
            .iter()
            .filter_map(|m| {
                if !members.contains(&(&m.project_id, &m.id))
                    && !m.features.iter().any(|f| visible.contains(&f.id))
                {
                    return None;
                }
                let mut m = m.clone();
                m.features.retain(|f| visible.contains(&f.id));
                (members.contains(&(&m.project_id, &m.id)) || !m.features.is_empty()).then_some(m)
            })
            .collect();
        let active_projects: HashSet<&str> =
            modules.iter().map(|m| m.project_id.as_str()).collect();
        let projects = g
            .projects
            .iter()
            .filter(|p| active_projects.contains(p.id.as_str()))
            .cloned()
            .collect();
        Some(Workbench {
            projects,
            modules,
            edges,
            ..Default::default()
        })
    }
}

impl CodialApp {
    pub(super) fn enter_workbench_domain(&mut self, id: Option<String>) {
        let owner = id
            .as_ref()
            .and_then(|did| {
                self.facts
                    .workbench
                    .as_ref()?
                    .workbenches
                    .iter()
                    .find(|b| b.domain_ids.contains(did))
                    .map(|b| b.id.clone())
            })
            .or_else(|| self.boards.active.clone());
        if let Some(board) = owner {
            self.open_board(&board, id);
        }
    }

    pub(super) fn enter_domain(&mut self, id: Option<String>, tab: u64) {
        let changed = self.domains.active != id;
        if changed {
            self.domains.active = id;
            self.domains.extra.clear();
            self.domains.outside = false;
            self.board = Default::default();
            self.board.mode = self.canvas_prefs.canvas_mode;
            self.canvas_viewports.remove(&tab);
        }
        self.sync_selection();
    }
}

#[test]
fn filtering_keeps_lanes_and_one_hop_without_mutating_members() {
    let g: Workbench = serde_json::from_value(serde_json::json!({
        "projects":[{"id":"web","name":"Web"},{"id":"api","name":"Backend"},{"id":"admin","name":"Admin"}],
        "modules":[
            {"id":"a","projectId":"admin","name":"Unrelated","entries":0,"exits":0,"features":[]},
            {"id":"a","projectId":"web","name":"Page","entries":1,"exits":1,"features":[{"id":"open","name":"Open"}]},
            {"id":"b","projectId":"api","name":"User","entries":1,"exits":1,"features":[{"id":"get","name":"Get"},{"id":"edit","name":"Edit"}]},
            {"id":"c","projectId":"api","name":"Order","entries":0,"exits":0,"features":[{"id":"list","name":"List"}]}
        ],
        "edges":[
            {"from":"open","to":"get","label":"http","candidate":false},
            {"from":"get","to":"list","label":"call","candidate":false},
            {"from":"list","to":"edit","label":"call","candidate":false}
        ],
        "businessDomains":[{"id":"identity","members":[{"projectId":"web","moduleId":"a","scope":"all"},{"projectId":"api","moduleId":"b","scope":"selected","chainIds":["get"]}]}]
    }))
    .unwrap();
    let mut b = Browser {
        active: Some("identity".into()),
        ..Default::default()
    };
    let domain = b.project(&g).unwrap();
    assert_eq!(
        (
            domain.projects.len(),
            domain.modules.len(),
            domain.edges.len()
        ),
        (2, 2, 1)
    );
    assert!(domain.projects.iter().all(|p| p.id != "admin"));
    assert_eq!(domain.modules[1].features.len(), 1);
    b.outside = true;
    let deps = b.project(&g).unwrap();
    assert_eq!((deps.modules.len(), deps.edges.len()), (3, 2));
    assert_eq!(deps.modules[1].features.len(), 1);
    b.extra.insert("b".into());
    assert_eq!(b.project(&g).unwrap().modules[1].features.len(), 2);
    assert_eq!(g.business_domains[0].members[1].chain_ids, ["get"]);
    b.active = None;
    assert!(b.project(&g).is_none());
}
