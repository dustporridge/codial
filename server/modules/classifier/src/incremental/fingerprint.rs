//! Versioned projections of decision evidence. The existing fp_ token is still
//! required for optimistic writes. Never use a review overlay as its own evidence.
use super::text;
use crate::model::{
    records::{items, method_key},
    review::{fingerprint, Decision, Reviews},
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) fn digest(version: &str, value: &Value) -> String {
    format!(
        "{version}_{}",
        &blake3::hash(value.to_string().as_bytes()).to_hex()[..32]
    )
}

pub(crate) fn sorted(values: impl IntoIterator<Item = Value>) -> BTreeSet<String> {
    values.into_iter().map(|v| v.to_string()).collect()
}

pub(crate) fn select(v: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|&k| v.get(k).map(|x| (k.to_owned(), x.clone())))
            .collect(),
    )
}

fn header(u: &Value) -> Value {
    let s = &u["signals"];
    json!([
        select(
            u,
            &[
                "language",
                "stack",
                "kind",
                "declarationKind",
                "modifiers",
                "attributes"
            ]
        ),
        select(
            s,
            &[
                "scope",
                "contract",
                "interface",
                "beanName",
                "fieldQualifiers",
                "entityTypes"
            ]
        ),
        sorted(items(s, "annotations").iter().cloned()),
        sorted(items(s, "superTypes").iter().cloned()),
        select(
            &s["frontend"],
            &["component", "outlet", "contracts", "unresolved"]
        ),
        sorted(items(&s["component"], "evidence").iter().cloned()),
        s["classification"]["conflict"] == true,
        s["functionMethod"].is_string()
    ])
}

pub(crate) fn signature(m: &Value) -> Value {
    // Parameter order is significant for overloads, source parameter names are not.
    json!([
        select(m, &["origin", "visibility", "returns", "throws"]),
        items(m, "params")
            .iter()
            .map(|p| &p["type"])
            .collect::<Vec<_>>(),
        sorted(items(m, "annotations").iter().cloned())
    ])
}

pub(crate) fn exit(e: &Value) -> Value {
    select(
        e,
        &[
            "kind",
            "operation",
            "target",
            "service",
            "serviceUrl",
            "via",
        ],
    )
}

fn io(u: &Value, key: Option<&str>) -> Value {
    let routes = items(u, "routes")
        .iter()
        .filter(|r| key.is_none_or(|k| r["handler"] == k));
    let exits = items(u, "exitPoints")
        .iter()
        .filter(|p| key.is_none_or(|k| p["method"] == k));
    json!([
        sorted(routes.map(|r| select(r, &["method", "path", "component"]))),
        sorted(exits.map(exit))
    ])
}

pub fn classify(u: &Value) -> String {
    let methods = items(u, "methods")
        .iter()
        .map(|m| json!([method_key(m), signature(m)]));
    digest(
        "class2",
        &json!([
            header(u),
            u["symbol"],
            sorted(methods),
            sorted(items(u, "fields").iter().cloned()),
            io(u, None),
            sorted(
                items(u, "requests")
                    .iter()
                    .map(|r| select(r, &["method", "path", "service"]))
            ),
            sorted(
                items(u, "tables")
                    .iter()
                    .map(|t| select(t, &["key", "via", "belong"]))
            ),
            sorted(items(&u["resourceUse"], "ioImports").iter().cloned())
        ]),
    )
}

