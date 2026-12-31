//! Read-only, project-scoped index over one scan. No role or naming heuristics.
use crate::query::{items, method_key};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;

struct Site<'a> {
    unit: &'a str,
    caller: Option<String>,
    ordinal: usize,
    call: &'a Value,
}

#[derive(Default)]
pub struct Facts<'a> {
    units: HashMap<&'a str, &'a Value>,
    methods: HashMap<String, Vec<&'a Value>>,
    sites: Vec<Site<'a>>,
    incoming: HashMap<&'a str, Vec<usize>>,
    outgoing: HashMap<String, Vec<usize>>,
    unresolved: Vec<usize>,
    candidate: usize,
    unknown: usize,
    references: Vec<&'a Value>,
}

impl<'a> Facts<'a> {
    pub fn new(data: &'a Value, project: &str) -> Self {
        let mut index = Self::default();
        for u in items(data, "units")
            .iter()
            .filter(|u| u["projectId"] == project)
        {
            let Some(id) = u["id"].as_str() else { continue };
            index.units.insert(id, u);
            index.add_sites(id, None, items(&u["signals"], "setupCalls"));
            for m in items(u, "methods") {
                let key = format!("{id}#{}", method_key(m));
                index.methods.entry(key.clone()).or_default().push(m);
                index.add_sites(id, Some(key), items(m, "calls"));
            }
        }
        index.references = items(data, "links")
            .iter()
            .filter(|l| {
                ["from", "to"].iter().all(|k| {
                    l[*k]
                        .as_str()
                        .is_some_and(|id| index.units.contains_key(id))
                })
            })
            .collect();
        for (i, s) in index.sites.iter().enumerate() {
            if let Some(target) = s.call["resolvedMethodId"].as_str().filter(|id| {
                s.call["resolution"] == "resolved"
                    && index.methods.get(*id).is_some_and(|v| v.len() == 1)
            }) {
                index.incoming.entry(target).or_default().push(i);
            } else {
                match s.call["resolution"].as_str() {
                    Some("candidate") => index.candidate += 1,
                    Some("unresolved") => {}
                    _ => index.unknown += 1,
                }
                index.unresolved.push(i);
            }
        }
        index
    }
    fn add_sites(&mut self, unit: &'a str, caller: Option<String>, calls: &'a [Value]) {
        for (ordinal, call) in calls.iter().enumerate() {
            if let Some(id) = &caller {
                self.outgoing
                    .entry(id.clone())
                    .or_default()
                    .push(self.sites.len());
            }
            self.sites.push(Site {
                unit,
                caller: caller.clone(),
                ordinal,
                call,
            });
        }
    }
    pub fn summary(&self) -> Value {
        json!({"methods":self.methods.values().map(Vec::len).sum::<usize>(),
            "ambiguousMethodIds":self.methods.values().filter(|v|v.len()>1).count(),
            "unitReferences":self.references.len(),"callSites":self.sites.len(),
            "resolved":self.sites.len()-self.unresolved.len(),
            "candidate":self.candidate,
            "unresolved":self.unresolved.len()-self.unknown-self.candidate,"unknown":self.unknown})
    }
    fn page(&self, ids: &[usize], args: &Value) -> Value {
        let offset = (args["offset"].as_u64().unwrap_or(0) as usize).min(ids.len());
        let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
        let end = (offset + limit).min(ids.len());
        let rows:Vec<_>=ids[offset..end].iter().map(|&i|{
            let site=&self.sites[i];
            let c=site.call;
            let resolved_ok = c["resolution"] == "resolved"
                && c["resolvedMethodId"].as_str().is_some_and(|id|self.methods.get(id).is_some_and(|v|v.len()==1));
            let reason = if resolved_ok {
                None
            } else {
                c["reason"].as_str().or_else(|| match c["resolution"].as_str(){
                    Some("candidate")=>Some("multiple_candidates"),
                    Some("unresolved")=>Some("no_unique_static_target"),
                    Some("resolved")=>Some("missing_or_ambiguous_declaration"),
                    _=>Some("missing_resolution")
                })
            };
            let resolution = if resolved_ok {
                "resolved"
            } else if c["resolution"]=="resolved" {
                "unknown"
            } else {
                c["resolution"].as_str().unwrap_or("unknown")
            };
            let candidates = items(c, "candidates");
            json!({"unitId":site.unit,"caller":site.caller,"ordinal":site.ordinal,"trigger":c["trigger"],"line":c["line"],
                "owner":c["owner"],"receiver":c["receiver"],"target":c["target"],"argumentTypes":c["argumentTypes"],
                "resolution":resolution,
                "ruleTrace":crate::diagnostics::call_trace(self.units[site.unit], site.caller.as_deref().and_then(|c|c.rsplit_once('#').map(|(_,k)|k)),site.ordinal,c,resolution),
                "resolvedMethodId":if resolved_ok{&c["resolvedMethodId"]}else{&Value::Null},
                "candidates":candidates,
                "reason":reason})
        }).collect();
        json!({"items":rows,"total":ids.len(),"nextOffset":(end<ids.len()).then_some(end)})
    }
}

