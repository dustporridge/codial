use super::*;
use codial_application::spec::command;
fn targets() -> Vec<Target> {
    vec![
        Scope::Workspace,
        Scope::Project {
            project_id: "a".into(),
        },
        Scope::Domain {
            domain_id: "d".into(),
        },
        Scope::Module {
            project_id: "a".into(),
            module_id: "m".into(),
        },
        Scope::Module {
            project_id: "b".into(),
            module_id: "m".into(),
        },
    ]
    .into_iter()
    .map(|scope| Target {
        scope,
        label: "example".into(),
    })
    .collect()
}
fn create(i: usize) -> Value {
    let t = targets();
    json!({"action":"create","title":"example","owner":t[i].scope,"impacts":[t[4].scope,t[4].scope],"spec":"- AC1 expected","execution":"- T1 first\n- T2 second"})
}
fn run(store: &LocalSpecs, v: Value) -> Result<Value> {
    command(store, &targets(), v, store.new_id()?)
}
fn step(store: &LocalSpecs, r: &Value, action: &str) -> Result<Value> {
    run(
        store,
        json!({"id":r["id"],"revision":r["revision"],"action":action}),
    )
}
#[test]
fn scopes_parallel_versions_and_conflict() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let store = LocalSpecs::open(tmp.path())?;
    for i in [0, 1, 2, 3, 3] {
        let r = run(&store, create(i))?;
        assert_eq!(r["definition"]["impacts"].as_array().unwrap().len(), 1);
        let next = step(&store, &r, "confirm")?;
        assert!(step(&store, &r, "confirm").is_err());
        assert_eq!(next["revision"], 2);
    }
    drop(store);
    let store = LocalSpecs::open(tmp.path())?;
    assert_eq!(store.list()?.len(), 5);
    Ok(())
}
#[test]
fn manual_evidence_and_archive() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = LocalSpecs::open(tmp.path())?;
    let r = run(&s, create(3))?;
    assert!(step(&s, &r, "archive").is_err());
    let r = step(&s, &step(&s, &r, "confirm")?, "start")?;
    assert!(step(&s, &r, "review").is_err());
    let r = run(
        &s,
        json!({"action":"progress","id":r["id"],"revision":r["revision"],"done":["T1","T2"],"evidence":{}}),
    )?;
    let r = step(&s, &r, "review")?;
    assert!(step(&s, &r, "accept").is_err());
    let r = run(
        &s,
        json!({"action":"progress","id":r["id"],"revision":r["revision"],"done":["T1","T2"],"evidence":{"AC1":"verified manually"}}),
    )?;
    let r = step(&s, &step(&s, &r, "accept")?, "archive")?;
    assert!(step(&s, &r, "cancel").is_err());
    assert_eq!(s.history(r["id"].as_str().unwrap())?.len(), 8);
    Ok(())
}
#[test]
fn recovery_external_edits_and_import() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = LocalSpecs::open(tmp.path())?;
    let path = legacy::path(tmp.path(), "a", "m", "spec")?;
    store(&path, "old", "")?;
    store(&path.with_file_name("dev.md"), "tasks", "")?;
    let mut req = create(3);
    req["source"] = s.legacy(&targets()[3].scope)?[0]["source"].clone();
    let r = run(&s, req.clone())?;
    assert!(run(&s, req).is_err());
    let id = r["id"].as_str().unwrap();
    let paths = s.paths(id)?;
    fs::remove_file(&paths[1])?;
    s.db.execute("INSERT INTO pending VALUES (?, 'null')", [id])?;
    assert_eq!(s.current(id)?.revision, 1);
    assert!(paths[1].exists());
    fs::write(&paths[0], "external")?;
    assert!(step(&s, &r, "confirm").is_err());
    assert_eq!(fs::read_to_string(&paths[0])?, "external");
    Ok(())
}

#[test]
fn readonly_does_not_bootstrap_and_edit_invalidates_confirmation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    assert!(LocalSpecs::read_only(tmp.path())?.is_none());
    assert!(!tmp.path().join("codial").exists());
    let s = LocalSpecs::open(tmp.path())?;
    let initial = run(&s, create(1))?;
    let confirmed = step(&s, &initial, "confirm")?;
    let mut edit = create(1);
    edit["action"] = json!("save");
    edit["revision"] = confirmed["revision"].clone();
    edit["id"] = initial["id"].clone();
    edit["spec"] = json!("- AC1 a\n- AC1 b");
    let draft = run(&s, edit)?;
    assert_eq!(draft["stage"], "draft");
    assert!(step(&s, &draft, "confirm").is_err());
    drop(s);
    let ro = LocalSpecs::read_only(tmp.path())?.unwrap();
    assert_eq!(ro.current(initial["id"].as_str().unwrap())?.revision, 3);
    Ok(())
}

#[test]
fn workspace_spec_can_link_multiple_cores_without_losing_history() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let store = LocalSpecs::open(tmp.path())?;
    let t = targets();
    let raw =
        json!({"action":"create","title":"unbound","spec":"- AC1 ready","execution":"- T1 plan"});
    let empty = run(&store, raw)?;
    assert_eq!(empty["definition"]["associations"], json!([]));
    let old = run(&store, create(1))?;
    let confirmed = step(&store, &old, "confirm")?;
    let nodes = json!([
        {"scope":t[3].scope,"role":"core"},{"scope":t[4].scope,"role":"core"},
        {"scope":t[1].scope,"role":"collaborator"},{"scope":t[2].scope,"role":"reference"}
    ]);
    let mut req = json!({"action":"associate","id":old["id"],"revision":confirmed["revision"],"associations":nodes});
    let updated = run(&store, req.clone())?;
    assert_eq!(updated["stage"], "confirmed");
    assert_eq!(updated["definition"]["associations"][3]["label"], "example");
    assert!(run(&store, req.clone()).is_err());
    req["revision"] = updated["revision"].clone();
    for invalid in [
        json!([nodes[0], nodes[0]]),
        json!([{"scope":t[0].scope,"role":"invalid"}]),
        json!([{"scope":{"kind":"domain","domainId":"missing"},"role":"core"}]),
    ] {
        req["associations"] = invalid;
        assert!(run(&store, req.clone()).is_err());
    }
    let id = old["id"].as_str().unwrap();
    assert_eq!(
        store.version(id, 1)?.definition.nodes.associations().len(),
        2
    );
    assert_eq!(store.current(id)?.definition.nodes.associations().len(), 4);
    assert_eq!(
        store.list()?.iter().find(|v| v["id"] == id).unwrap()["associations"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    req["associations"] = json!([]);
    assert_eq!(run(&store, req)?["definition"]["associations"], json!([]));
    Ok(())
}
