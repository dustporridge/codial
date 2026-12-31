//! Projected ownership checks shared by status and planning contexts.
use super::text;
use crate::model::records::items;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

pub(crate) type Owners<'a> = HashMap<(&'a str, &'a str), (&'a Value, &'a Value)>;

pub(crate) fn owners(facts: &Value) -> Owners<'_> {
    let mut out = Owners::new();
    for module in items(&facts["domains"], "domains") {
        for link in items(module, "chainIds") {
            if link["belong"] != "secondary" {
                out.entry((text(module, "projectId"), text(link, "chainId")))
                    .or_insert((module, link));
            }
        }
    }
    out
}

pub(crate) enum Assignment {
    Unassigned,
    Inherited,
    Confirmed,
    Drifted,
    Changed { locked: bool },
}

pub(crate) fn assignment(owner: Option<&(&Value, &Value)>, chain: &Value) -> Assignment {
    match owner {
        None => Assignment::Unassigned,
        Some((m, _)) if text(m, "id").starts_with("auto:") => Assignment::Unassigned,
        Some((m, link))
            if link["boundaryFp"].is_string() && link["boundaryFp"] != chain["boundaryFp"] =>
        {
            Assignment::Changed {
                locked: m["confirmedBy"] != "agent" || m["locked"] == true,
            }
        }
        Some((_, link)) if link["inherited"] == true || link["inheritedFrom"].is_string() => {
            Assignment::Inherited
        }
        Some((_, link))
            if link["topologyFp"].is_string() && link["topologyFp"] != chain["topologyFp"] =>
        {
            Assignment::Drifted
        }
        Some(_) => Assignment::Confirmed,
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleChanges {
    pub total_chains: usize,
    pub confirmed_chains: usize,
    pub auto_inherited_chains: usize,
    pub unassigned_chains: usize,
    pub stale_module_chains: usize,
    pub cleanup_pending: usize,
    pub drifted_chains: usize,
    pub changed_chains: usize,
    pub confirmed_modules: usize,
    pub auto_modules: usize,
    pub human_pending: usize,
    pub pending: usize,
}
