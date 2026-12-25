use crate::model::CodeUnit;
/// Advance only for changes to derived graph semantics; no file syntax invalidation.
pub const GRAPH_REVISION: &str = "codial-graph-8";
pub fn signature(units: &[CodeUnit]) -> String {
    let mut digest = blake3::Hasher::new();
    digest.update(GRAPH_REVISION.as_bytes());
    for unit in units {
        for point in &unit.exit_points {
            digest.update(point.id.as_bytes());
            digest.update(point.file.as_bytes());
            digest.update(&(point.line as u64).to_le_bytes());
        }
        if let Some(driver) = crate::analysis::registry::language(&unit.stack) {
            if driver.binding_revision() != 1 {
                digest.update(&driver.binding_revision().to_le_bytes());
            }
            for framework in crate::analysis::registry::FRAMEWORKS
                .iter()
                .filter(|f| f.language() == driver.id())
            {
                framework.signature_inputs(unit, &mut digest);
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
