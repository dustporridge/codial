use codial_foundation::{CodialError, DomainId, ModuleId, NodeRef, ProjectId, Revision};
use codial_knowledge::{CreateProposalInput, KnowledgeService, ProposalStatus};
use std::fs;

#[test]
fn four_tier_isolation_stale_proposal_rejection_and_external_edit_import() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(".codial").join("state.sqlite3");
    let svc = KnowledgeService::new(dir.path(), &db, false).unwrap();

    let n_ws = NodeRef::Workspace;
    let n_proj = NodeRef::Project {
        project_id: ProjectId::new("backend"),
    };
    let n_dom = NodeRef::Domain {
        domain_id: DomainId::new("checkout"),
    };
    let n_mod = NodeRef::Module {
        project_id: ProjectId::new("backend"),
        module_id: ModuleId::new("order"),
    };

    let d_ws = svc
        .save_doc(
            n_ws.clone(),
            "ws v1".into(),
            "fact-ws-1".into(),
            Revision(0),
        )
        .unwrap();
    let _d_proj = svc
        .save_doc(
            n_proj.clone(),
            "proj v1".into(),
            "fact-p-1".into(),
            Revision(0),
        )
        .unwrap();
    let _d_dom = svc
        .save_doc(
            n_dom.clone(),
            "dom v1".into(),
            "fact-d-1".into(),
            Revision(0),
        )
        .unwrap();
    let _d_mod = svc
        .save_doc(
            n_mod.clone(),
            "mod v1".into(),
            "fact-m-1".into(),
            Revision(0),
        )
        .unwrap();
    assert_eq!(svc.list().unwrap().len(), 4);

    // Proposal against stale fact digest must be rejected
    let p1 = svc
        .create_proposal(CreateProposalInput {
            node: n_ws.clone(),
            source_spec_id: None,
            base_fact_digest: "fact-ws-1".into(),
            proposed_content: "ws v2".into(),
            rationale: "after spec".into(),
        })
        .unwrap();
    assert!(matches!(
        svc.adopt_proposal(&p1.id, "fact-ws-2"),
        Err(CodialError::Conflict(_))
    ));

    // Adopt with matching fact digest succeeds
    let d_ws2 = svc.adopt_proposal(&p1.id, "fact-ws-1").unwrap();
    assert_eq!(d_ws2.content, "ws v2");
    assert_eq!(d_ws2.revision, d_ws.revision.next());

    // Rejecting a second proposal works cleanly
    let p2 = svc
        .create_proposal(CreateProposalInput {
            node: n_proj.clone(),
            source_spec_id: None,
            base_fact_digest: "fact-p-1".into(),
            proposed_content: "proj bad".into(),
            rationale: "noise".into(),
        })
        .unwrap();
    let rejected = svc.reject_proposal(&p2.id).unwrap();
    assert_eq!(rejected.status, ProposalStatus::Rejected);

    // External edit on mirror is preserved and can be imported
    let mirror = dir
        .path()
        .join(".codial")
        .join("notes")
        .join("workspace.md");
    fs::write(&mirror, "ws external edit").unwrap();
    let drift = svc.check_mirror_drift(&n_ws).unwrap().unwrap();
    assert_eq!(drift.disk_content, "ws external edit");
    let imported = svc.import_external_edit(&n_ws).unwrap();
    assert_eq!(imported.content, "ws external edit");
    assert!(svc.check_mirror_drift(&n_ws).unwrap().is_none());
}
