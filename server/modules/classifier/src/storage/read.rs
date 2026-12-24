use crate::{
    model::{CodeUnit, UnitCache},
    storage::snapshot as snapshot_store,
};
use anyhow::Result;
use codial_shared::sqlite::open_ro;
use serde_json::Value;
use std::path::Path;
pub fn cached_units(root: &Path, project_id: &str) -> Result<UnitCache> {
    let mut cache = UnitCache::new();
    let path = codial_shared::sqlite::state_path(root);
    if !path.try_exists()? {
        return Ok(cache);
    }
    let db = open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    if !super::has(&db, "analysis_rows")? {
        return Ok(cache);
    }
    let mut stmt =
        db.prepare("SELECT body FROM analysis_rows WHERE section='units' AND project_id=?")?;
    let rows = stmt.query_map([project_id], |r| r.get::<_, String>(0))?;
    for row in rows {
        if let Ok(unit) = serde_json::from_str::<CodeUnit>(&row?) {
            cache.insert(unit.id.clone(), unit);
        }
    }
    Ok(cache)
}
pub fn load(root: &Path, empty: Value) -> Result<Value> {
    let path = codial_shared::sqlite::state_path(root);
    if !path.try_exists()? {
        return Ok(empty);
    }
    let db = open_ro(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
    if !super::has(&db, "snapshot_meta")? {
        return Ok(empty);
    }
    snapshot_store::load(db)
}
