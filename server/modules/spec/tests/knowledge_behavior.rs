use codial_shared::{Scope, Target};
use codial_spec::knowledge::notes::{note_file, LocalKnowledge};
use serde_json::json;
#[test]
fn four_scopes_preserve_external_edits_and_reject_stale_proposals() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let db = LocalKnowledge::open(root.path())?;
    let scopes = [
        Scope::Workspace,
        Scope::Project {
            project_id: "p".into(),
        },
        Scope::Domain {
            domain_id: "d".into(),
        },
        Scope::Module {
            project_id: "p".into(),
            module_id: "m".into(),
        },
    ];
    for (i, scope) in scopes.into_iter().enumerate() {
        let target = Target {
            scope,
            label: "demo".into(),
        };
        let path = note_file(root.path(), &target.scope)?;
        assert!(!path.exists());
        let facts = json!({"n":i});
        db.note_write(
            &target,
            facts.clone(),
            &json!({"action":"save","content":"before","base":""}),
        )?;
        let proposal = db.note_write(
            &target,
            facts.clone(),
            &json!({"action":"propose","content":"new"}),
        )?;
        assert!(db
            .note_write(
                &target,
                facts.clone(),
                &json!({"action":"reject","proposalId":"old"})
            )
            .is_err());
        assert!(db
            .note_write(
                &target,
                facts.clone(),
                &json!({"action":"propose","content":"second"})
            )
            .is_err());
        assert!(db
            .note_write(
                &target,
                json!({}),
                &json!({"action":"adopt","proposalId":proposal["proposal"]["id"]})
            )
            .is_err());
        std::fs::write(&path, "external")?;
        assert!(db
            .note_write(
                &target,
                facts.clone(),
                &json!({"action":"adopt","proposalId":proposal["proposal"]["id"]})
            )
            .is_err());
        let state = LocalKnowledge::note_state(root.path(), Some(&db), &target, facts)?;
        assert_eq!(state["proposal"]["stale"], true);
        assert_eq!(state["content"], "external");
    }
    Ok(())
}
