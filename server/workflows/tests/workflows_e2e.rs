use codial_foundation::{CodialError, NodeRef};
use codial_knowledge::ProposalStatus;
use codial_spec::{canonical_task_example, Actor, CreateDraftInput, SpecStage};
use codial_workflows::{
    analysis_sync,
    project_import::{import_project, ImportProjectRequest},
    project_remove::remove_project,
    spec_planning::create_validated_draft,
    spec_progress::accept_spec_and_propose_knowledge,
    WorkspaceServices,
};
use std::fs;

#[test]
fn end_to_end_import_sync_spec_accept_propose_remove_and_optimistic_conflict() {
    let ws_dir = tempfile::tempdir().unwrap();
    let svcs = WorkspaceServices::init(ws_dir.path(), Some("e2e")).unwrap();

    let proj_dir = ws_dir.path().join("backend");
    fs::create_dir_all(&proj_dir).unwrap();
    fs::write(
        proj_dir.join("OrderController.java"),
        "@RestController\npublic class OrderController { @GetMapping(\"/orders\") public void list() {} }\n",
    )
    .unwrap();

    let rev0 = svcs.workspace.info().unwrap().revision;
    let imported = import_project(
        &svcs,
        ImportProjectRequest {
            path: proj_dir.clone(),
            name: Some("backend".into()),
            stacks: None,
            scan_immediately: true,
            expected_revision: rev0,
        },
    )
    .unwrap();
    assert_eq!(imported.project.id.as_str(), "backend");

    // Simulated concurrent writer (e.g. HTTP & MCP writing same revision): second writer gets Conflict
    let proj2 = ws_dir.path().join("frontend");
    fs::create_dir_all(&proj2).unwrap();
    let rev_shared = svcs.workspace.info().unwrap().revision;
    let _ok = import_project(
        &svcs,
        ImportProjectRequest {
            path: proj2,
            name: Some("frontend".into()),
            stacks: None,
            scan_immediately: false,
            expected_revision: rev_shared,
        },
    )
    .unwrap();
    let proj3 = ws_dir.path().join("quantor");
    fs::create_dir_all(&proj3).unwrap();
    assert!(matches!(
        import_project(
            &svcs,
            ImportProjectRequest {
                path: proj3,
                name: Some("quantor".into()),
                stacks: None,
                scan_immediately: false,
                expected_revision: rev_shared, // stale!
            },
        ),
        Err(CodialError::Conflict(_))
    ));

    // Create Spec bound to backend project, confirm, record evidence, accept -> generates knowledge proposal
    let spec = create_validated_draft(
        &svcs,
        CreateDraftInput {
            title: "Order v2".into(),
            nodes: vec![NodeRef::Project {
                project_id: imported.project.id.clone(),
            }],
            requirements_md: "# 需求\n- AC1 列表查询\n".into(),
            dev_md: format!("# 开发\n{}\n", canonical_task_example()),
            extra_docs: vec![],
            idempotency_key: Some("k1".into()),
            actor: Actor::Human,
        },
    )
    .unwrap();
    let spec = svcs
        .spec
        .confirm(&spec.id, spec.revision, Actor::Human)
        .unwrap();
    let spec = svcs.spec.start_task(&spec.id, "T1", spec.revision).unwrap();
    let spec = svcs
        .spec
        .record_evidence(&spec.id, "T1", "ok", Actor::Human, spec.revision)
        .unwrap();

    // Agent cannot accept
    assert!(matches!(
        accept_spec_and_propose_knowledge(&svcs, &spec.id, spec.revision, Actor::Agent, "f1"),
        Err(CodialError::ReadOnly(_))
    ));

    let outcome =
        accept_spec_and_propose_knowledge(&svcs, &spec.id, spec.revision, Actor::Human, "f1")
            .unwrap();
    assert_eq!(outcome.spec.stage, SpecStage::Accepted);
    assert_eq!(outcome.proposals.len(), 1);

    // Rejecting proposal does NOT revoke accepted Spec
    let rejected = svcs
        .knowledge
        .reject_proposal(&outcome.proposals[0].id)
        .unwrap();
    assert_eq!(rejected.status, ProposalStatus::Rejected);
    assert_eq!(svcs.spec.get(&spec.id).unwrap().stage, SpecStage::Accepted);

    // Remove backend project atomically: marks Spec node invalid, purges analysis, preserves source files
    let cur_rev = svcs.workspace.info().unwrap().revision;
    remove_project(&svcs, &imported.project.id, cur_rev).unwrap();
    assert!(proj_dir.join("OrderController.java").exists());
    let spec_after = svcs.spec.get(&spec.id).unwrap();
    assert!(spec_after.nodes[0].invalid);
    let snap = analysis_sync::read_snapshot(&svcs).unwrap();
    assert_eq!(snap.facts["units"].as_array().unwrap().len(), 0);
}
