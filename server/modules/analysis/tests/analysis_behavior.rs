use codial_analysis::{
    AnalysisService, ProjectScanRequest, ReviewAuthor, ReviewSubmission, ReviewTarget,
};
use codial_engine::model::{Layer, ProfileSelection, Role};
use codial_foundation::{sqlite::open_rw, CodialError, ProjectId};
use std::fs;

#[test]
fn cold_warm_scan_corrupt_cache_recovery_human_lock_and_undo() {
    let ws = tempfile::tempdir().unwrap();
    let db_path = ws.path().join(".codial").join("state.sqlite3");
    let proj = ws.path().join("demo");
    fs::create_dir_all(&proj).unwrap();
    fs::write(
        proj.join("OrderService.java"),
        "package demo;\npublic class OrderService { public void run() {} }\n",
    )
    .unwrap();

    let svc = AnalysisService::new(&db_path, false).unwrap();
    let req = ProjectScanRequest {
        project_id: ProjectId::new("demo"),
        absolute_path: proj.clone(),
        stacks: vec!["java".into()],
        profiles: ProfileSelection::default(),
        selected_stacks: vec![],
        source_identity: "demo:v1".into(),
    };

    // 1. Cold scan
    let r1 = svc.scan_project(&req).unwrap();
    assert_eq!(r1.analysis.units.len(), 1);
    assert_eq!(r1.analysis.reused, 0);

    // 2. Warm scan reuses file facts
    let r2 = svc.scan_project(&req).unwrap();
    assert_eq!(r2.analysis.reused, 1);

    // 3. Corrupted cache row recovers cleanly on rescan
    {
        let conn = open_rw(&db_path).unwrap();
        conn.execute(
            "UPDATE analysis_file_facts SET body_json = '{corrupt' WHERE project_id = 'demo'",
            [],
        )
        .unwrap();
    }
    let r3 = svc.scan_project(&req).unwrap();
    assert_eq!(r3.analysis.units.len(), 1);
    assert_eq!(r3.analysis.reused, 0);

    // 4. Failed scan (missing dir) preserves previous snapshot
    let bad_req = ProjectScanRequest {
        absolute_path: ws.path().join("missing"),
        ..req.clone()
    };
    assert!(matches!(
        svc.scan_project(&bad_req),
        Err(CodialError::InvalidInput(_))
    ));
    let (_, raw_after_fail) = svc.raw_analyses().unwrap();
    assert_eq!(raw_after_fail.len(), 1);
    assert_eq!(raw_after_fail[0].1.units.len(), 1);

    // 5. Submit Human review; verify raw static facts stay unpolluted & Agent cannot override Human
    let view = svc.effective_view().unwrap();
    let unit = &view.units[0];
    let target = ReviewTarget {
        unit_id: unit.unit.id.clone(),
        method: None,
    };
    let (_, rev_after_human) = svc
        .submit_review(ReviewSubmission {
            target: target.clone(),
            role: Role::Component {
                layer: Layer::Function,
            },
            author: ReviewAuthor::Human,
            reason: "confirmed service".into(),
            confidence: 1.0,
            evidence: vec![],
            expected_fingerprint: unit.fingerprint.clone(),
            expected_revision: view.revision,
        })
        .unwrap();

    // Agent attempt must be rejected by human lock
    assert!(matches!(
        svc.submit_review(ReviewSubmission {
            target: target.clone(),
            role: Role::Support,
            author: ReviewAuthor::Agent,
            reason: "agent guess".into(),
            confidence: 0.7,
            evidence: vec![],
            expected_fingerprint: unit.fingerprint.clone(),
            expected_revision: rev_after_human,
        }),
        Err(CodialError::Conflict(_))
    ));

    // Rescan does not pollute raw facts and preserves effective Human role
    let _r4 = svc.scan_project(&req).unwrap();
    let view2 = svc.effective_view().unwrap();
    assert_eq!(
        view2.units[0].effective_role,
        Role::Component {
            layer: Layer::Function
        }
    );
    assert!(view2.units[0].locked_by_human);
    assert_eq!(view2.units[0].unit.role, r1.analysis.units[0].role);

    // Undo restores static role
    svc.undo_review(&target, view2.revision).unwrap();
    let view3 = svc.effective_view().unwrap();
    assert!(!view3.units[0].locked_by_human);
    assert_eq!(view3.units[0].effective_role, r1.analysis.units[0].role);
}
