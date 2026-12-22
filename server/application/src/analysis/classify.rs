//! L1 classification feature projection (`UnitClassifyInput v1`), JSONL dataset export,
//! calibrated rule confidence estimation, and confidence-driven routing/audit logic.

use crate::query::items;
use anyhow::Result;
use codial_domain::analysis::{
    AttributeFact, AuditConflictRecord, ClassifyEntryPoint, ClassifyExitPoint, ClassifyFacts,
    ClassifyGraphContext, ClassifyIdentity, ClassifyLabel, ClassifyMethod, ClassifySample,
    ClassifySampleMeta, ClassifyStats, FieldFact, ModelPrediction, Parameter, UnitClassifyInput,
    CLASSIFY_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

const MAX_DOC_CHARS: usize = 240;
const MAX_NEIGHBOR_SAMPLES: usize = 5;

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn truncate_doc(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let first_para = s.split("\n\n").next().unwrap_or(s).trim();
    if first_para.chars().count() <= MAX_DOC_CHARS {
        Some(first_para.to_owned())
    } else {
        let cut: String = first_para.chars().take(MAX_DOC_CHARS).collect();
        Some(format!("{cut}..."))
    }
}

pub fn infer_language(unit: &Value) -> String {
    if let Some(lang) = unit["language"].as_str().filter(|s| !s.is_empty()) {
        return lang.to_owned();
    }
    let file = text(unit, "file").to_ascii_lowercase();
    if file.ends_with(".java") {
        return "java".into();
    }
    if file.ends_with(".py") {
        return "python".into();
    }
    if file.ends_with(".ts") || file.ends_with(".tsx") || file.ends_with(".vue") {
        return "typescript".into();
    }
    if file.ends_with(".js") || file.ends_with(".jsx") {
        return "javascript".into();
    }
    if file.ends_with(".go") {
        return "go".into();
    }
    if file.ends_with(".rs") {
        return "rust".into();
    }
    if file.ends_with(".cs") {
        return "csharp".into();
    }
    match codial_engine::registry::family(text(unit, "stack")) {
        other if !other.is_empty() => other.to_owned(),
        _ => "unknown".into(),
    }
}

pub fn infer_declaration_kind(unit: &Value) -> String {
    if let Some(dk) = unit["declarationKind"].as_str().filter(|s| !s.is_empty()) {
        return dk.to_owned();
    }
    if unit["signals"]["interface"].as_bool() == Some(true) {
        return "interface".into();
    }
    let file = text(unit, "file").to_ascii_lowercase();
    if file.ends_with(".vue") || unit["signals"]["frontend"]["component"].as_bool() == Some(true) {
        return "component".into();
    }
    if infer_language(unit) == "python" {
        let fqn = text(unit, "fqn");
        let sym = text(unit, "symbol");
        if fqn.ends_with(sym) && sym.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
            return "module".into();
        }
    }
    "class".into()
}

fn extract_attributes(arr: &[Value]) -> Vec<AttributeFact> {
    arr.iter()
        .filter_map(|v| {
            if let Some(name) = v.as_str() {
                let name = name.trim();
                if name.is_empty() {
                    None
                } else {
                    Some(AttributeFact {
                        name: name.to_owned(),
                        args: Vec::new(),
                    })
                }
            } else if let Some(name) = v["name"].as_str().filter(|s| !s.trim().is_empty()) {
                let args = items(v, "args")
                    .iter()
                    .filter_map(|a| a.as_str().map(str::to_owned))
                    .collect();
                Some(AttributeFact {
                    name: name.trim().to_owned(),
                    args,
                })
            } else {
                None
            }
        })
        .collect()
}

