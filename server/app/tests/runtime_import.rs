use codial_app::workflows::{projects::AddProject, workspace, Workspace};
use codial_shared::sqlite::open_rw;
use codial_spec::explorer::store::LocalSpecs;

#[test]
fn import_rolls_back_registration_when_snapshot_fails() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    workspace::init(root.path(), &[])?;
    let ws = Workspace::open(root.path().into())?;
    let db = open_rw(&ws.root.join(".codial/state.sqlite3"))?;
    assert!(LocalSpecs::read_only(&ws.root)?.is_none());
    ws.scan()?;
    let project = ws.root.join("sample");
    std::fs::create_dir(&project)?;
    std::fs::write(
        project.join("Example.java"),
        "class Example { void run() {} }",
    )?;
    let add = || AddProject {
        path: project.to_string_lossy().into_owned(),
        id: Some("sample".into()),
        name: None,
        stacks: Some(vec!["java".into()]),
    };
    db.execute_batch("CREATE TRIGGER reject_snapshot BEFORE INSERT ON analysis_rows BEGIN SELECT RAISE(ABORT,'snapshot rejected'); END;")?;
    let err = ws
        .import_project(add())
        .err()
        .expect("snapshot should fail");
    assert!(format!("{err:#}").contains("snapshot rejected"), "{err:#}");
    assert!(ws.reopen()?.projects.is_empty());
    db.execute_batch("DROP TRIGGER reject_snapshot;")?;
    ws.import_project(add())?;
    assert_eq!(ws.reopen()?.projects.len(), 1);
    assert!(ws.import_project(add()).is_err());
    use codial_app::workflows::projects::{Change, RemoveProject};
    let remove = || {
        Change::Remove(RemoveProject {
            id: "sample".into(),
        })
    };
    let current = ws.reopen()?;
    db.execute_batch("CREATE TRIGGER reject_delete BEFORE DELETE ON analysis_rows BEGIN SELECT RAISE(ABORT,'delete rejected'); END;")?;
    assert!(current.update_projects(remove()).is_err());
    assert_eq!(ws.reopen()?.projects.len(), 1);
    db.execute_batch("DROP TRIGGER reject_delete;")?;
    current.update_projects(remove())?;
    assert!(ws.reopen()?.projects.is_empty());
    assert!(project.join("Example.java").exists());
    let _store = LocalSpecs::open(&ws.root)?;
    assert!(LocalSpecs::read_only(&ws.root)?.is_some());
    assert!(!ws.root.join("codial/spec.sqlite3").exists());
    assert!(!ws.root.join("codial/analysis.sqlite3").exists());
    Ok(())
}

/// Opt-in smoke test through the same registration, storage and projection as HTTP.
#[test]
#[ignore = "requires CODIAL_REFERENCE_ROOT with the four reference projects"]
fn four_project_runtime() -> anyhow::Result<()> {
    use codial_app::workflows::workbench_view;
    use codial_classifier::query::items;
    use std::collections::BTreeMap;
    let source = std::path::PathBuf::from(std::env::var("CODIAL_REFERENCE_ROOT")?);
    let root = tempfile::tempdir()?;
    workspace::init(root.path(), &[])?;
    let mut ws = Workspace::open(root.path().into())?;
    for id in ["backend", "frontend", "quantor", "collector"] {
        ws = ws
            .import_project(AddProject {
                path: source.join(id).to_string_lossy().into_owned(),
                id: Some(id.into()),
                name: None,
                stacks: None,
            })?
            .0;
    }
    let ws = ws.reopen()?;
    let graph = workbench_view::project(&ws.load()?, &ws.config);
    let owners: BTreeMap<_, _> = items(&graph, "modules")
        .iter()
        .map(|m| (m["id"].as_str().unwrap(), m["projectId"].as_str().unwrap()))
        .collect();
    let mut counts = BTreeMap::new();
    for e in items(&graph, "edges") {
        if e["kind"] != "http" || e["candidate"] == true {
            continue;
        }
        let pair = (
            owners[e["sourceModuleId"].as_str().unwrap()],
            owners[e["targetModuleId"].as_str().unwrap()],
        );
        *counts.entry(pair).or_insert(0usize) += 1;
    }
    eprintln!("confirmed HTTP edges: {counts:?}");
    for pair in [
        ("frontend", "backend"),
        ("backend", "quantor"),
        ("backend", "collector"),
    ] {
        assert!(counts.contains_key(&pair), "missing {pair:?}");
    }
    Ok(())
}
