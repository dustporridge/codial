use codial_classifier::{snapshot_store::ProjectSourceSpec, source_index_store};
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