fn extract_fields(unit: &Value) -> Vec<FieldFact> {
    items(unit, "fields")
        .iter()
        .map(|f| FieldFact {
            name: text(f, "name").to_owned(),
            ty: text(f, "type").to_owned(),
            visibility: f["visibility"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            modifiers: items(f, "modifiers")
                .iter()
                .filter_map(|m| m.as_str().map(str::to_owned))
                .collect(),
            attributes: extract_attributes(items(f, "attributes")),
        })
        .collect()
}

fn extract_methods(unit: &Value) -> Vec<ClassifyMethod> {
    items(unit, "methods")
        .iter()
        .map(|m| {
            let params = items(m, "params")
                .iter()
                .map(|p| Parameter {
                    name: text(p, "name").to_owned(),
                    ty: text(p, "type").to_owned(),
                })
                .collect();
            let attrs = if !items(m, "attributes").is_empty() {
                extract_attributes(items(m, "attributes"))
            } else {
                extract_attributes(items(m, "annotations"))
            };
            ClassifyMethod {
                name: text(m, "name").to_owned(),
                visibility: text(m, "visibility").to_owned(),
                modifiers: items(m, "modifiers")
                    .iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect(),
                attributes: attrs,
                params,
                returns: m["returns"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                lines: m["size"]["lines"].as_u64().map(|v| v as usize),
                branches: m["size"]["branches"].as_u64().map(|v| v as usize),
                doc: truncate_doc(m["doc"].as_str()),
            }
        })
        .collect()
}

fn extract_entry_points(unit: &Value) -> Vec<ClassifyEntryPoint> {
    let mut out = Vec::new();
    for ep in items(unit, "entryPoints") {
        out.push(ClassifyEntryPoint {
            kind: text(ep, "kind").to_owned(),
            operation: text(ep, "operation").to_owned(),
            target: text(ep, "target").to_owned(),
            handler: ep["handler"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        });
    }
    if out.is_empty() {
        for r in items(unit, "routes") {
            out.push(ClassifyEntryPoint {
                kind: "http".into(),
                operation: text(r, "method").to_owned(),
                target: text(r, "path").to_owned(),
                handler: r["handler"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            });
        }
    }
    out
}

fn extract_exit_points(unit: &Value) -> Vec<ClassifyExitPoint> {
    items(unit, "exitPoints")
        .iter()
        .map(|ep| ClassifyExitPoint {
            kind: text(ep, "kind").to_owned(),
            operation: text(ep, "operation").to_owned(),
            target: ep["target"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            caller: ep["method"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        })
        .collect()
}

fn extract_imports(unit: &Value) -> Vec<String> {
    let mut seen = BTreeSet::new();
    for imp in items(&unit["signals"], "importBindings") {
        let imported = text(imp, "imported");
        let source = text(imp, "source");
        let token = if !imported.is_empty() && imported != "*" {
            imported
        } else if !source.is_empty() {
            source
        } else {
            text(imp, "local")
        };
        if !token.is_empty() {
            seen.insert(token.to_owned());
        }
    }
    for imp in items(unit, "imports") {
        if let Some(s) = imp.as_str().filter(|s| !s.is_empty()) {
            seen.insert(s.to_owned());
        }
    }
    seen.into_iter().collect()
}

fn package_key(file: &str) -> String {
    file.rsplit_once('/')
        .map(|(dir, _)| dir.to_owned())
        .unwrap_or_default()
}

fn collect_type_tokens(ty: &str, out: &mut HashSet<String>) {
    for part in ty.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if part.len() >= 2 && part.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            out.insert(part.to_owned());
        }
    }
}

fn compute_graph_contexts(
    units: &[Value],
    links: &[Value],
) -> HashMap<String, ClassifyGraphContext> {
    let mut symbol_by_id: HashMap<&str, &str> = HashMap::new();
    let mut pkg_by_id: HashMap<&str, String> = HashMap::new();
    let mut project_symbol_to_ids: HashMap<(&str, &str), Vec<&str>> = HashMap::new();

    for u in units {
        let id = text(u, "id");
        let sym = text(u, "symbol");
        let pid = text(u, "projectId");
        if id.is_empty() {
            continue;
        }
        symbol_by_id.insert(id, sym);
        pkg_by_id.insert(id, package_key(text(u, "file")));
        if !sym.is_empty() {
            project_symbol_to_ids
                .entry((pid, sym))
                .or_default()
                .push(id);
        }
    }

    let mut callers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    let mut callees: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for link in links {
        let from = text(link, "from");
        let to = text(link, "to");
        if from.is_empty() || to.is_empty() || from == to {
            continue;
        }
        if symbol_by_id.contains_key(from) && symbol_by_id.contains_key(to) {
            callees.entry(from).or_default().insert(to);
            callers.entry(to).or_default().insert(from);
        }
    }

    // Count how many other units reference a unit's symbol in field types, parameter types, or return types.
    let mut type_refs: HashMap<&str, usize> = HashMap::new();
    for u in units {
        let uid = text(u, "id");
        let pid = text(u, "projectId");
        let mut tokens = HashSet::new();
        for f in items(u, "fields") {
            collect_type_tokens(text(f, "type"), &mut tokens);
        }
        for m in items(u, "methods") {
            for p in items(m, "params") {
                collect_type_tokens(text(p, "type"), &mut tokens);
            }
            if let Some(ret) = m["returns"].as_str() {
                collect_type_tokens(ret, &mut tokens);
            }
        }
        for tok in tokens {
            if let Some(targets) = project_symbol_to_ids.get(&(pid, tok.as_str())) {
                for &target_id in targets {
                    if target_id != uid {
                        *type_refs.entry(target_id).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    let mut contexts = HashMap::with_capacity(units.len());
    for u in units {
        let id = text(u, "id");
        if id.is_empty() {
            continue;
        }
        let in_set = callers.get(id);
        let out_set = callees.get(id);
        let mut caller_pkgs = HashSet::new();
        let mut caller_names = BTreeSet::new();
        if let Some(set) = in_set {
            for &cid in set {
                if let Some(pkg) = pkg_by_id.get(cid) {
                    if !pkg.is_empty() {
                        caller_pkgs.insert(pkg.as_str());
                    }
                }
                if let Some(&sym) = symbol_by_id.get(cid) {
                    if !sym.is_empty() {
                        caller_names.insert(sym.to_owned());
                    }
                }
            }
        }
        let mut callee_names = BTreeSet::new();
        if let Some(set) = out_set {
            for &cid in set {
                if let Some(&sym) = symbol_by_id.get(cid) {
                    if !sym.is_empty() {
                        callee_names.insert(sym.to_owned());
                    }
                }
            }
        }
        contexts.insert(
            id.to_owned(),
            ClassifyGraphContext {
                in_degree: in_set.map_or(0, BTreeSet::len),
                out_degree: out_set.map_or(0, BTreeSet::len),
                type_ref_count: type_refs.get(id).copied().unwrap_or(0),
                caller_packages: caller_pkgs.len(),
                caller_samples: caller_names
                    .into_iter()
                    .take(MAX_NEIGHBOR_SAMPLES)
                    .collect(),
                callee_samples: callee_names
                    .into_iter()
                    .take(MAX_NEIGHBOR_SAMPLES)
                    .collect(),
            },
        );
    }
    contexts
}

fn role_to_label(role: &Value) -> Option<ClassifyLabel> {
    match role["category"].as_str()? {
        "component" => match role["layer"].as_str()? {
            "entry" => Some(ClassifyLabel::Entry),
            "function" => Some(ClassifyLabel::Function),
            "foundation" => Some(ClassifyLabel::Foundation),
            _ => None,
        },
        "data" => Some(ClassifyLabel::Data),
        "support" => Some(ClassifyLabel::Support),
        _ => None,
    }
}

/// Calibrated rule confidence baseline. Returns `(rule_source, confidence)`.
pub fn estimate_rule_confidence(unit: &Value) -> (String, f32) {
    let role_source = unit["role"]["roleSource"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if unit["role"]["category"] == "unclassified" {
                "guess"
            } else {
                "structure"
            }
        });
    let has_routes = !items(unit, "routes").is_empty() || !items(unit, "entryPoints").is_empty();
    let has_exits = !items(unit, "exitPoints").is_empty();
    let anns = items(&unit["signals"], "annotations");
    let has_strong_ann = anns.iter().filter_map(Value::as_str).any(|a| {
        matches!(
            a,
            "RestController"
                | "Controller"
                | "Mapper"
                | "Repository"
                | "FeignClient"
                | "Entity"
                | "TableName"
        )
    });

    let conf = match role_source {
        "human" => 1.0,
        "agent" => 0.95,
        "fact" => {
            if has_strong_ann && (has_routes || has_exits) {
                0.99
            } else if has_strong_ann || has_routes || has_exits {
                0.96
            } else {
                0.92
            }
        }
        "graph" => 0.88,
        "framework-hint" => 0.82,
        "structure" => 0.70,
        "guess" => 0.30,
        _ => 0.50,
    };
    (role_source.to_owned(), conf)
}

/// Project one unit and its precomputed graph context into a leak-free `UnitClassifyInput v1`.
pub fn project_classify_input(unit: &Value, graph: ClassifyGraphContext) -> UnitClassifyInput {
    let fields = extract_fields(unit);
    let methods = extract_methods(unit);
    let method_count = methods.len();
    let public_count = methods
        .iter()
        .filter(|m| m.visibility.is_empty() || m.visibility == "public")
        .count();
    let public_method_ratio = if method_count == 0 {
        0.0
    } else {
        (public_count as f32 / method_count as f32 * 100.0).round() / 100.0
    };
    let (line_sum, line_cnt) = methods.iter().fold((0usize, 0usize), |(s, c), m| {
        if let Some(l) = m.lines {
            (s + l, c + 1)
        } else {
            (s, c)
        }
    });
    let avg_method_lines = if line_cnt == 0 {
        0.0
    } else {
        (line_sum as f32 / line_cnt as f32 * 10.0).round() / 10.0
    };

    let attrs = if !items(unit, "attributes").is_empty() {
        extract_attributes(items(unit, "attributes"))
    } else {
        extract_attributes(items(&unit["signals"], "annotations"))
    };

    let super_types: Vec<String> = items(&unit["signals"], "superTypes")
        .iter()
        .filter_map(|s| s.as_str().map(str::to_owned))
        .collect();

    UnitClassifyInput {
        schema_version: CLASSIFY_SCHEMA_VERSION.to_owned(),
        identity: ClassifyIdentity {
            id: text(unit, "id").to_owned(),
            project_id: text(unit, "projectId").to_owned(),
            language: infer_language(unit),
            file: text(unit, "file").to_owned(),
            fqn: text(unit, "fqn").to_owned(),
            symbol: text(unit, "symbol").to_owned(),
            declaration_kind: infer_declaration_kind(unit),
            modifiers: items(unit, "modifiers")
                .iter()
                .filter_map(|m| m.as_str().map(str::to_owned))
                .collect(),
            doc: truncate_doc(unit["doc"].as_str()),
        },
        facts: ClassifyFacts {
            attributes: attrs,
            super_types,
            imports: extract_imports(unit),
            stats: ClassifyStats {
                field_count: fields.len(),
                method_count,
                public_method_ratio,
                avg_method_lines,
            },
            fields,
            methods,
            entry_points: extract_entry_points(unit),
            exit_points: extract_exit_points(unit),
        },
        graph_context: graph,
    }
}

/// Export leak-free `ClassifySample` records from a full workspace analysis snapshot.
pub fn extract_classify_samples(
    data: &Value,
    project_filter: Option<&str>,
    only_confirmed_labels: bool,
) -> Vec<ClassifySample> {
    let units = items(data, "units");
    let links = items(data, "links");
    let graphs = compute_graph_contexts(units, links);
    let mut samples = Vec::new();

    for u in units {
        let pid = text(u, "projectId");
        if let Some(filter) = project_filter {
            if pid != filter {
                continue;
            }
        }
        let id = text(u, "id");
        let label = role_to_label(&u["role"]);
        let (rule_source, rule_confidence) = estimate_rule_confidence(u);
        let label_source = match rule_source.as_str() {
            "human" => "human",
            "agent" => "agent",
            _ => "rule",
        };
        if only_confirmed_labels && !matches!(label_source, "human" | "agent") {
            continue;
        }
        let graph = graphs.get(id).cloned().unwrap_or_default();
        let input = project_classify_input(u, graph);
        samples.push(ClassifySample {
            input,
            label,
            meta: ClassifySampleMeta {
                label_source: label_source.to_owned(),
                rule_role: label.map(|l| l.as_str().to_owned()),
                rule_source,
                rule_confidence,
            },
        });
    }
    samples
}

pub fn export_jsonl(
    data: &Value,
    project_filter: Option<&str>,
    only_confirmed_labels: bool,
) -> Result<String> {
    let samples = extract_classify_samples(data, project_filter, only_confirmed_labels);
    let mut out = String::new();
    for sample in &samples {
        out.push_str(&serde_json::to_string(sample)?);
        out.push('\n');
    }
    Ok(out)
}

/// Configuration knobs for confidence-driven model routing and 5% rule audit sampling.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouterConfig {
    /// Rules with `rule_confidence >= skip_threshold` bypass the model by default.
    pub skip_threshold: f32,
    /// Model predictions with `p1 >= accept_threshold` and `margin >= min_margin` are auto-accepted.
    pub accept_threshold: f32,
    pub min_margin: f32,
    /// Minimum probability when model agrees with rule to boost confidence.
    pub agree_min_prob: f32,
    /// Fraction of skipped high-confidence rule units audited by the model (default 0.05 = 5%).
    pub audit_sample_rate: f32,
    /// Minimum model probability on an audited unit to record a rule-conflict audit entry.
    pub audit_conflict_prob: f32,
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self {
            skip_threshold: 0.95,
            accept_threshold: 0.85,
            min_margin: 0.20,
            agree_min_prob: 0.65,
            audit_sample_rate: 0.05,
            audit_conflict_prob: 0.90,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteAction {
    SkipRule,
    AgreeBoost,
    ModelOverride,
    ModelFillUnclassified,
    NeedsReview,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteOutcome {
    pub action: RouteAction,
    pub final_role: Option<ClassifyLabel>,
    pub source: String,
    pub confidence: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_conflict: Option<AuditConflictRecord>,
}

/// Deterministic hash-based sampling so repeated scans audit a stable 5% slice.
pub fn should_sample_for_audit(unit_id: &str, rate: f32) -> bool {
    if rate <= 0.0 {
        return false;
    }
    if rate >= 1.0 {
        return true;
    }
    let hash = blake3::hash(unit_id.as_bytes());
    let bytes = hash.as_bytes();
    let bucket = u16::from_le_bytes([bytes[0], bytes[1]]) as f32 / (u16::MAX as f32 + 1.0);
    bucket < rate
}

/// Decide whether a unit requires invoking the expert model (either primary review or audit sample).
pub fn needs_model_call(
    unit_id: &str,
    rule_role: Option<ClassifyLabel>,
    rule_confidence: f32,
    cfg: &RouterConfig,
) -> (bool, bool) {
    if rule_role.is_none() || rule_confidence < cfg.skip_threshold {
        return (true, false);
    }
    if should_sample_for_audit(unit_id, cfg.audit_sample_rate) {
        return (true, true);
    }
    (false, false)
}

/// Apply the confidence routing matrix to produce the final decision and optional audit record.
pub fn resolve_route(
    unit_id: &str,
    rule_role: Option<ClassifyLabel>,
    rule_confidence: f32,
    prediction: Option<&ModelPrediction>,
    is_audit_sample: bool,
    cfg: &RouterConfig,
) -> RouteOutcome {
    // High-confidence rule skipped main model path; optional read-only audit check.
    if rule_role.is_some() && rule_confidence >= cfg.skip_threshold {
        let audit_conflict = if is_audit_sample {
            prediction.and_then(|pred| {
                if Some(pred.role) != rule_role && pred.confidence >= cfg.audit_conflict_prob {
                    Some(AuditConflictRecord {
                        unit_id: unit_id.to_owned(),
                        rule_role,
                        rule_confidence,
                        model_role: pred.role,
                        model_confidence: pred.confidence,
                        model_probs: pred.probs.clone(),
                        audit_reason: "sampled_rule_conflict".into(),
                    })
                } else {
                    None
                }
            })
        } else {
            None
        };
        return RouteOutcome {
            action: RouteAction::SkipRule,
            final_role: rule_role,
            source: "rule".into(),
            confidence: rule_confidence,
            audit_conflict,
        };
    }

    let Some(pred) = prediction else {
        return RouteOutcome {
            action: RouteAction::NeedsReview,
            final_role: rule_role,
            source: "pending".into(),
            confidence: rule_confidence,
            audit_conflict: None,
        };
    };

    // 1. Agreement boost
    if rule_role == Some(pred.role) && pred.confidence >= cfg.agree_min_prob {
        return RouteOutcome {
            action: RouteAction::AgreeBoost,
            final_role: Some(pred.role),
            source: "model".into(),
            confidence: rule_confidence.max(pred.confidence),
            audit_conflict: None,
        };
    }

    // 2. High-confidence fill or override
    if pred.confidence >= cfg.accept_threshold && pred.margin >= cfg.min_margin {
        if rule_role.is_none() {
            return RouteOutcome {
                action: RouteAction::ModelFillUnclassified,
                final_role: Some(pred.role),
                source: "model".into(),
                confidence: pred.confidence,
                audit_conflict: None,
            };
        }
        return RouteOutcome {
            action: RouteAction::ModelOverride,
            final_role: Some(pred.role),
            source: "model".into(),
            confidence: pred.confidence,
            audit_conflict: Some(AuditConflictRecord {
                unit_id: unit_id.to_owned(),
                rule_role,
                rule_confidence,
                model_role: pred.role,
                model_confidence: pred.confidence,
                model_probs: pred.probs.clone(),
                audit_reason: "model_override_conflict".into(),
            }),
        };
    }

    // 3. Low-confidence fallback to Agent / Human review
    RouteOutcome {
        action: RouteAction::NeedsReview,
        final_role: rule_role,
        source: "pending".into(),
        confidence: pred.confidence,
        audit_conflict: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn classify_input_is_leak_free_and_computes_graph_context() {
        let data = json!({
            "units": [
                {
                    "id": "java:backend:AuthController",
                    "projectId": "backend",
                    "stack": "java",
                    "file": "auth/controller/AuthController.java",
                    "fqn": "com.demo.auth.controller.AuthController",
                    "symbol": "AuthController",
                    "role": { "category": "component", "layer": "entry", "roleSource": "fact" },
                    "kind": "controller",
                    "belong": "backend",
                    "fields": [{ "name": "authService", "type": "AuthService" }],
                    "methods": [{
                        "name": "login",
                        "visibility": "public",
                        "helper": false,
                        "annotations": ["PostMapping"],
                        "params": [{ "name": "req", "type": "LoginDto" }],
                        "returns": "Result<LoginResp>",
                        "calls": [{ "target": "login", "line": 42, "resolution": "resolved" }],
                        "size": { "lines": 12, "branches": 1 }
                    }],
                    "routes": [{ "method": "POST", "path": "/api/login", "handler": "login" }],
                    "signals": {
                        "annotations": ["RestController"],
                        "component": { "ownerUnitIds": ["x"] },
                        "functionMethod": "login",
                        "python": { "roleEvidence": "fastapi-router" }
                    }
                },
                {
                    "id": "java:backend:LoginDto",
                    "projectId": "backend",
                    "stack": "java",
                    "file": "auth/dto/LoginDto.java",
                    "fqn": "com.demo.auth.dto.LoginDto",
                    "symbol": "LoginDto",
                    "role": { "category": "data", "roleSource": "human" },
                    "kind": "dto",
                    "fields": [{ "name": "username", "type": "String" }],
                    "methods": [],
                    "signals": { "annotations": [] }
                }
            ],
            "links": [
                { "from": "java:backend:AuthController", "to": "java:backend:LoginDto", "kind": "ref" }
            ]
        });

        let samples = extract_classify_samples(&data, None, false);
        assert_eq!(samples.len(), 2);

        let ctrl = &samples[0];
        let input_json = serde_json::to_string(&ctrl.input).unwrap();
        for forbidden in [
            "\"role\"",
            "\"kind\":\"controller\"",
            "\"belong\"",
            "\"helper\"",
            "\"roleEvidence\"",
            "\"minHops\"",
            "\"calls\"",
            "\"sourceHash\"",
        ] {
            assert!(
                !input_json.contains(forbidden),
                "leak detected in input JSON: {forbidden} in {input_json}"
            );
        }
        assert_eq!(ctrl.input.identity.language, "java");
        assert_eq!(ctrl.input.facts.entry_points.len(), 1);
        assert_eq!(ctrl.input.graph_context.out_degree, 1);
        assert_eq!(ctrl.input.graph_context.callee_samples, vec!["LoginDto"]);

        let dto = &samples[1];
        assert_eq!(dto.input.graph_context.in_degree, 1);
        assert_eq!(dto.input.graph_context.type_ref_count, 1);
        assert_eq!(dto.input.graph_context.caller_packages, 1);
        assert_eq!(dto.meta.label_source, "human");

        let confirmed_only = extract_classify_samples(&data, None, true);
        assert_eq!(confirmed_only.len(), 1);
        assert_eq!(confirmed_only[0].input.identity.symbol, "LoginDto");
    }

    #[test]
    fn routing_matrix_handles_skip_audit_override_and_fallback() {
        let cfg = RouterConfig::default();
        let high_support = ModelPrediction::from_probs(BTreeMap::from([
            ("support".into(), 0.93),
            ("function".into(), 0.04),
            ("data".into(), 0.02),
            ("entry".into(), 0.005),
            ("foundation".into(), 0.005),
        ]))
        .unwrap();

        // 1. High-confidence rule skips main path, but audit sample logs conflict.
        let skipped = resolve_route(
            "u1",
            Some(ClassifyLabel::Function),
            0.98,
            Some(&high_support),
            true,
            &cfg,
        );
        assert_eq!(skipped.action, RouteAction::SkipRule);
        assert_eq!(skipped.final_role, Some(ClassifyLabel::Function));
        assert!(skipped.audit_conflict.is_some());

        // 2. Low-confidence rule gets overridden by high-confidence model and records conflict.
        let overridden = resolve_route(
            "u2",
            Some(ClassifyLabel::Function),
            0.70,
            Some(&high_support),
            false,
            &cfg,
        );
        assert_eq!(overridden.action, RouteAction::ModelOverride);
        assert_eq!(overridden.final_role, Some(ClassifyLabel::Support));
        assert!(overridden.audit_conflict.is_some());

        // 3. Unclassified gets filled by high-confidence model.
        let filled = resolve_route("u3", None, 0.30, Some(&high_support), false, &cfg);
        assert_eq!(filled.action, RouteAction::ModelFillUnclassified);
        assert_eq!(filled.final_role, Some(ClassifyLabel::Support));
        assert!(filled.audit_conflict.is_none());

        // 4. Ambiguous model prediction falls back to NeedsReview.
        let ambiguous = ModelPrediction::from_probs(BTreeMap::from([
            ("support".into(), 0.52),
            ("function".into(), 0.44),
            ("data".into(), 0.02),
            ("entry".into(), 0.01),
            ("foundation".into(), 0.01),
        ]))
        .unwrap();
        let review = resolve_route(
            "u4",
            Some(ClassifyLabel::Function),
            0.70,
            Some(&ambiguous),
            false,
            &cfg,
        );
        assert_eq!(review.action, RouteAction::NeedsReview);
    }
}
