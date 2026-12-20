use codial_domain::analysis::CodeUnit;
/// Advance only for changes to derived graph semantics; no file syntax invalidation.
pub const GRAPH_REVISION: &str = "codial-graph-7";
pub fn signature(units: &[CodeUnit]) -> String {
    let mut digest = blake3::Hasher::new();
    digest.update(GRAPH_REVISION.as_bytes());
    for unit in units {
        for point in &unit.exit_points {
            digest.update(point.id.as_bytes());
            digest.update(point.file.as_bytes());
            digest.update(&(point.line as u64).to_le_bytes());
        }
        for m in &unit.methods {
            for t in m.tables.iter().filter(|t| t.via == "mybatis") {
                digest.update(m.key().as_bytes());
                digest.update(&[0]);
                digest.update(t.key.as_bytes());
                digest.update(&[0]);
            }
        }
        for t in &unit.tables {
            digest.update(t.key.as_bytes());
            digest.update(&[0]);
        }
        digest.update(&unit.signals.server_port.unwrap_or_default().to_le_bytes());
        for s in [&unit.id, &unit.file, &unit.source_hash] {
            digest.update(&(s.len() as u64).to_le_bytes());
            digest.update(s.as_bytes());
        }
    }
    digest.finalize().to_hex().to_string()
}
