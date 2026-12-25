use anyhow::Result;
use codial_classifier::{
    detect,
    model::{Layer, ProfileSelection, ProjectIndex, Role},
    scan,
};
use std::{fs, path::Path};
fn run(
    root: &Path,
    selection: &ProfileSelection,
    cache: &mut ProjectIndex,
) -> Result<codial_classifier::model::Analysis> {
    scan::indexed_project("p", root, &[], selection, &[], Default::default(), cache)
}
#[test]
fn pure_typescript_and_mixed_hosts_are_distinct() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    fs::write(
        dir.join("one.ts"),
        "export function save(){return fetch('/go')}",
    )?;
    fs::write(dir.join("two.js"), "export function identity(x){return x}")?;
    assert_eq!(scan::detect_stacks(dir)?, vec!["typescript"]);
    let a = scan::project("p", dir, &[])?;
    assert!(a.units.iter().all(|u| u.stack == "typescript"));
    assert_eq!(a.units[1].language, "javascript");
    assert_eq!(a.units[0].role.layer(), Some(Layer::Foundation));
    fs::write(
        dir.join("A.vue"),
        "<script setup>import {save} from './one'; function act(){save()}</script>",
    )?;
    fs::write(
        dir.join("B.tsx"),
        "import {save} from './one'; export function B(){save();return <main/>}",
    )?;
    let tech = detect::project(dir)?;
    assert!(tech.frameworks.contains("vue") && tech.frameworks.contains("react"));
    let a = scan::project("p", dir, &[])?;
    assert!(a
        .method_edges
        .iter()
        .any(|e| e.from.contains("B#") && e.to.ends_with("one#save")));
    Ok(())
}
#[test]
fn generic_analysis_keeps_declarations_and_suppresses_framework_bindings() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    fs::write(
        dir.join("Api.java"),
        "@RestController class Api { @GetMapping(\"/a\") public void go(){} }",
    )?;
    fs::write(
        dir.join("x.py"),
        "from fastapi import FastAPI\napp=FastAPI()\n@app.get('/x')\ndef show():\n    return 1\n",
    )?;
    fs::write(
        dir.join("P.vue"),
        "<script setup>function save(){fetch('/a')}</script>",
    )?;
    let mut index = ProjectIndex::default();
    let generic = ProfileSelection {
        generic_only: true,
        ..Default::default()
    };
    let a = run(dir, &generic, &mut index)?;
    assert!(a.entries.is_empty());
    assert!(a
        .units
        .iter()
        .all(|u| u.routes.is_empty() && u.exit_points.is_empty() && !u.methods.is_empty()));
    let b = run(dir, &Default::default(), &mut index)?;
    assert_eq!(b.entries.len(), 2);
    assert_eq!(b.reused, 0);
    assert_eq!(
        a.units.iter().map(|u| &u.id).collect::<Vec<_>>(),
        b.units.iter().map(|u| &u.id).collect::<Vec<_>>()
    );
    let c = run(dir, &generic, &mut index)?;
    assert_eq!(serde_json::to_value(&a)?, serde_json::to_value(&c)?);
    Ok(())
}
#[test]
fn changes_in_framework_set_invalidate_only_affected_family() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    fs::write(dir.join("a.py"), "class Item:\n    pass\n")?;
    fs::write(dir.join("A.java"), "record A(int value) {}")?;
    let mut index = ProjectIndex::default();
    let a = run(dir, &Default::default(), &mut index)?;
    assert_eq!(a.units[0].role, Role::Data);
    fs::write(
        dir.join("requirements.txt"),
        "fastapi==0.99\nsqlalchemy\npydantic\npytest\n",
    )?;
    let m = detect::project(dir)?;
    for name in ["fastapi", "sqlalchemy", "pydantic", "pytest"] {
        assert!(m.frameworks.contains(name));
    }
    let b = run(dir, &Default::default(), &mut index)?;
    assert_eq!(b.reused, 1);
    assert!(index.reparsed.contains("a.py"));
    assert_eq!(a.units[1].id, b.units[1].id);
    assert!(b
        .units
        .iter()
        .all(|u| scan::cache_current(&u.stack, &u.source_hash)));
    assert!(b.units.iter().all(|u| u.routes.is_empty()));
    Ok(())
}
#[test]
fn engine_evidence_is_isolated_from_source_hash() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("A.java"),
        "@RestController class A { @GetMapping(\"/x\") void x(){} }",
    )?;
    let a = scan::project("p", tmp.path(), &[])?;
    let mut unit = serde_json::to_value(&a.units[0])?;
    let source_hash = a.units[0].source_hash.clone();
    let t = unit["signals"]
        .as_object_mut()
        .unwrap()
        .remove("classification")
        .unwrap();
    assert!(t["matches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["ruleId"] == "spring.trigger.registered" && m["selected"] == true));
    assert!(!source_hash.is_empty());
    Ok(())
}

#[test]
fn sql_annotations_are_independent_of_spring() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("Read.java"),
        r#"package demo; interface Read { @Select("SELECT id FROM ledger") long read(); }"#,
    )?;
    let m = detect::project(tmp.path())?;
    assert!(m.frameworks.contains("mybatis") && !m.frameworks.contains("spring"));
    let mut index = ProjectIndex::default();
    let a = run(tmp.path(), &Default::default(), &mut index)?;
    assert_eq!(a.units[0].role.layer(), Some(Layer::Foundation));
    assert_eq!(a.units[0].methods[0].tables[0].key, "ledger");
    let mut cfg = ProfileSelection::default();
    cfg.enabled.insert("mybatis".into(), false);
    let b = run(tmp.path(), &cfg, &mut index)?;
    assert!(b.units[0].tables.is_empty() && b.units[0].exit_points.is_empty());
    assert_eq!(a.units[0].id, b.units[0].id);
    Ok(())
}