fn is_logging_call(c: &Value) -> bool {
    if c["resolution"] != "unresolved" || c["trigger"].is_string() {
        return false;
    }
    let target = text(c, "target").to_ascii_lowercase();
    let owner = text(c, "owner").to_ascii_lowercase();
    let receiver = text(c, "receiver").to_ascii_lowercase();
    if owner.is_empty() && receiver.is_empty() {
        return matches!(
            target.as_str(),
            "print" | "println" | "printf" | "eprint" | "eprintln"
        );
    }
    let is_logger = matches!(
        owner.as_str(),
        "log"
            | "logger"
            | "logging"
            | "slog"
            | "console"
            | "tracing"
            | "logrus"
            | "zap"
            | "klog"
    ) || matches!(
        receiver.as_str(),
        "logger"
            | "log"
            | "logging"
            | "slog"
            | "console"
            | "tracing"
            | "logrus"
            | "zap"
            | "klog"
            | "printstream"
    ) || receiver.ends_with(".logger")
        || receiver.ends_with("::logger");
    if is_logger {
        return matches!(
            target.as_str(),
            "trace"
                | "debug"
                | "info"
                | "warn"
                | "warning"
                | "error"
                | "fatal"
                | "critical"
                | "exception"
                | "log"
                | "print"
                | "println"
                | "printf"
                | "tracef"
                | "debugf"
                | "infof"
                | "warnf"
                | "errorf"
                | "fatalf"
                | "traceln"
                | "debugln"
                | "infoln"
                | "warnln"
                | "errorln"
                | "fatalln"
                | "istraceenabled"
                | "isdebugenabled"
                | "isinfoenabled"
                | "iswarnenabled"
                | "iserrorenabled"
        );
    }
    if matches!(
        owner.as_str(),
        "out" | "err" | "fmt" | "system.out" | "system.err"
    ) {
        return matches!(target.as_str(), "print" | "println" | "printf");
    }
    false
}

pub(crate) fn calls(m: &Value) -> BTreeSet<String> {
    sorted(
        items(m, "calls")
            .iter()
            .filter(|c| !is_logging_call(c))
            .map(|c| {
                select(
                    c,
                    &[
                        "target",
                        "receiver",
                        "owner",
                        "trigger",
                        "argumentTypes",
                        "resolution",
                        "resolvedMethodId",
                    ],
                )
            }),
    )
}

pub fn method(u: &Value, key: &str) -> Option<String> {
    let mut matching = items(u, "methods").iter().filter(|m| method_key(m) == key);
    let m = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    Some(digest(
        "method2",
        &json!([
            header(u),
            signature(m),
            io(u, Some(key)),
            calls(m),
            sorted(
                items(m, "requests")
                    .iter()
                    .map(|r| select(r, &["method", "path", "service"]))
            ),
            sorted(
                items(m, "tables")
                    .iter()
                    .map(|t| select(t, &["key", "via", "belong"]))
            )
        ]),
    ))
}

