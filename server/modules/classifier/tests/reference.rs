//! Optional acceptance test. No workspace database or agent state is loaded.
use anyhow::{Context, Result};
use codial_classifier::model::Analysis;
use codial_classifier::{http_key, scan};
use std::path::PathBuf;

fn edge(a: &Analysis, from: &str, to: &str) {
    assert!(
        a.method_edges
            .iter()
            .any(|e| e.from.ends_with(from) && e.to.ends_with(to)),
        "missing {from} -> {to}"
    );
}

#[test]
#[ignore = "set CODIAL_REFERENCE_ROOT to a reference checkout with frontend, backend and quantor"]
fn cancel_materialization() -> Result<()> {
    let root = PathBuf::from(
        std::env::var_os("CODIAL_REFERENCE_ROOT").context("missing CODIAL_REFERENCE_ROOT")?,
    );
    let key = http_key("POST", "/api/quant/refs/tasks/{id}/cancel");
    for project in ["frontend", "backend", "quantor"] {
        let a = scan::project(project, &root.join(project), &[])?;
        let mut roles = std::collections::BTreeMap::new();
        for u in &a.units {
            *roles.entry(format!("{:?}", u.role)).or_insert(0usize) += 1;
        }
        eprintln!("{project} {roles:?} issues={}", a.parse_issues.len());
        let chain = a
            .chains
            .iter()
            .find(|c| {
                if project == "frontend" {
                    c.path == "/home/quant/materialization"
                } else {
                    http_key(&c.method, &c.path) == key
                }
            })
            .context(format!("missing trigger {project}"))?;
        let exits: Vec<_> = a
            .units
            .iter()
            .flat_map(|u| &u.exit_points)
            .filter(|p| chain.exit_point_ids.contains(&p.id))
            .collect();
        eprintln!(
            "{} {:?}",
            chain.path,
            exits
                .iter()
                .map(|p| (&p.operation, &p.target))
                .collect::<Vec<_>>()
        );
        if project != "quantor" {
            assert!(
                exits.iter().any(|p| p
                    .target
                    .as_deref()
                    .is_some_and(|path| http_key(&p.operation, path) == key)),
                "{project} missing cancel request"
            );
        }
        match project {
            "frontend" => {
                let post = exits
                    .iter()
                    .find(|p| {
                        p.target
                            .as_deref()
                            .is_some_and(|path| http_key(&p.operation, path) == key)
                    })
                    .unwrap();
                assert!(chain.trigger_paths.iter().any(|t| t.trigger == "@click"
                    && t.handler_id.ends_with("#doCancel")
                    && t.exit_point_ids.contains(&post.id)));
                assert!(chain.trigger_paths.iter().any(|t| t.trigger == "onMounted"
                    && t.handler_id.ends_with("#reloadAll")
                    && !t.exit_point_ids.contains(&post.id)));
                let page = a
                    .units
                    .iter()
                    .find(|u| u.file.ends_with("QuantMaterializationView.vue"))
                    .unwrap();
                assert!(page.signals.setup_calls.iter().any(|c| c.trigger.as_deref()
                    == Some("@click")
                    && c.resolved_method_id
                        .as_deref()
                        .is_some_and(|id| id.ends_with("#doCancel"))));
                assert!(page
                    .signals
                    .setup_calls
                    .iter()
                    .any(|c| c.trigger.as_deref() == Some("onMounted") && c.target == "reloadAll"));
                edge(
                    &a,
                    "QuantMaterializationView#doCancel",
                    "quant#cancelMaterializeTask",
                );
                edge(
                    &a,
                    "QuantMaterializationView#doCancel",
                    "QuantMaterializationView#loadTasks",
                );
            }
            "backend" => {
                let service = a
                    .units
                    .iter()
                    .find(|u| u.symbol == "QuantRefServiceImpl")
                    .unwrap();
                assert!(service
                    .methods
                    .iter()
                    .find(|m| m.name == "cancelTask")
                    .unwrap()
                    .calls
                    .iter()
                    .any(|c| c.trigger.as_deref() == Some("lambda")
                        && c.target == "cancelMaterializeTask"));
                edge(
                    &a,
                    "QuantRefController#cancelTask",
                    "QuantRefServiceImpl#cancelTask",
                );
                edge(
                    &a,
                    "QuantRefServiceImpl#cancelTask",
                    "QuantClient#cancelMaterializeTask",
                );
            }
            _ => {
                let plugin = a
                    .units
                    .iter()
                    .find(|u| u.symbol == "RefAffinityMaterializer")
                    .unwrap();
                assert!(plugin
                    .signals
                    .python
                    .as_ref()
                    .unwrap()
                    .registrations
                    .iter()
                    .any(|s| s.ends_with(".MATERIALIZERS")));
                edge(&a, "tasks#cancel_materialize_task", "service#cancel_task");
                edge(&a, "service#cancel_task", "audit#mark_cancel_requested");
                edge(
                    &a,
                    "audit#mark_cancel_requested",
                    "ref_run_repo#mark_cancel_requested",
                );
                for op in ["SET", "HSET"] {
                    assert!(exits.iter().any(|p| p.via == "redis" && p.operation == op));
                }
                assert!(exits
                    .iter()
                    .any(|p| p.target.as_deref() == Some("ref_materialize_run")
                        && p.operation == "SELECT"));
            }
        }
    }
    Ok(())
}
