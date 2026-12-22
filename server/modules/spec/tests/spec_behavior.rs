use codial_shared::{Scope, Target};
use codial_spec::explorer::{
    commands::{self, SpecStore},
    store::LocalSpecs,
};
use serde_json::json;
#[test]
fn agent_draft_is_idempotent_and_external_edits_are_preserved() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let store = LocalSpecs::open(root.path())?;
    let targets = [Target {
        scope: Scope::Workspace,
        label: "demo".into(),
    }];
    let draft = json!({"workspaceKey":"w","title":"orders","associations":[{"scope":Scope::Workspace,"role":"core"}],"spec":"- FR1 orders\n- AC1 [FR1] orders","execution":"- T1 [AC1] [N1] verify"});
    let create = |body| commands::agent_draft("w", &store, &targets, body, store.new_id()?);
    let r = create(draft.clone())?;
    assert_eq!(create(draft.clone())?, r);
    let id = r["id"].as_str().unwrap();
    assert_eq!(store.history(id)?.len(), 1);
    let mut bad = draft;
    bad["action"] = json!("accept");
    assert!(create(bad).is_err());
    let path = root
        .path()
        .join(".codial/specs")
        .join(id)
        .join("requirements.md");
    assert!(path.is_file());
    std::fs::write(&path, "outside")?;
    assert!(store.current(id).is_err());
    assert_eq!(std::fs::read_to_string(path)?, "outside");
    assert_eq!(store.version(id, 1)?.revision, 1);
    Ok(())
}
