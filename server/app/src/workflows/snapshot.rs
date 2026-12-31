//! Only a static snapshot may be persisted. Projection consumes it, so
//! effective roles cannot be written back through this API.
use super::Workspace;
use anyhow::Result;
use codial_classifier::review::Reviews;
use serde_json::Value;
use std::collections::BTreeMap;
#[derive(Clone)]
pub(crate) struct StaticSnapshot(Value);
impl StaticSnapshot {
    pub(crate) fn new(data: Value) -> Self {
        Self(data)
    }
    pub(crate) fn persist(
        &self,
        ws: &Workspace,
        previous: &codial_found::config::WorkspaceConfig,
        signatures: &BTreeMap<String, String>,
        indexes: &BTreeMap<String, codial_classifier::model::ProjectIndex>,
        reviews: Option<&Reviews>,
    ) -> Result<()> {
        super::commit(
            &ws.root, &self.0, &ws.config, previous, signatures, indexes, reviews,
        )
    }
    pub(crate) fn project(self, ws: &Workspace, reviews: &Reviews) -> Result<Value> {
        let mut view = self.0;
        codial_classifier::review::apply_overlay(&mut view, reviews)?;
        super::review_ops::project_feedback(&mut view,ws,reviews);
        super::derive_views(&mut view, &ws.config);
        Ok(view)
    }
}