#[test]
fn mixed_manifests_do_not_enable_unrelated_plugins() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("a.py"), "def a(): pass")?;
    fs::write(tmp.path().join("item.ts"), "export const n = 2")?;
    fs::write(
        tmp.path().join("package.json"),
        r#"{"name":"fastapi-client"}"#,
    )?;
    fs::write(tmp.path().join("requirements.txt"), "vue-router")?;
    let report = detect::project(tmp.path())?;
    assert!(report.frameworks.is_empty(), "{report:?}");
    Ok(())
}

#[test]
fn review_reprojects_dependencies_without_reclassifying() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("provider.py"), "def supply(): return 7")?;
    fs::write(tmp.path().join("api.py"),"from fastapi import APIRouter, Depends\nfrom provider import supply\nrouter=APIRouter()\n@router.get('/x')\ndef route(v=Depends(supply)): return v")?;
    let mut index = ProjectIndex::default();
    let a = run(tmp.path(), &ProfileSelection::default(), &mut index)?;
    assert!(a.links.iter().any(|l| l.via == "dependency"));
    let generic = ProfileSelection {
        generic_only: true,
        ..Default::default()
    };
    let off = run(tmp.path(), &generic, &mut index)?;
    assert!(!index.reparsed.is_empty());
    let off_replay = scan::rebuild(off.units, &Default::default());
    assert!(!off_replay.links.iter().any(|l| l.via == "dependency"));
    let restored = run(tmp.path(), &ProfileSelection::default(), &mut index)?;
    assert_eq!(
        serde_json::to_value(&a.links)?,
        serde_json::to_value(&restored.links)?
    );
    let mut units = a.units;
    let provider = units.iter_mut().find(|u| u.symbol == "provider").unwrap();
    provider.role = Role::Data;
    let expected = serde_json::to_value(&units)?;
    let b = scan::rebuild(units, &Default::default());
    assert_eq!(expected, serde_json::to_value(&b.units)?);
    assert_eq!(b.links.iter().filter(|l| l.via == "dependency").count(), 1);
    Ok(())
}

#[test]
fn profile_keys_control_only_their_own_host() {
    let hosts = [
        ("java", "spring"),
        ("python", "python-web"),
        ("typescript", "web"),
        ("vue", "vue3"),
        ("react", "react-router"),
        ("unknown", "unknown"),
    ];
    for (disabled, key) in hosts {
        let mut profile = ProfileSelection::default();
        profile.enabled.insert(key.to_owned(), false);
        for (host, _) in hosts {
            assert_eq!(
                profile.enhanced(host),
                host != disabled,
                "disabled {key}, checking {host}"
            );
        }
    }
}
