//! One evidence gate for classification proposals. Only review owns writes and locks.
use crate::review::Decision;
use crate::incremental::fingerprint::Evidence;
use crate::{
    model::records::{items, method_key},
    review::ReviewIssue,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy, Debug)]
pub enum Producer<'a> {
    Manual,
    ExternalAgent,
    ExpertModel { version: &'a str },
}
pub struct ProposalIndex<'a> {
    units: HashMap<&'a str, &'a Value>,
    related: HashSet<(&'a str, &'a str)>,
    evidence: Evidence<'a>,
    fingerprints: HashMap<&'a str, String>,
}
impl<'a> ProposalIndex<'a> {
    pub fn new(data: &'a Value) -> Self {
        let mut related = HashSet::new();
        {
            for key in ["links", "methodEdges"] {
                for edge in items(data, key) {
                    let endpoint = |field: &str| {
                        let id = edge[field].as_str()?;
                        if key == "methodEdges" {
                            Some(id.rsplit_once('#')?.0)
                        } else {
                            Some(id)
                        }
                    };
                    if let (Some(a), Some(b)) = (endpoint("from"), endpoint("to")) {
                        related.insert((a, b));
                    }
                }
            }
        }
        let units: HashMap<_, _> = items(data, "units")
            .iter()
            .filter_map(|u| Some((u["id"].as_str()?, u)))
            .collect();
        Self {
            units,
            related,
            evidence: Evidence::new(data),
            fingerprints: HashMap::new(),
        }
    }
    pub fn validate(&mut self, d: &Decision, index: usize, producer: Producer) -> Result<String> {
        let issue = |index: usize, field: &str, code| {
            ReviewIssue(
                code,
                format!("decisions[{index}].{field}"),
                "codial_unit_digest",
            )
        };
        if let Producer::ExpertModel { version } = producer {
            ensure!(!version.trim().is_empty(), "模型提案缺少版本");
        }
        let automated = !matches!(producer, Producer::Manual);
        ensure!(
            d.valid(),
            issue(index, "role", "invalid_role_or_confidence")
        );
        if automated {
            ensure!(
                d.fingerprint
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()),
                issue(index, "fingerprint", "missing_fingerprint")
            );
            ensure!(
                d.extra
                    .get("reason")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty()),
                issue(index, "reason", "missing_reason")
            );
        }
        let (id, &u) = self
            .units
            .get_key_value(d.target.unit_id.as_str())
            .with_context(|| issue(index, "target.unitId", "unknown_unit"))?;
        if automated {
            validate_classification_evidence(d, index, u, &self.units, &self.related).map_err(
                |e| {
                    if e.is::<ReviewIssue>() {
                        e
                    } else {
                        e.context(issue(index, "evidence", "invalid_evidence"))
                    }
                },
            )?;
        }
        if let Some(name) = &d.target.method {
            if d.role["category"] != "component" {
                return Err(anyhow::anyhow!("方法分类必须指定层级").context(issue(
                    index,
                    "role",
                    "invalid_method_role",
                )));
            }
            if items(u, "methods")
                .iter()
                .filter(|m| method_key(m) == name)
                .count()
                != 1
            {
                return Err(
                    anyhow::anyhow!("未找到唯一方法，重载方法请使用含参数类型的完整标识")
                        .context(issue(index, "target.method", "invalid_method_key")),
                );
            }
        }
        let fp = self
            .fingerprints
            .entry(*id)
            .or_insert_with(|| self.evidence.write_guard(u))
            .clone();
        if d.stale(&fp) {
            return Err(anyhow::anyhow!("分类依据已变化，请重新复核").context(issue(
                index,
                "fingerprint",
                "stale_fingerprint",
            )));
        }

        Ok(fp)
    }
}
pub const CLASSIFY_EVIDENCE_KINDS: &[&str] = &["unit", "method", "table"];

