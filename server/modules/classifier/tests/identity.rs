use codial_classifier::{
    incremental::{chains, fingerprint::Evidence, identity},
    review::{fingerprint, Decision, Reviews},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn snapshot(uid: &str, key: &str) -> Value {
    json!({"units":[{"id":uid,"file":format!("{uid}.py"),"stack":"python","symbol":"Order","projectId":"p","sourceHash":"same",
        "routes":[{"handler":key,"method":"GET","path":"/orders"}],
        "methods":[{"name":key,"calls":[{"target":"query"}]}]}]})
}
fn chain(data: &Value) -> Value {
    let u = &data["units"][0];
    let id = u["id"].as_str().unwrap();
    let key = u["methods"][0]["name"].as_str().unwrap();
    let mut row = json!({"id":format!("fc:{id}#{key}"),"anchorUnitId":id,"anchorMethod":key,
        "entries":u["routes"],"methodIds":[format!("{id}#{key}")]});
    chains::annotate(data, std::slice::from_mut(&mut row));
    row
}

#[test]
fn move_then_rename_retains_verified_decisions_and_reference_identity() {
    let old = snapshot("p:a", "list");
    let mut reviews = Reviews::default();
    for key in [None, Some("list")] {
        let d:Decision=serde_json::from_value(json!({"target":{"unitId":"p:a","method":key},"role":{"category":"component","layer":"function"},
            "fingerprint":fingerprint(&old["units"][0]),"source":"human","confidence":1,"step":"manual",
            "evidence":[{"kind":"unit","id":"p:a"}]})).unwrap();
        reviews.decisions.insert(d.target.key(), d);
    }
    assert!(Evidence::new(&old).upgrade(&mut reviews));
    let mut moved = snapshot("p:b", "list");
    assert!(identity::reconcile(&old, &mut moved, &mut reviews));
    let mut renamed = snapshot("p:b", "get");
    renamed["units"][0]["sourceHash"] = json!("other");
    assert!(identity::reconcile(&moved, &mut renamed, &mut reviews));
    let mut warm = renamed.clone();
    assert!(!identity::reconcile(&renamed, &mut warm, &mut reviews));
    assert_eq!(chain(&old)["boundaryFp"], chain(&warm)["boundaryFp"]);
    assert_eq!(chain(&old)["topologyFp"], chain(&warm)["topologyFp"]);
    assert_eq!(chain(&warm)["stableId"], "fc:p:a#list");
    assert_eq!(reviews.decisions.len(), 2);
    for d in reviews.decisions.values() {
        assert_eq!(d.target.unit_id, "p:b");
        assert_eq!(d.evidence[0]["id"], "p:b");
        if let Some(m) = &d.target.method {
            assert_eq!(m, "get");
        }
        assert!(!Evidence::new(&warm).stale(d));
    }
    let mut extra = BTreeMap::from([
        (
            "modules".into(),
            json!([{"chainIds":[{"chainId":"fc:p:a#list"}]}]),
        ),
        (
            "businessDomains".into(),
            json!([{"members":[{"scope":"selected","chainIds":["fc:p:a#list"]}]}]),
        ),
    ]);
    identity::project_references(&warm, &mut extra);
    assert_eq!(extra["modules"][0]["chainIds"][0]["chainId"], "fc:p:b#get");
    // Legacy businessDomains in workspace extra remain tolerated without crashing.
    assert!(extra["businessDomains"].is_array());
}

#[test]
fn refused_when_copied_ambiguous_or_cross_project() {
    let old = snapshot("p:a", "list");
    for other in ["p:a", "p:c", "q:b"] {
        let mut new = snapshot("p:b", "list");
        if other == "q:b" {
            new["units"][0]["projectId"] = json!("q");
        } else {
            new["units"]
                .as_array_mut()
                .unwrap()
                .push(snapshot(other, "list")["units"][0].clone());
        }
        identity::reconcile(&old, &mut new, &mut Reviews::default());
        assert_eq!(new["identity"]["moves"], json!({}));
    }
}
