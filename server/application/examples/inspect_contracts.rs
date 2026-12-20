//! Read-only contract diagnostics. No workspace writes or agent calls.
use codial_application::{query::items, views, workbench};
use codial_domain::workspace::WorkspaceConfig;
use serde_json::json;
use std::collections::BTreeMap;

fn main() -> anyhow::Result<()> {
    let file = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("expected path to codial/workspace.json"))?,
    );
    let config: WorkspaceConfig = serde_json::from_slice(&std::fs::read(&file)?)?;
    let root = file
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(std::path::Path::new("."));
    let mut data = json!({"units":[],"entries":[],"chains":[],"methodEdges":[],"links":[]});
    let verbose = std::env::var_os("SHOW_UNMATCHED").is_some();
    for p in &config.projects {
        let stacks = match p.scan.as_ref().and_then(|s| s.stacks.clone()) {
            Some(stacks) => stacks,
            None => serde_json::from_value(p.extra.get("stacks").cloned().unwrap_or(json!([])))?,
        };
        let result = codial_engine::scan::project(&p.id.0, &root.join(&p.path), &stacks)?;
        println!(
            "{}: units={} methods={} edges={} parse_issues={}",
            p.id.0,
            result.units.len(),
            result.units.iter().map(|u| u.methods.len()).sum::<usize>(),
            result.method_edges.len(),
            result.parse_issues.len()
        );
        if verbose {
            for issue in &result.parse_issues {
                println!("{} {} {}", issue.file, issue.stage, issue.reason);
            }
        }
        for (k, rows) in [
            ("units", json!(result.units)),
            ("chains", json!(result.chains)),
            ("entries", json!(result.entries)),
            ("links", json!(result.links)),
            ("methodEdges", json!(result.method_edges)),
        ] {
            if let serde_json::Value::Array(values) = rows {
                data[k].as_array_mut().unwrap().extend(values);
            }
        }
    }
    views::derive(&mut data, &config);
    let board = workbench::project(&data, &config);
    let mut counts = BTreeMap::new();
    for p in items(&data["boundaries"], "points")
        .iter()
        .filter(|p| p["kind"] == "http")
    {
        if verbose && (p["status"] != "matched" || p["linkedToFeature"] != true) {
            println!(
                "{}:{} {} {} linked={}",
                p["file"], p["line"], p["operation"], p["reason"], p["linkedToFeature"]
            );
        }
        *counts
            .entry(format!(
                "{} {} {} linked={} {}",
                p["projectId"],
                p["status"],
                p["reason"],
                p["linkedToFeature"],
                p["linkReason"].as_str().unwrap_or_default()
            ))
            .or_insert(0usize) += 1;
    }
    let owners: BTreeMap<_, _> = items(&board, "modules")
        .iter()
        .map(|m| (m["id"].as_str().unwrap(), &m["projectId"]))
        .collect();
    for edge in items(&board, "edges")
        .iter()
        .filter(|e| e["kind"] == "http")
    {
        let owner = |k: &str| owners[edge[k].as_str().unwrap()];
        *counts
            .entry(format!(
                "board {} -> {} candidate={}",
                owner("sourceModuleId"),
                owner("targetModuleId"),
                edge["candidate"]
            ))
            .or_default() += 1;
    }
    for (label, count) in counts {
        println!("{label}: {count}");
    }
    Ok(())
}
