//! Derive diagnostics outside persisted units, preserving review fingerprints.
use crate::query::items;
use serde_json::{json, Value};

pub(crate) fn trace(u: &Value) -> Vec<Value> {
    // Older snapshots predate the engine rule trace.
    let matches = items(&u["signals"]["classification"], "matches");
    if u["signals"]["classification"].is_object() {
        return matches.to_vec();
    }
    let mut rules = Vec::new();
    let stack = u["stack"].as_str().unwrap_or_default();
    let mut emit = |id: String| {
        let entry = json!({"ruleId":id,"version":1});
        if !rules.contains(&entry) {
            rules.push(entry);
        }
    };
    if let Some(code) = u["signals"]["python"]["roleEvidence"].as_str() {
        let namespace = match code {
            "route" | "dependency_provider" => "fastapi",
            "mapped_table" | "declarative_base" => "sqlalchemy",
            _ => "python",
        };
        emit(format!("{namespace}.classification.{code}"));
    }
    if stack == "java" {
        if u["signals"]["functionMethod"].is_string() {
            emit("spring.classification.orchestration".into())
        }
        if !items(u, "routes").is_empty() {
            emit("spring.trigger.registered".into())
        }
    }
    for code in items(&u["signals"]["component"], "evidence")
        .iter()
        .filter_map(Value::as_str)
    {
        emit(format!("{stack}.component.{code}"));
    }
    for via in items(u, "exitPoints")
        .iter()
        .filter_map(|p| p["via"].as_str())
    {
        emit(format!("{via}.resource.access"));
    }
    rules
}

/// Inputs observed at this specific site, not proof that the runtime called a candidate.
pub(crate) fn call_trace(
    unit: &Value,
    method: Option<&str>,
    ordinal: usize,
    call: &Value,
    status: &str,
) -> Value {
    let stack = unit["stack"].as_str().unwrap_or("unknown");
    let owner = call["owner"].as_str();
    let mut trace = vec![];
    let rule = match (stack, owner) {
        ("python", Some("super()")) => "python.resolve.super",
        ("python", Some("self" | "cls")) => "python.resolve.local_method",
        ("python", Some(s)) if s.starts_with("self.") => "python.resolve.attribute",
        ("python", Some(_)) => "python.resolve.receiver",
        ("python", None) => "python.resolve.module_symbol",
        ("java", _) if call["self"] == true => "java.resolve.local_method",
        ("java", _) => "java.resolve.receiver",
        (s, _) if codial_engine::registry::is_web(s) => "web.resolve.symbol",
        _ => return json!([]),
    };
    if let Some(key) = method {
        for binding in items(&unit["signals"]["python"], "bindings")
            .iter()
            .filter(|b| b["method"] == key && b["site"].as_u64() == Some(ordinal as u64))
        {
            let input = match binding["kind"].as_str() {
                Some("depends") => "fastapi.dependency.depends",
                Some("with" | "async_with") => "python.inference.context_manager",
                Some("return" | "await") => "python.inference.factory_return",
                _ => continue,
            };
            trace.push(json!({"ruleId":input,"version":1,"observation":"binding","factory":binding["factory"]}));
        }
    }
    if let Some(name) = owner.filter(|_| stack == "java") {
        if let Some(qualifier) = unit["signals"]["fieldQualifiers"][name].as_str() {
            trace.push(json!({"ruleId":"spring.injection.qualifier","version":1,"observation":"qualifier","value":qualifier}));
        }
    }
    trace.push(json!({"ruleId":rule,"version":1,"outcome":status,"reason":call["reason"]}));
    Value::Array(trace)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binding_evidence_is_scoped_to_method_and_ordinal() {
        let u = json!({"stack":"python","signals":{"python":{"bindings":[{"method":"run","site":1,"kind":"depends","factory":"load"}]}}});
        let call = json!({"owner":"obj","reason":"python_abstract_dispatch"});
        let trace = call_trace(&u, Some("run"), 1, &call, "candidate");
        assert_eq!(trace[0]["ruleId"], "fastapi.dependency.depends");
        assert_eq!(trace[1]["outcome"], "candidate");
        assert_eq!(
            call_trace(&u, Some("other"), 1, &call, "candidate")
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            call_trace(&u, Some("run"), 0, &call, "candidate")
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}