/// Validate the typed field; serde only puts unknown fields (e.g. reason) in extra.
fn validate_classification_evidence(
    decision: &Decision,
    index: usize,
    target: &Value,
    units: &HashMap<&str, &Value>,
    related: &HashSet<(&str, &str)>,
) -> Result<()> {
    let local_unit = |id: &str| {
        units
            .get(id)
            .filter(|unit| unit["projectId"] == target["projectId"])
    };
    ensure!(
        !decision.evidence.is_empty(),
        "decisions[{index}].evidence 不能为空，请引用队列中的 evidenceRef"
    );
    for (n, ev) in decision.evidence.iter().enumerate() {
        let path = format!("decisions[{index}].evidence[{n}]");
        let kind = ev["kind"].as_str().unwrap_or_default();
        let id = ev["id"].as_str().unwrap_or_default();
        ensure!(
            ev.as_object().is_some_and(|obj| obj.len() == 2)
                && !kind.trim().is_empty()
                && !id.trim().is_empty(),
            "{path} 仅接受非空字符串 kind 和 id，请使用队列中的 evidenceRef"
        );
        let referenced = match kind {
            "unit" => Some(id),
            "method" => id.rsplit_once('#').map(|(uid, _)| uid),
            _ => None,
        };
        if let Some(other) =
            referenced.filter(|uid| *uid != decision.target.unit_id && local_unit(uid).is_some())
        {
            let current = decision.target.unit_id.as_str();
            if !related.contains(&(current, other)) && !related.contains(&(other, current)) {
                return Err(anyhow::anyhow!(
                    "{path} 引用与目标没有直接关系，请提供自身或相邻单元的证据"
                )
                .context(ReviewIssue(
                    "unrelated_evidence",
                    path,
                    "codial_unit_digest",
                )));
            }
        }
        let valid = match kind {
            "unit" => local_unit(id).is_some(),
            "method" => id.rsplit_once('#').is_some_and(|(uid, key)| {
                !key.is_empty()
                    && local_unit(uid).is_some_and(|unit| {
                        items(unit, "methods")
                            .iter()
                            .filter(|m| method_key(m) == key)
                            .count()
                            == 1
                    })
            }),
            "table" => {
                items(target, "tables")
                    .iter()
                    .chain(
                        items(target, "methods")
                            .iter()
                            .flat_map(|m| items(m, "tables")),
                    )
                    .any(|t| t["key"] == id)
                    || items(target, "exitPoints")
                        .iter()
                        .any(|ep| ep["kind"] == "table" && ep["target"] == id)
            }
            _ => bail!(
                "{path}.kind 不支持 {kind}，可选 {}",
                CLASSIFY_EVIDENCE_KINDS.join(" / ")
            ),
        };
        ensure!(valid,"{path} 无法核验 {kind} 引用 {id}，请使用同工程的 unitId、unitId#完整方法键或目标单元的表键");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn model_and_agent_require_the_same_current_local_evidence() {
        let data = json!({"units":[{"id":"x","projectId":"p"},{"id":"y","projectId":"p"}]});
        let fp = crate::review::fingerprint(&data["units"][0]);
        let mut index = ProposalIndex::new(&data);
        let candidate: Decision = serde_json::from_value(json!({
            "target":{"unitId":"x"},"role":{"category":"support"},
            "confidence":0.8,"step":"classify","source":"agent","reason":"verified",
            "fingerprint":fp,"evidence":[{"kind":"unit","id":"x"}]
        }))
        .unwrap();
        assert!(index
            .validate(&candidate, 0, Producer::ExpertModel { version: "" })
            .is_err());
        for producer in [
            Producer::ExternalAgent,
            Producer::ExpertModel { version: "one" },
        ] {
            assert_eq!(index.validate(&candidate, 0, producer).unwrap(), fp);
            let mut bad = candidate.clone();
            bad.evidence[0]["id"] = json!("y");
            assert!(index.validate(&bad, 0, producer).is_err());
            bad = candidate.clone();
            bad.fingerprint = Some("old".into());
            assert!(index.validate(&bad, 0, producer).is_err());
            bad.evidence.clear();
            assert!(index.validate(&bad, 0, producer).is_err());
        }
    }
}
