//! Only a static snapshot may be persisted. Projection consumes it, so
//! effective roles cannot be written back through this API.
use crate::Workspace;
use anyhow::Result;
use codial_domain::review::Reviews;
use serde_json::Value;
use std::collections::BTreeMap;
pub(crate) struct StaticSnapshot(Value);
impl StaticSnapshot {
    pub(crate) fn new(data: Value) -> Self {
        Self(data)
    }
    pub(crate) fn persist(
        &self,
        ws: &Workspace,
        signatures: &BTreeMap<String, String>,
        indexes: &BTreeMap<String, codial_domain::analysis::ProjectIndex>,
    ) -> Result<()> {
        ws.repo
            .commit(&ws.root, &self.0, &ws.config, signatures, indexes)
    }
    pub(crate) fn project(mut self, ws: &Workspace, reviews: &Reviews) -> Result<Value> {
        crate::review::overlay(&mut self.0, reviews)?;
        crate::views::derive(&mut self.0, &ws.config);
        Ok(self.0)
    }
}
