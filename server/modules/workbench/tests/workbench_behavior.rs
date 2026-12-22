use codial_analysis::query::items;
use codial_foundation::{sqlite::in_tx, sqlite::open_rw, CodialError, ProjectId};
use codial_workbench::{
    projection::derive_all, BusinessDomain, BusinessModule, DomainMember, ModuleFeatureRef,
    ProjectDescriptor, WorkbenchInput, WorkbenchService,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf};

#[test]
fn locked_modules_survive_auto_writes_and_project_removal_marks_domains_dirty() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(".codial").join("state.sqlite3");
    let svc = WorkbenchService::new(&db, false).unwrap();

    let rev0 = svc.revision().unwrap();
    let locked_mod = BusinessModule {
        id: "mod-order".into(),
        project_id: ProjectId::new("backend"),
        name: "Order".into(),
        summary: "Order lifecycle".into(),
        rationale: "human confirmed".into(),
        locked: true,
        chain_ids: vec![ModuleFeatureRef {
            chain_id: "fc:backend:OrderService#create".into(),
            name: "Create Order".into(),
            group: None,
        }],
        evidence: vec![],
    };
    let rev1 = svc.save_module(&locked_mod, rev0, true).unwrap();

    // Non-human attempt to overwrite locked module must fail
    let mut overwrite = locked_mod.clone();
    overwrite.name = "AutoGuess".into();
    assert!(matches!(
        svc.save_module(&overwrite, rev1, false),
        Err(CodialError::Conflict(_))
    ));

    // Create a cross-project business domain referencing backend + frontend
    let domain = BusinessDomain {
        id: "dom-checkout".into(),
        name: "Checkout".into(),
        summary: "End-to-end checkout".into(),
        rationale: "linked by HTTP".into(),
        members: vec![
            DomainMember {
                project_id: "backend".into(),
                module_id: "mod-order".into(),
                scope: "project".into(),
                role: "core".into(),
                chain_ids: vec![],
                invalid: false,
            },
            DomainMember {
                project_id: "frontend".into(),
                module_id: "mod-cart".into(),
                scope: "project".into(),
                role: "core".into(),
                chain_ids: vec![],
                invalid: false,
            },
        ],
        evidence: vec![],
        dirty: false,
    };
    let _rev2 = svc.save_domain(&domain, rev1).unwrap();

    // Purge backend project in transaction: removes backend module, marks domain dirty + member invalid
    let mut conn = open_rw(&db).unwrap();
    in_tx(&mut conn, |tx| {
        svc.purge_project_tx(tx, &ProjectId::new("backend"))
    })
    .unwrap();

    assert!(svc.list_modules().unwrap().is_empty());
    let domains = svc.list_domains().unwrap();
    assert_eq!(domains.len(), 1);
    assert!(domains[0].dirty);
    assert!(domains[0].members[0].invalid);
    assert!(!domains[0].members[1].invalid);
}

#[test]
#[ignore = "requires CODIAL_REFERENCE_ROOT and CODIAL_BASELINE_DIR"]
fn four_projects_workbench_matches_m1_baseline() {
    let root = PathBuf::from(std::env::var("CODIAL_REFERENCE_ROOT").unwrap());
    let baseline = PathBuf::from(std::env::var("CODIAL_BASELINE_DIR").unwrap());
    let projects = ["backend", "frontend", "quantor", "collector"];
    let input = WorkbenchInput {
        projects: projects
            .iter()
            .map(|name| ProjectDescriptor {
                id: ProjectId::new(*name),
                name: (*name).to_owned(),
                services: vec![],
            })
            .collect(),
        service_bindings: vec![],
    };

    let mut data = json!({"units":[],"entries":[],"chains":[],"methodEdges":[],"links":[]});
    for p in &input.projects {
        let result =
            codial_engine::scan::project(p.id.as_str(), &root.join(p.id.as_str()), &[]).unwrap();
        for (k, rows) in [
            ("units", json!(result.units)),
            ("chains", json!(result.chains)),
            ("entries", json!(result.entries)),
            ("links", json!(result.links)),
            ("methodEdges", json!(result.method_edges)),
        ] {
            if let Value::Array(values) = rows {
                data[k].as_array_mut().unwrap().extend(values);
            }
        }
    }

    let board = derive_all(&mut data, &input, None);
    let board_json = serde_json::to_value(&board).unwrap();

    let owners: BTreeMap<String, String> = items(&board_json, "modules")
        .iter()
        .filter_map(|m| {
            Some((
                m["id"].as_str()?.to_string(),
                m["projectId"].as_str()?.to_string(),
            ))
        })
        .collect();

    let mut edge_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut edges: Vec<String> = Vec::new();
    for edge in items(&board_json, "edges") {
        let src_mod = edge["sourceModuleId"].as_str().unwrap_or_default();
        let dst_mod = edge["targetModuleId"].as_str().unwrap_or_default();
        let src_proj = owners.get(src_mod).map(String::as_str).unwrap_or("?");
        let dst_proj = owners.get(dst_mod).map(String::as_str).unwrap_or("?");
        let kind = edge["kind"].as_str().unwrap_or_default();
        let candidate = edge["candidate"].as_bool().unwrap_or(false);
        let key = format!("{kind}:{src_proj}->{dst_proj}:candidate={candidate}");
        *edge_counts.entry(key).or_default() += 1;
        edges.push(format!(
            "{kind}|{src_proj}|{src_mod}|{dst_proj}|{dst_mod}|candidate={candidate}|op={}",
            edge["operation"].as_str().unwrap_or_default()
        ));
    }
    edges.sort();

    let mut boundary_counts: BTreeMap<String, usize> = BTreeMap::new();
    for p in items(&data["boundaries"], "points") {
        let key = format!(
            "{}|{}|{}|{}|linked={}|{}",
            p["kind"].as_str().unwrap_or_default(),
            p["projectId"].as_str().unwrap_or_default(),
            p["status"].as_str().unwrap_or_default(),
            p["reason"].as_str().unwrap_or_default(),
            p["linkedToFeature"].as_bool().unwrap_or(false),
            p["linkReason"].as_str().unwrap_or_default()
        );
        *boundary_counts.entry(key).or_default() += 1;
    }

    let current = json!({
        "edgeCounts": edge_counts,
        "boundaryCounts": boundary_counts,
        "edges": edges,
    });
    let expected: Value =
        serde_json::from_slice(&std::fs::read(baseline.join("workbench.json")).unwrap()).unwrap();
    assert_eq!(
        expected, current,
        "new codial-workbench diverged from M1 baseline"
    );
}
