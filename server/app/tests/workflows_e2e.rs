use codial_app::workflows::{
    projects::{AddProject, Change, RemoveProject},
    spec_bridge as spec, workspace, Workspace,
};
use codial_shared::{sqlite::open_rw, Scope};
use serde_json::json;
use std::fs;

#[test]
fn import_scan_recover_accept_propose_remove_and_recreate() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    workspace::init(root, &[])?;
    let ws = Workspace::open(root.into())?;
    let project = root.join("backend");
    fs::create_dir(&project)?;
    let file = project.join("OrderController.java");
    fs::write(&file,"@RestController\npublic class OrderController { @GetMapping(\"/orders\") public void list() {} }")?;
    let add = || AddProject {
        path: project.to_string_lossy().into_owned(),
        id: None,
        name: None,
        stacks: Some(vec!["java".into()]),
    };
    let (ws, cold) = ws.import_project(add())?;
    assert!(ws.import_project(add()).is_err());
    assert_eq!(cold["scanStats"]["parsed"], 1);
    assert_eq!(ws.scan()?["scanStats"]["reused"], 1);
    let db = open_rw(&root.join(".codial/state.sqlite3"))?;
    assert_eq!(
        db.execute(
            "UPDATE file_facts SET body='{corrupt' WHERE project_id='backend'",
            []
        )?,
        1
    );
    assert_eq!(ws.scan()?["scanStats"]["parsed"], 1);
    assert_eq!(ws.scan()?["scanStats"]["reused"], 1);
    let facts = ws.load()?;
    let scope = Scope::Project {
        project_id: "backend".into(),
    };
    let key = spec::key(&ws);
    let write = |body| spec::operate(&ws, &facts, body, true, false, false);
    let mut r = write(
        json!({"workspace":key,"action":"create","associations":[{"scope":scope,"role":"core"}],"title":"Orders","spec":"- AC1 check","execution":"- T1 fix"}),
    )?;
    for action in [
        "confirm", "start", "progress", "review", "progress", "accept",
    ] {
        let req = json!({"workspace":key,"action":action,"id":r["id"],"revision":r["revision"],"done":["T1"],"evidence":{"AC1":"verified"}});
        r = write(req.clone())?;
        assert!(write(req).is_err());
    }
    assert_eq!(r["stage"], "accepted");
    let mut note = json!({"workspace":key,"scope":scope,"action":"read"});
    let state = spec::note(&ws, &facts, note.clone(), None, false)?;
    note = json!({"workspace":key,"scope":scope,"action":"generate","base":state["revision"],"stamp":state["factStamp"],"specId":r["id"],"revision":r["revision"]});
    let proposal = spec::note(&ws, &facts, note.clone(), Some("Updated".into()), true)?;
    assert_eq!(proposal["proposal"]["content"], "Updated");
    note["action"] = json!("reject");
    note["proposalId"] = proposal["proposal"]["id"].clone();
    assert!(spec::note(&ws, &facts, note, None, true)?["proposal"].is_null());
    let ws = ws.update_projects(Change::Remove(RemoveProject {
        id: "backend".into(),
    }))?;
    assert!(file.exists());
    assert_eq!(ws.load()?["units"].as_array().map(Vec::len), Some(0));
    let (ws, facts) = ws.import_project(add())?;
    assert_ne!(ws.projects[0].id.0, "backend");
    let detail = spec::operate(&ws, &facts, json!({"id":r["id"]}), false, false, true)?;
    assert_eq!(detail["invalidScopes"], json!([scope]));
    assert_eq!(detail["record"]["stage"], "accepted");
    Ok(())
}
