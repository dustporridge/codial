use codial_found::{config::WorkspaceConfig, registration};
use std::fs;

#[test]
fn empty_read_only_reopen_and_conflicting_writers() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let cfg = WorkspaceConfig {
        name: "demo".into(),
        projects: vec![],
        extra: Default::default(),
    };
    assert!(registration::read(root).is_err());
    assert!(!root.join(".codial").exists());
    registration::create(root, &cfg)?;
    let mut next = registration::read(root)?;
    next.name = "changed".into();
    registration::save(root, &cfg, &next)?;
    assert!(registration::save(root, &cfg, &cfg).is_err());
    assert_eq!(registration::read(root)?, next);
    assert!(registration::create(root, &cfg).is_err());
    Ok(())
}

#[test]
fn never_overwrite_unknown_workspace_data() -> anyhow::Result<()> {
    for name in ["codial/workspace.json", ".codial/unknown"] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, "existing")?;
        let cfg = WorkspaceConfig {
            name: "demo".into(),
            projects: vec![],
            extra: Default::default(),
        };
        assert!(registration::create(dir.path(), &cfg).is_err());
        assert_eq!(fs::read_to_string(path)?, "existing");
        assert!(!dir.path().join(".codial/state.sqlite3").exists());
    }
    Ok(())
}

#[test]
fn invalid_legacy_workspace_is_not_reinitialized() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("codial"))?;
    fs::create_dir(root.join(".codial"))?;
    let defaults = WorkspaceConfig {
        name: "new".into(),
        projects: vec![],
        extra: Default::default(),
    };
    let file = root.join("codial/workspace.json");
    for raw in ["invalid", r#"{"name":"demo","version":2,"projects":[]}"#] {
        fs::write(&file, raw)?;
        assert!(registration::initialize(root, &defaults).is_err());
        assert_eq!(fs::read_to_string(&file)?, raw);
        assert!(!root.join(".codial/state.sqlite3").exists());
    }
    fs::write(file, r#"{"name":"demo","version":1,"projects":[]}"#)?;
    fs::write(root.join(".codial/.spec.lock"), "unknown")?;
    assert!(registration::initialize(root, &defaults).is_err());
    assert!(!root.join(".codial/state.sqlite3").exists());
    Ok(())
}
