use codial_classifier::storage::{snapshot::ProjectSourceSpec, source_index as source_index_store};
use codial_shared::sqlite::open_rw;
#[test]
fn absent_index_is_a_cache_miss() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let spec = ProjectSourceSpec {
        id: "sample".into(),
        source_key: "source".into(),
    };
    assert!(source_index_store::load(root.path(), &spec)?
        .files
        .is_empty());
    let db = open_rw(&root.path().join(".codial/state.sqlite3"))?;
    db.execute_batch("CREATE TABLE unrelated(id TEXT)")?;
    assert!(source_index_store::load(root.path(), &spec)?
        .files
        .is_empty());
    Ok(())
}

#[test]
fn watcher_tracks_registered_inputs_and_ignores_generated_files() -> anyhow::Result<()> {
    use codial_classifier::source_stamp;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut stamp = source_stamp(root)?;
    for file in [
        "a.java",
        "b.py",
        "c.vue",
        "d.ts",
        "e.jsx",
        "pom.xml",
        "package.json",
        "requirements.txt",
        "application.yml",
        "mapper.xml",
    ] {
        std::fs::write(root.join(file), "")?;
        let next = source_stamp(root)?;
        assert_ne!(stamp, next, "missing {file}");
        stamp = next;
    }
    for file in ["ignored.d.ts", "ignored.min.js", "readme.md"] {
        std::fs::write(root.join(file), "")?;
        assert_eq!(stamp, source_stamp(root)?, "unexpected {file}");
    }
    Ok(())
}
