use anyhow::Result;
use codial_classifier::model::{Analysis, ProjectIndex};
use codial_classifier::scan;
use std::{fs, path::Path};
fn indexed(path: &Path, cache: &mut ProjectIndex) -> Result<Analysis> {
    scan::indexed_project(
        "p",
        path,
        &[],
        &Default::default(),
        &[],
        Default::default(),
        cache,
    )
}
fn check_cold(path: &Path, warm: &Analysis) -> Result<()> {
    let cold = scan::project("p", path, &[])?;
    let mut normalized = serde_json::to_value(warm)?;
    normalized["reused"] = serde_json::json!(0);
    assert_eq!(serde_json::to_value(cold)?, normalized);
    Ok(())
}
#[test]
fn changed_provider_retracts_binding_while_callers_keep_syntax() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(
        root.join("client.py"),
        "from provider import create\ndef use():\n    x=create()\n    x.act()",
    )?;
    let provider = root.join("provider.py");
    fs::write(
        &provider,
        "class A:\n    def act(self): pass\ndef create()->A: return A()",
    )?;
    let mut cache = ProjectIndex::default();
    let a = indexed(root, &mut cache)?;
    assert!(a.method_edges.iter().any(|e| e.to.ends_with("A#act")));
    assert!(cache.files["client.py"].declarations[0].methods[0]
        .calls
        .iter()
        .all(|c| c.resolved_method_id.is_none()));
    let b = indexed(root, &mut cache)?;
    assert!(cache.hits >= 2);
    check_cold(root, &b)?;
    fs::write(
        &provider,
        "class A:\n    def act(self): pass\ndef create()->object: return object()",
    )?;
    let c = indexed(root, &mut cache)?;
    assert_eq!(c.reused, 1);
    assert!(!c.method_edges.iter().any(|e| e.to.ends_with("A#act")));
    check_cold(root, &c)?;
    fs::remove_file(&provider)?;
    let d = indexed(root, &mut cache)?;
    assert_eq!(cache.files.len(), 1);
    check_cold(root, &d)?;
    Ok(())
}
#[test]
fn overload_invalidation_is_per_name() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let target = root.join("Target.java");
    fs::write(&target, "class Target {void go(String a){} void stay(){}}")?;
    fs::write(
        root.join("Caller.java"),
        "class Caller {Target t; void call(){t.go(value); t.stay();}}",
    )?;
    let mut cache = ProjectIndex::default();
    indexed(root, &mut cache)?;
    fs::write(
        &target,
        "class Target {void go(String a){} void go(int a){} void stay(){}}",
    )?;
    let b = indexed(root, &mut cache)?;
    assert_eq!(cache.hits, 1);
    check_cold(root, &b)?;
    cache.bindings.revision = "obsolete".into();
    let c = indexed(root, &mut cache)?;
    assert_eq!(cache.hits, 0);
    check_cold(root, &c)?;
    Ok(())
}
#[test]
fn web_alias_change_and_syntax_diagnostics_match_cold() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(root.join("bad.py"), "def broken(:")?;
    fs::write(root.join("api.ts"), "export function load(){}")?;
    fs::write(
        root.join("view.ts"),
        "import { load } from './api'; export function run(){load()}",
    )?;
    let mut cache = ProjectIndex::default();
    let a = indexed(root, &mut cache)?;
    assert!(!a.parse_issues.is_empty());
    let b = indexed(root, &mut cache)?;
    assert_eq!(a.parse_issues, b.parse_issues);
    assert!(cache.hits > 0);
    check_cold(root, &b)?;
    fs::write(root.join("api.ts"), "export function changed(){}")?;
    fs::write(root.join("bad.py"), "def fixed(): pass")?;
    let c = indexed(root, &mut cache)?;
    assert!(c.parse_issues.is_empty());
    check_cold(root, &c)?;
    Ok(())
}
