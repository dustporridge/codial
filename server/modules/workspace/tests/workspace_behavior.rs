use codial_foundation::{CodialError, Revision};
use codial_workspace::{CreateEmptyProjectInput, RegisterProjectInput, WorkspaceService};
use std::fs;

#[test]
fn empty_workspace_init_and_readonly_open() {
    let dir = tempfile::tempdir().unwrap();

    // Read-only open on uninitialized dir must fail and never create `.codial`
    assert!(matches!(
        WorkspaceService::open(dir.path(), true),
        Err(CodialError::NotFound(_))
    ));
    assert!(!dir.path().join(".codial").exists());

    let (svc, info) = WorkspaceService::init(dir.path(), Some("demo")).unwrap();
    assert_eq!(info.name, "demo");
    assert_eq!(info.revision, Revision(1));
    assert!(svc.list_projects().unwrap().is_empty());

    let (ro_svc, ro_info) = WorkspaceService::open(dir.path(), true).unwrap();
    assert_eq!(ro_info.workspace_id, info.workspace_id);
    assert!(matches!(
        ro_svc.rename("nope", ro_info.revision),
        Err(CodialError::ReadOnly(_))
    ));
}

#[test]
fn rejects_legacy_and_unknown_non_empty_dot_codial() {
    let legacy = tempfile::tempdir().unwrap();
    fs::create_dir_all(legacy.path().join("codial")).unwrap();
    fs::write(legacy.path().join("codial/workspace.json"), "{}").unwrap();
    assert!(matches!(
        WorkspaceService::init(legacy.path(), Some("x")),
        Err(CodialError::Conflict(_))
    ));
    // Legacy file untouched
    assert!(legacy.path().join("codial/workspace.json").exists());

    let unknown = tempfile::tempdir().unwrap();
    fs::create_dir_all(unknown.path().join(".codial")).unwrap();
    fs::write(unknown.path().join(".codial/random.txt"), "keep").unwrap();
    assert!(matches!(
        WorkspaceService::init(unknown.path(), Some("x")),
        Err(CodialError::Conflict(_))
    ));
    assert_eq!(
        fs::read_to_string(unknown.path().join(".codial/random.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn duplicate_path_same_name_recreate_illegal_subdir_conflict_and_preserve_source() {
    let ws_dir = tempfile::tempdir().unwrap();
    let (svc, info) = WorkspaceService::init(ws_dir.path(), Some("ws")).unwrap();

    let proj_dir = ws_dir.path().join("backend");
    fs::create_dir_all(&proj_dir).unwrap();
    let src_file = proj_dir.join("Main.java");
    fs::write(&src_file, "class Main {}").unwrap();

    // Register first time
    let (p1, rev2) = svc
        .register_project(RegisterProjectInput {
            path: proj_dir.clone(),
            name: None,
            stacks: vec!["java".into()],
            expected_revision: info.revision,
        })
        .unwrap();
    assert_eq!(p1.id.as_str(), "backend");

    // Duplicate canonical path rejected
    assert!(matches!(
        svc.register_project(RegisterProjectInput {
            path: proj_dir.clone(),
            name: Some("alias".into()),
            stacks: vec!["java".into()],
            expected_revision: rev2,
        }),
        Err(CodialError::Conflict(_))
    ));

    // Stale revision rejected (concurrent write protection)
    let other_dir = ws_dir.path().join("frontend");
    fs::create_dir_all(&other_dir).unwrap();
    assert!(matches!(
        svc.register_project(RegisterProjectInput {
            path: other_dir.clone(),
            name: None,
            stacks: vec![],
            expected_revision: info.revision, // stale
        }),
        Err(CodialError::Conflict(_))
    ));

    // Illegal empty project names rejected
    for bad in ["", "codial", ".codial", ".git", "a/b", "../x", "foo."] {
        assert!(matches!(
            svc.create_empty_project(CreateEmptyProjectInput {
                name: bad.into(),
                expected_revision: rev2,
            }),
            Err(CodialError::InvalidInput(_))
        ));
    }

    // Remove project: must NOT delete source directory or files
    let rev3 = svc.remove_project(&p1.id, rev2).unwrap();
    assert!(src_file.exists());
    assert!(svc.list_projects().unwrap().is_empty());

    // Re-registering same directory/name produces a brand-new ProjectId
    let (p2, _rev4) = svc
        .register_project(RegisterProjectInput {
            path: proj_dir,
            name: None,
            stacks: vec!["java".into()],
            expected_revision: rev3,
        })
        .unwrap();
    assert_ne!(p2.id, p1.id);
    assert_eq!(p2.id.as_str(), "backend-2");
}
