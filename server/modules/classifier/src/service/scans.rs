use crate::{
    model::{Analysis, ProfileSelection, ProjectIndex},
    scan,
    service::ScanOptions,
    storage::{
        cached_units,
        snapshot::{self as snapshot_store, ProjectSourceSpec},
    },
};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub struct ScanProject {
    pub source: ProjectSourceSpec,
    pub path: PathBuf,
    pub stacks: Vec<String>,
}

pub struct ScanOutput {
    pub signatures: BTreeMap<String, String>,
    pub indexes: BTreeMap<String, ProjectIndex>,
}

/// Compute static facts outside the write transaction. Preserve input ordering across workers.
pub fn analyze(
    root: &Path,
    projects: &[ScanProject],
    options: &ScanOptions,
    profiles: &ProfileSelection,
    data: &mut Value,
) -> Result<ScanOutput> {
    let mut analysis = Analysis::default();
    let mut reports = BTreeMap::new();
    let mut signatures = std::collections::BTreeMap::new();
    let mut indexes = std::collections::BTreeMap::new();
    let analyze = |p: &ScanProject| -> Result<_> {
        let stacks = &p.stacks;
        if stacks.iter().any(|s: &String| !crate::supported(s)) {
            bail!("不支持的工程技术栈，工程 ID 为 {}", p.source.id);
        }
        let mut index = None;
        let result = if !options.projects.is_empty() && !options.projects.contains(&p.source.id) {
            snapshot_store::preserve(root, &p.source)?
        } else {
            let cached = if options.stacks.is_empty() {
                Default::default()
            } else {
                cached_units(root, &p.source.id)?
            };
            let source = index.insert(crate::storage::source_index::load(root, &p.source)?);
            scan::indexed_project(
                &p.source.id,
                &p.path,
                stacks,
                profiles,
                &options.stacks,
                cached,
                source,
            )?
        };
        let digest = scan::signature(&result.units);
        Ok((p.source.id.clone(), digest, result, index))
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    for batch in projects.chunks(workers) {
        let results = std::thread::scope(|scope| {
            let jobs: Vec<_> = batch.iter().map(|p| scope.spawn(|| analyze(p))).collect();
            jobs.into_iter()
                .map(|t| t.join().map_err(|_| anyhow::anyhow!("工程扫描线程中止"))?)
                .collect::<Result<Vec<_>>>()
        })?;
        for (pid, digest, result, index) in results {
            if let Some(index) = index {
                reports.insert(pid.clone(),json!({"timings":result.timings,"diagnostics":result.diagnostics(),"reparsedFiles":index.reparsed.len(),"reusedCallTargets":index.hits}));
                indexes.insert(pid.clone(), index);
            }
            signatures.insert(pid, digest);
            analysis.reused += result.reused;
            analysis.method_edges.extend(result.method_edges);
            analysis.units.extend(result.units);
            analysis.entries.extend(result.entries);
            analysis.chains.extend(result.chains);
            analysis.links.extend(result.links);
            analysis.parse_issues.extend(result.parse_issues);
        }
    }
    data["scanStats"] = json!({"projects":reports,"reused":analysis.reused,"parsed":analysis.units.len()-analysis.reused});
    data["analysisCache"] =
        json!({"reusedCallTargets":indexes.values().map(|v|v.hits).sum::<usize>()});
    data["methodEdges"] = serde_json::to_value(analysis.method_edges)?;
    data["units"] = Value::Array(
        analysis
            .units
            .into_iter()
            .map(|u| {
                let source = u.role_source();
                let mut row = json!(u);
                row["role"]["roleSource"] = json!(source);
                row
            })
            .collect(),
    );
    data["entries"] = serde_json::to_value(analysis.entries)?;
    data["chains"] = serde_json::to_value(analysis.chains)?;
    data["parseIssues"] = serde_json::to_value(analysis.parse_issues)?;
    data["links"] = serde_json::to_value(analysis.links)?;
    Ok(ScanOutput {
        signatures,
        indexes,
    })
}
