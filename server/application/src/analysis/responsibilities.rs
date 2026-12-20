//! Per-feature interpretation only. Never change declarations or prune edges.
use super::*;
use codial_domain::hierarchy::MethodRole;

pub(super) fn assign(
    features: &mut BTreeMap<String, Value>,
    units: &HashMap<&str, &Value>,
    reviews: &[Value],
) {
    let reviews: HashMap<_, _> = reviews
        .iter()
        .map(|r| ((text(r, "chainId"), text(r, "methodId")), r))
        .collect();
    let mut fingerprints = HashMap::new();
    let mut methods = HashMap::new();
    let mut exits = HashSet::new();
    let mut callers: HashMap<String, HashSet<String>> = HashMap::new();
    for (&uid, u) in units {
        for p in items(u, "exitPoints") {
            if let Some(key) = p["method"].as_str().filter(|s| !s.is_empty()) {
                exits.insert(format!("{uid}#{key}"));
            }
        }
        for m in items(u, "methods") {
            let id = format!("{uid}#{}", method_key(m));
            for target in items(m, "calls")
                .iter()
                .filter(|c| c["resolution"] == "resolved")
                .filter_map(|c| c["resolvedMethodId"].as_str())
                .filter(|t| *t != id)
            {
                callers
                    .entry(target.to_owned())
                    .or_default()
                    .insert(id.clone());
            }
            methods
                .entry(id)
                .and_modify(|v| *v = None)
                .or_insert(Some(m));
        }
    }
    let anchors: HashSet<String> = features
        .keys()
        .filter_map(|id| id.strip_prefix("fc:").map(str::to_owned))
        .collect();
    for row in features.values_mut() {
        let anchor = text(row, "id").strip_prefix("fc:").unwrap_or_default();
        let members: HashSet<_> = items(row, "methodIds")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut roles = BTreeMap::new();
        let mut helpers = Vec::new();
        let mut core = Vec::new();
        for id in items(row, "methodIds").iter().filter_map(Value::as_str) {
            let Some(Some(m)) = methods.get(id) else {
                continue;
            };
            let calls = items(m, "calls");
            let fanout = calls
                .iter()
                .filter(|c| c["resolution"] == "resolved")
                .filter_map(|c| c["resolvedMethodId"].as_str())
                .filter(|s| *s != id)
                .collect::<HashSet<_>>();
            let (role, reason) = if anchor == id {
                (MethodRole::Core, "feature_anchor")
            } else if anchors.contains(id) {
                (MethodRole::Related, "other_feature_anchor")
            } else if exits.contains(id)
                || !items(m, "tables").is_empty()
                || !items(m, "requests").is_empty()
            {
                (MethodRole::Core, "resource_access")
            } else if fanout.len() >= 2 && m["size"]["branches"].as_u64().unwrap_or_default() > 0 {
                (MethodRole::Core, "orchestration")
            } else if calls.iter().any(|c| c["resolution"] != "resolved") {
                (MethodRole::Review, "uncertain_call")
            } else if m["helper"] == true
                && callers
                    .get(id)
                    .is_some_and(|set| set.iter().any(|caller| members.contains(caller.as_str())))
                && m["size"]["branches"].as_u64().unwrap_or_default() == 0
                && fanout.len() <= 1
            {
                (MethodRole::Helper, "local_leaf_or_delegate")
            } else {
                (MethodRole::Review, "insufficient_evidence")
            };
            let mut detail = json!({"role":role.as_str(),"reason":reason,"distinctCallees":fanout.len(),"distinctCallers":callers.get(id).map_or(0,HashSet::len)});
            let mut role = role;
            if let Some(review) = reviews.get(&(text(row, "id"), id)) {
                if let Some((uid, _)) = id.rsplit_once('#') {
                    let fp = fingerprints
                        .entry(uid.to_owned())
                        .or_insert_with(|| codial_domain::review::fingerprint(units[uid]));
                    if review["fingerprint"] == fp.as_str()
                        && !matches!(reason, "feature_anchor" | "other_feature_anchor")
                    {
                        if let Some(parsed) = MethodRole::parse(text(review, "role")) {
                            role = parsed;
                        }
                        detail["role"] = json!(text(review, "role"));
                        detail["review"] = (*review).clone();
                    } else {
                        detail["staleReview"] = json!(true);
                    }
                }
            }
            if role == MethodRole::Helper {
                helpers.push(id.to_owned());
            }
            if role == MethodRole::Core {
                core.push(id.to_owned());
            }
            roles.insert(id.to_owned(), detail);
        }
        row["methodResponsibilities"] = json!(roles);
        row["helperMethodIds"] = json!(helpers);
        row["coreMethodIds"] = json!(core);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_resource_and_uncertainty_take_priority_over_preview_hints() {
        let u = json!({"exitPoints":[{"method":"sink"}],"methods":[
            {"name":"start","calls":[{"resolution":"resolved","resolvedMethodId":"u#leaf"},{"resolution":"resolved","resolvedMethodId":"u#sink"}]},
            {"name":"leaf","helper":true},
            {"name":"sink","helper":true},
            {"name":"unused","helper":true},
            {"name":"dynamic","helper":true,"calls":[{"resolution":"candidate"}]}
        ]});
        let mut features = BTreeMap::from([(
            "fc:u#start".into(),
            json!({"id":"fc:u#start","methodIds":["u#start","u#leaf","u#sink","u#unused","u#dynamic"]}),
        )]);
        assign(&mut features, &HashMap::from([("u", &u)]), &[]);
        let roles = &features["fc:u#start"]["methodResponsibilities"];
        assert_eq!(roles["u#leaf"]["role"], "helper");
        assert_eq!(roles["u#sink"]["reason"], "resource_access");
        assert_eq!(roles["u#unused"]["role"], "review");
        assert_eq!(roles["u#dynamic"]["role"], "review");
    }
}