pub fn query(data: &Value, args: &Value, unresolved: bool) -> Result<Value> {
    if let Some(expected_snapshot) = args["snapshot"].as_str().filter(|s| !s.is_empty()) {
        let current = data["generatedAt"].as_str().unwrap_or_default();
        if current != expected_snapshot {
            let tool = if unresolved {
                "codial_unresolved_calls"
            } else {
                "codial_method_context"
            };
            return Err(anyhow::anyhow!(
                "快照已更新（{expected_snapshot} -> {current}），请从 offset 0 重新读取"
            )
            .context(crate::review::ReviewIssue(
                "snapshot_changed",
                "snapshot".into(),
                tool,
            )));
        }
    }
    let uid = args["unitId"].as_str().unwrap_or_default();
    let project = if unresolved {
        args["projectId"].as_str()
    } else {
        items(data, "units")
            .iter()
            .find(|u| u["id"] == uid)
            .and_then(|u| u["projectId"].as_str())
    }
    .context("缺少工程或单元")?;
    let facts = Facts::new(data, project);
    let mut out = json!({"projectId":project,"snapshot":data["generatedAt"]});
    if unresolved {
        out["calls"] = facts.page(&facts.unresolved, args);
        out["summary"] = facts.summary();
    } else {
        let key = args["method"].as_str().context("请提供完整方法键")?;
        let id = format!("{uid}#{key}");
        let methods = facts
            .methods
            .get(&id)
            .context("未找到方法，请核对完整方法键")?;
        ensure!(methods.len() == 1, "方法键不唯一");
        let m = methods[0];
        let unit = facts.units[uid];
        out["declaration"] = json!({"unitId":uid,"file":unit["file"],"symbol":unit["symbol"],"key":key,
            "span":m["span"],"params":m["params"],"returns":m["returns"],"helper":m["helper"]==true,
            "evidenceRef":{"kind":"method","id":id}});
        out["fingerprint"] = json!(crate::incremental::fingerprint::Evidence::new(data).write_guard(unit));
        out["methodFp"] = json!(crate::incremental::fingerprint::method(unit, key));
        out["featureRoles"] = Value::Array(
            items(data, "functionalChains")
                .iter()
                .filter_map(|f| {
                    let role = f["methodResponsibilities"].get(&id)?;
                    Some(json!({"chainId":f["id"],"responsibility":role}))
                })
                .collect(),
        );
        let direction = args["direction"].as_str().unwrap_or("outgoing");
        let sites = match direction {
            "incoming" => facts.incoming.get(id.as_str()),
            "outgoing" => facts.outgoing.get(&id),
            _ => anyhow::bail!("direction must be incoming or outgoing"),
        };
        out["direction"] = json!(direction);
        out["calls"] = facts.page(sites.map(Vec::as_slice).unwrap_or_default(), args);
    }
    Ok(out)
}
