mod read;
pub mod reviews;
pub mod snapshot;
pub mod source_index;
pub use read::{cached_units, load};

use anyhow::Result;
use codial_shared::sqlite::rusqlite::Connection;
fn has(db: &Connection, name: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )?)
}
