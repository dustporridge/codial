use crate::i18n::{t, t_with};
use serde_json::Value;

#[derive(Default)]
pub(super) struct SyncBadge {
    known: bool,
    units: usize,
    chains: usize,
    domains: Option<usize>,
    manual: usize,
    reused: usize,
    inherited: usize,
    drifted: usize,
    missing: usize,
}

fn count(v: &Value) -> usize {
    v.as_u64().unwrap_or_default() as usize
}

impl SyncBadge {
    pub(super) fn workspace(state: &Value) -> Self {
        let s = &state["summary"];
        Self {
            known: s.is_object(),
            units: count(&s["l1Pending"]),
            chains: count(&s["l3Pending"]),
            domains: Some(count(&s["l5Pending"])),
            manual: count(&s["humanPending"]),
            reused: count(&s["l1Reused"]),
            inherited: count(&s["l1Inherited"]) + count(&s["l3AutoInherited"]),
            drifted: count(&s["l3Drifted"]),
            missing: count(&s["orphanDecisions"]) + count(&s["staleModuleChains"]),
        }
    }

    pub(super) fn project(state: &Value, id: &str) -> Self {
        let Some(p) = state["projects"]
            .as_array()
            .and_then(|arr| arr.iter().find(|p| p["projectId"] == id))
        else {
            return Self::default();
        };
        let (u, c) = (&p["l1"], &p["l3"]);
        Self {
            known: true,
            units: count(&u["pending"]),
            chains: count(&c["pending"]),
            domains: None,
            manual: count(&u["humanPending"]) + count(&c["humanPending"]),
            reused: count(&u["reusedDecisions"]),
            inherited: count(&u["inheritedDecisions"]) + count(&c["autoInheritedChains"]),
            drifted: count(&c["driftedChains"]),
            missing: count(&u["orphanDecisions"]) + count(&c["staleModuleChains"]),
        }
    }

    pub(super) fn pending(&self) -> usize {
        self.units + self.chains + self.domains.unwrap_or_default()
    }

    pub(super) fn label(&self) -> Option<String> {
        match (self.pending(), self.manual) {
            (0, 0) => None,
            (0, _) => Some("!".into()),
            (n, 0) => Some(n.to_string()),
            (n, _) => Some(format!("{n} !")),
        }
    }

    pub(super) fn tooltip(&self) -> String {
        if !self.known {
            return t("sync-unavailable");
        }
        let mut lines = vec![t_with(
            "sync-pending",
            &[
                ("units", self.units.to_string()),
                ("chains", self.chains.to_string()),
            ],
        )];
        if let Some(n) = self.domains {
            lines[0].push_str(&format!(
                " · {}",
                t_with("sync-domains", &[("count", n.to_string())])
            ));
        }
        lines.push(t_with(
            "sync-reuse",
            &[
                ("reused", self.reused.to_string()),
                ("inherited", self.inherited.to_string()),
                ("drifted", self.drifted.to_string()),
            ],
        ));
        if self.manual > 0 {
            lines.push(t_with("sync-manual", &[("count", self.manual.to_string())]));
        }
        if self.missing > 0 {
            lines.push(t_with(
                "sync-missing",
                &[("count", self.missing.to_string())],
            ));
        }
        if self.pending() > 0 {
            lines.push(t("sync-hint"));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn human_and_diagnostic_counts_do_not_inflate_slash_tasks() {
        let state = json!({"summary":{"l1Pending":2,"l3Pending":1,"l5Pending":3,"humanPending":7,"l3Drifted":8,"l1Reused":9},
            "projects":[{"projectId":"p","l1":{"humanPending":1},"l3":{"autoInheritedChains":4}}]});
        let wb = SyncBadge::workspace(&state);
        assert_eq!(wb.pending(), 6);
        assert_eq!(wb.label().as_deref(), Some("6 !"));
        let p = SyncBadge::project(&state, "p");
        assert_eq!(p.pending(), 0);
        assert_eq!(p.label().as_deref(), Some("!"));
        assert_eq!(SyncBadge::project(&state, "other").label(), None);
    }
}
