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
    let dir = s.directory(id)?;
    let paths = [dir.join("requirements.md"), dir.join("development.md")];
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

#[test]
fn document_registry_mirrors_history_and_legacy_v3() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = LocalSpecs::open(tmp.path())?;
    let mut r = run(
        &s,
        json!({"action":"create","title":"test","spec":"- AC1 ok","execution":"- T1 task","associations":[]}),
    )?;
    let uid = r["id"].as_str().unwrap().to_owned();
    let dir = s.directory(&uid)?;
    assert!(dir.join("development.md").exists() && dir.join("requirements.md").exists());
    for kind in document::TYPES.iter().filter(|k| !k.required) {
        let add = json!({"action":"document","document":kind.key,"content":kind.template,"id":uid,"revision":r["revision"]});
        if kind.key == "ui" {
            fs::write(dir.join(kind.file), "external")?;
            assert!(run(&s, add.clone()).is_err());
            assert_eq!(s.current(&uid)?.revision, 1);
            fs::remove_file(dir.join(kind.file))?;
        }
        r = run(&s, add)?;
        let rev = r["revision"].as_u64().unwrap();
        assert!(fs::read_to_string(dir.join(kind.file))?.ends_with(kind.template));
        let old = s.current(&uid)?;
        let proposal = codial_application::spec_agent::Proposal {
            id: "p".into(),
            spec_id: uid.clone(),
            revision: rev,
            chat_id: "c".into(),
            document: kind.key.into(),
            section: Some(kind.template.lines().next().unwrap().into()),
            replacement: "## revised".into(),
        };
        let next = proposal.apply(&old)?;
        assert!(next
            .definition
            .body(kind.key)
            .unwrap()
            .starts_with("## revised"));
        assert_eq!(next.definition.spec, old.definition.spec);
        r = run(
            &s,
            json!({"id":uid,"revision":rev,"action":"removeDocument","document":kind.key}),
        )?;
        assert!(!dir.join(kind.file).exists());
        assert_eq!(
            s.version(&uid, rev)?.definition.body(kind.key),
            Some(kind.template)
        );
        assert!(proposal.apply(&s.current(&uid)?).is_err());
    }
    for k in ["spec", "execution", "../x"] {
        assert!(run(
            &s,
            json!({"id":uid,"revision":r["revision"],"action":"removeDocument","document":k})
        )
        .is_err());
    }
    let mut old = r;
    old["id"] = json!(s.new_id()?);
    old["revision"] = json!(1);
    for key in ["formatVersion", "nodeKeys", "supplements"] {
        old["definition"].as_object_mut().unwrap().remove(key);
    }
    let record: Record = serde_json::from_value(old.clone())?;
    s.commit(&record, None)?;
    step(&s, &old, "confirm")?;
    let dir = s.directory(&record.id)?;
    assert!(
        dir.join("spec.md").exists()
            && dir.join("execution.md").exists()
            && !dir.join("development.md").exists()
    );
    Ok(())
}

#[test]
fn tracking_reorder_is_stable_and_bad_links_block_start() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = LocalSpecs::open(tmp.path())?;
    let nodes = |indexes: &[usize]| {
        indexes
            .iter()
            .map(|&i| json!({"scope":targets()[i].scope,"role":"core"}))
            .collect::<Vec<_>>()
    };
    let initial = run(
        &s,
        json!({"action":"create","title":"trace","associations":nodes(&[3,4]),"spec":"- FR1 requirement\n- AC1 [FR1] expected\n~~~\n- AC1 ignored\n~~~","execution":"- T1 [N1] [AC1] implement"}),
    )?;
    let associate = |r: &Value, idx: &[usize]| {
        run(
            &s,
            json!({"action":"associate","id":r["id"],"revision":r["revision"],"associations":nodes(idx)}),
        )
    };
    let r = associate(&initial, &[4, 3])?;
    assert_eq!(
        r["trace"]["nodes"]["N1"]["scope"],
        json!(targets()[3].scope)
    );
    assert_eq!(r["trace"]["gaps"], json!([]));
    let r = step(&s, &r, "confirm")?;
    let r = associate(&r, &[4, 1])?;
    assert_eq!(
        r["trace"]["nodes"]["N3"]["scope"],
        json!(targets()[1].scope)
    );
    assert!(step(&s, &r, "start").is_err());
    let r = associate(&r, &[4, 3])?;
    let r = step(&s, &r, "start")?;
    assert!(associate(&r, &[4]).is_err());
    Ok(())
}

#[test]
fn four_scopes_keep_isolated_notes_and_reject_stale_facts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = LocalSpecs::open(tmp.path())?;
    for (i, t) in targets().iter().enumerate() {
        let state = |stamp| LocalSpecs::note_state(tmp.path(), Some(&s), t, json!({"scan":stamp}));
        let first = state(1)?;
        let edit =
            json!({"action":"save","content":format!("note{i}"),"base":"","stamp":first["stamp"]});
        s.update_note(&t.scope, &first, &edit, None)?;
        let v = state(1)?;
        assert!(s.update_note(&t.scope, &v, &edit, None).is_err());
        let req = json!({"action":"generate","base":v["base"],"stamp":v["stamp"]});
        s.update_note(&t.scope, &v, &req, Some("draft"))?;
        let next = state(2)?;
        assert_eq!(next["changed"], true);
        assert_eq!(next["proposal"]["stale"], true);
        let mut adopt = json!({"action":"adopt","base":v["base"],"stamp":next["stamp"],"proposalId":next["proposal"]["id"]});
        assert!(s.update_note(&t.scope, &next, &adopt, None).is_err());
        adopt["action"] = json!("reject");
        s.update_note(&t.scope, &next, &adopt, None)?;
        assert_eq!(state(2)?["content"], format!("note{i}"));
    }
    Ok(())
}
