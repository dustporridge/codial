use codial_foundation::{CodialError, NodeRef, ProjectId};
use codial_spec::{
    canonical_task_example, Actor, CreateDraftInput, SpecService, SpecStage, UpdateDocsInput,
};
use std::fs;

#[test]
fn spec_draft_idempotency_stage_guards_bad_links_and_mirror_drift() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(".codial").join("state.sqlite3");
    let svc = SpecService::new(dir.path(), &db, false).unwrap();

    let req_md = "# 需求\n- AC1 支持下单校验\n";
    let dev_md = format!("# 开发\n{}\n", canonical_task_example());

    // Bad node ref rejected
    assert!(matches!(
        svc.create_draft(CreateDraftInput {
            title: "Bad".into(),
            nodes: vec![NodeRef::Workspace],
            requirements_md: req_md.into(),
            dev_md: "- T1 [AC1] [N9] Missing node".into(),
            extra_docs: vec![],
            idempotency_key: None,
            actor: Actor::Agent,
        }),
        Err(CodialError::InvalidInput(_))
    ));

    // Idempotent draft creation
    let d1 = svc
        .create_draft(CreateDraftInput {
            title: "Checkout".into(),
            nodes: vec![NodeRef::Project {
                project_id: ProjectId::new("backend"),
            }],
            requirements_md: req_md.into(),
            dev_md: dev_md.clone(),
            extra_docs: vec![],
            idempotency_key: Some("idem-1".into()),
            actor: Actor::Agent,
        })
        .unwrap();
    let d2 = svc
        .create_draft(CreateDraftInput {
            title: "Checkout".into(),
            nodes: vec![NodeRef::Project {
                project_id: ProjectId::new("backend"),
            }],
            requirements_md: req_md.into(),
            dev_md: dev_md.clone(),
            extra_docs: vec![],
            idempotency_key: Some("idem-1".into()),
            actor: Actor::Agent,
        })
        .unwrap();
    assert_eq!(d1.id, d2.id);
    assert_eq!(d1.stage, SpecStage::Draft);

    // Agent cannot confirm or accept
    assert!(matches!(
        svc.confirm(&d1.id, d1.revision, Actor::Agent),
        Err(CodialError::ReadOnly(_))
    ));

    // Human confirms; editing docs resets to Draft
    let confirmed = svc.confirm(&d1.id, d1.revision, Actor::Human).unwrap();
    assert_eq!(confirmed.stage, SpecStage::Confirmed);

    // Stale revision rejected
    assert!(matches!(
        svc.update_docs(UpdateDocsInput {
            spec_id: d1.id.clone(),
            expected_revision: d1.revision,
            requirements_md: req_md.into(),
            dev_md: dev_md.clone(),
            extra_docs: vec![],
            actor: Actor::Human,
        }),
        Err(CodialError::Conflict(_))
    ));

    let redrafted = svc
        .update_docs(UpdateDocsInput {
            spec_id: d1.id.clone(),
            expected_revision: confirmed.revision,
            requirements_md: "# 需求\n- AC1 更新后\n".into(),
            dev_md,
            extra_docs: vec![],
            actor: Actor::Human,
        })
        .unwrap();
    assert_eq!(redrafted.stage, SpecStage::Draft);

    // Re-confirm -> start -> evidence -> human accept -> human archive
    let c2 = svc
        .confirm(&d1.id, redrafted.revision, Actor::Human)
        .unwrap();
    let started = svc.start_task(&d1.id, "T1", c2.revision).unwrap();
    let evidenced = svc
        .record_evidence(
            &d1.id,
            "T1",
            "cargo test passed",
            Actor::Human,
            started.revision,
        )
        .unwrap();
    assert!(matches!(
        svc.accept(&d1.id, evidenced.revision, Actor::Agent),
        Err(CodialError::ReadOnly(_))
    ));
    let accepted = svc
        .accept(&d1.id, evidenced.revision, Actor::Human)
        .unwrap();
    assert_eq!(accepted.stage, SpecStage::Accepted);
    let archived = svc
        .archive(&d1.id, accepted.revision, Actor::Human)
        .unwrap();
    assert_eq!(archived.stage, SpecStage::Archived);

    // External mirror edit detection & restore
    let mirror = dir
        .path()
        .join(".codial")
        .join("specs")
        .join(d1.id.as_str())
        .join("requirements.md");
    fs::write(&mirror, "external edit").unwrap();
    let drifts = svc.check_mirror_drift(&d1.id).unwrap();
    assert_eq!(drifts.len(), 1);
    assert_eq!(drifts[0].disk_content, "external edit");
    svc.restore_mirror(&d1.id).unwrap();
    assert!(svc.check_mirror_drift(&d1.id).unwrap().is_empty());
}
