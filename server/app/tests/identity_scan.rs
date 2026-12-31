use codial_app::workflows::{projects::AddProject, workspace, Workspace};
use serde_json::{json, Value};
use std::fs;

fn orders(snapshot: &Value) -> &Value {
    snapshot["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["symbol"] == "OrderWorker")
        .unwrap()
}

#[test]
fn moved_class_retains_verified_manual_lock_after_restart() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    workspace::init(dir.path(), &[])?;
    let p = dir.path().join("backend");
    fs::create_dir(&p)?;
    fs::write(
        p.join("orders.py"),
        "class OrderWorker:\n    def run(self):\n        return 1\n",
    )?;
    let (ws, cold) = Workspace::open(dir.path().to_owned())?.import_project(AddProject {
        id: None,
        name: None,
        path: p.to_string_lossy().into_owned(),
        stacks: Some(vec!["python".into()]),
    })?;
    let old = &orders(&cold)["id"];
    ws.review_write(
        "classify/units",
        json!({"decisions":[{"target":{"unitId":old},"step":"manual",
        "source":"human","role":{"category":"support"},"confidence":1}]}),
    )?;
    fs::rename(p.join("orders.py"), p.join("workers.py"))?;
    let moved = ws.scan()?;
    assert_ne!(orders(&moved)["id"], *old);
    for snapshot in [
        moved,
        Workspace::open(dir.path().to_owned())?.load()?,
        ws.scan()?,
    ] {
        assert_eq!(orders(&snapshot)["stableId"], *old);
        assert_eq!(orders(&snapshot)["role"]["roleSource"], "human");
        let state = ws.sync_state(&snapshot, None)?;
        assert_eq!(state["projects"][0]["l1"]["orphanDecisions"], 0);
        assert_eq!(state["projects"][0]["l1"]["inheritedDecisions"], 1);
    }
    Ok(())
}