pub struct Evidence<'a> {
    units: HashMap<&'a str, &'a Value>,
    related: HashSet<(&'a str, &'a str)>,
    neighbors: HashMap<&'a str, BTreeSet<(&'a str, bool)>>,
    feedback: &'a Value,
    guards: std::cell::RefCell<HashMap<&'a str, String>>,
}
impl<'a> Evidence<'a> {
    pub fn new(data: &'a Value) -> Self {
        let mut related = HashSet::new();
        for section in ["links", "methodEdges"] {
            for edge in items(data, section) {
                let endpoint = |key: &str| {
                    let id = edge[key].as_str()?;
                    if section == "methodEdges" {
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
        let mut neighbors = HashMap::<_, BTreeSet<_>>::new();
        for &(a,b) in &related {
            if a != b {
                neighbors.entry(a).or_default().insert((b,true));
                neighbors.entry(b).or_default().insert((a,false));
            }
        }
        Self {
            neighbors,
            guards: Default::default(),
            feedback: &data["reviewFeedback"],
            units: items(data, "units")
                .iter()
                .filter_map(|u| Some((u["id"].as_str()?, u)))
                .collect(),
            related,
        }
    }

    // CAS covers everything the reviewer could cite. Persisted reviewFp below
    // only tracks the actual evidence, so unrelated edits do not reopen tasks.
    pub fn write_guard(&self, u: &Value) -> String {
        let id = text(u,"id");
        let mut cache = self.guards.borrow_mut();
        let mut adjacent = Vec::new();
        for &(other,outgoing) in self.neighbors.get(id).into_iter().flatten() {
            if let Some(n) = self.units.get(other).filter(|n| n["projectId"] == u["projectId"]) {
                let fp = cache.entry(other).or_insert_with(|| fingerprint(n));
                adjacent.push(json!([other,outgoing,fp]));
            }
        }
        let base = fingerprint(u);
        let feedback = &self.feedback[id];
        if adjacent.is_empty() && feedback.is_null() { return base; }
        let bytes = json!([base,adjacent,feedback]).to_string();
        format!("fp_{}", &blake3::hash(bytes.as_bytes()).to_hex()[..32])
    }

    pub(crate) fn same_after_rename(
        &self,
        after: &Evidence<'_>,
        d: &Decision,
        next: &Decision,
        moves: &std::collections::BTreeMap<String, String>,
    ) -> bool {
        let Some(old) = self.units.get(d.target.unit_id.as_str()) else {
            return false;
        };
        let Some(&unit) = after.units.get(next.target.unit_id.as_str()) else {
            return false;
        };
        let mut normalized = unit.clone();
        normalized["symbol"] = old["symbol"].clone();
        let uid = next.target.unit_id.as_str();
        for m in normalized
            .get_mut("methods")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let mid = format!("{uid}#{}", method_key(m));
            if let Some((_, key)) = moves
                .iter()
                .find(|(_, id)| **id == mid)
                .and_then(|(id, _)| id.rsplit_once('#'))
            {
                m["key"] = json!(key);
            }
        }
        let Some(before) = self.decision(d) else {
            return false;
        };
        if d.target.method.is_some() {
            return after.decision(next) == Some(before);
        }
        after.with_primary(next, Some(&normalized)) == Some(before)
    }

    pub fn decision(&self, d: &Decision) -> Option<String> {
        self.with_primary(d, None)
    }

    fn with_primary(&self, d: &Decision, normalized: Option<&Value>) -> Option<String> {
        let id = d.target.unit_id.as_str();
        let u = self.units.get(id)?;
        let primary = match &d.target.method {
            Some(key) => method(u, key)?,
            None => classify(normalized.unwrap_or(u)),
        };
        let mut refs = BTreeSet::new();
        for evidence in &d.evidence {
            let target = text(evidence, "id");
            let (other, key) = match text(evidence, "kind") {
                "unit" if target == id => continue,
                "unit" => (target, None),
                "method" => {
                    let (uid, k) = target.rsplit_once('#')?;
                    (uid, Some(k))
                }
                "table" => {
                    if !items(u, "tables")
                        .iter()
                        .chain(items(u, "methods").iter().flat_map(|m| items(m, "tables")))
                        .any(|t| t["key"] == target)
                        && !items(u, "exitPoints")
                            .iter()
                            .any(|e| e["kind"] == "table" && e["target"] == target)
                    {
                        return None;
                    }
                    refs.insert(format!("table:{target}"));
                    continue;
                }
                _ => continue,
            };
            let neighbor = self.units.get(other)?;
            if other != id
                && !self.related.contains(&(id, other))
                && !self.related.contains(&(other, id))
            {
                return None;
            }
            refs.insert(match key {
                Some(k) => method(neighbor, k)?,
                None => classify(neighbor),
            });
        }
        Some(digest("review2", &json!([primary, refs])))
    }

    pub fn stale(&self, d: &Decision) -> bool {
        match d.extra.get("reviewFp") {
            Some(fp) => self.decision(d).is_none_or(|current| fp != &current),
            None => self
                .units
                .get(d.target.unit_id.as_str())
                .is_none_or(|u| d.stale(&fingerprint(u))),
        }
    }

    pub fn stamp(&self, d: &mut Decision) -> bool {
        d.extra.remove("reviewFp");
        if let Some(fp) = self.decision(d) {
            d.extra.insert("reviewFp".into(), json!(fp));
            true
        } else {
            false
        }
    }

    // Only a verified legacy snapshot can provide a baseline. Already stale
    // decisions remain stale until explicitly reviewed.
    pub fn upgrade(&self, store: &mut Reviews) -> bool {
        let mut changed = false;
        for d in store.decisions.values_mut() {
            if !d.extra.contains_key("reviewFp") && d.fingerprint.is_some() && !self.stale(d) {
                changed |= self.stamp(d);
            }
        }
        changed
    }
}
