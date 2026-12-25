use codial_classifier::{
    planning::{projection::derive_all, ProjectDescriptor, WorkbenchInput},
    query::items,
};
use codial_shared::ProjectId;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[test]
fn removal_marks_affected_domains_dirty() {
    use codial_classifier::planning::domains::prune_projects;
    let mut extra = BTreeMap::from([(
        "businessDomains".into(),
        json!([{"id":"catalog","members":[{"projectId":"a","moduleId":"a1"},{"projectId":"b","moduleId":"b1"}]}]),
    )]);
    assert!(prune_projects(&mut extra, &["b"].into_iter().collect()));
    let domain = &extra["businessDomains"][0];
    assert_eq!(domain["dirty"], true);
    assert_eq!(domain["members"][0]["projectId"], "b");
    assert_eq!(domain["members"].as_array().unwrap().len(), 1);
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
            codial_classifier::scan::project(p.id.as_str(), &root.join(p.id.as_str()), &[])
                .unwrap();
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
        "new codial-classifier::planning diverged from M1 baseline"
    );
}
