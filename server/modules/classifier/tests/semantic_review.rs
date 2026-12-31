use codial_classifier::{
    incremental::fingerprint::{classify, method, Evidence},
    review::{fingerprint, Decision, Reviews},
};
use serde_json::json;

#[test]
fn unit_and_method_have_independent_inputs() {
    let base = json!({"id":"p:A","file":"a.py","symbol":"A","signals":{"fileUnitCount":2},
        "methods":[{"name":"a","calls":[]},{"name":"b","calls":[]} ]});
    let mut edited = base.clone();
    edited["signals"]["fileUnitCount"] = json!(3);
    edited["file"] = json!("a2.py");
    edited["methods"][0]["calls"] = json!([{"target":"log"}]);
    assert_eq!(classify(&base), classify(&edited));
    assert_ne!(method(&base, "a"), method(&edited, "a"));
    assert_eq!(method(&base, "b"), method(&edited, "b"));
    edited["exitPoints"] =
        json!([{"kind":"table","method":"a","target":"orders","operation":"write"}]);
    assert_ne!(classify(&base), classify(&edited));
    assert_eq!(method(&base, "b"), method(&edited, "b"));
    assert_eq!(method(&edited, "gone"), None);
}

#[test]
fn upgrade_only_verified_decisions_and_check_explicit_evidence() {
    let mut data = json!({"units":[{"id":"p:A","symbol":"A"},{"id":"p:B","symbol":"B","methods":[{"name":"open"}]}],
        "links":[{"from":"p:A","to":"p:B"}]});
    let mut store = Reviews::default();
    for (id, fp) in [
        ("p:A", fingerprint(&data["units"][0])),
        ("p:B", "old".into()),
    ] {
        let d: Decision = serde_json::from_value(
            json!({"target":{"unitId":id},"source":"agent","step":"review",
            "confidence":1,"role":{"category":"support"},"fingerprint":fp,
            "evidence":[{"kind":"method","id":"p:B#open"}]}),
        )
        .unwrap();
        store.decisions.insert(id.to_owned(), d);
    }
    let index = Evidence::new(&data);
    assert!(index.upgrade(&mut store));
    assert!(!index.upgrade(&mut store));
    assert!(!index.stale(&store.decisions["p:A"]));
    assert!(index.stale(&store.decisions["p:B"]));
    data["units"][1]["methods"][0]["calls"] = json!([{"target":"newCall"}]);
    assert!(Evidence::new(&data).stale(&store.decisions["p:A"]));
    data["units"][1]["methods"][0]["calls"] = json!([]);
    data["links"] = json!([]);
    assert!(Evidence::new(&data).stale(&store.decisions["p:A"]));
}

#[test]
fn unresolved_logging_calls_do_not_invalidate_method_fingerprint() {
    let base = json!({"id":"p:A","file":"A.java","symbol":"A",
        "methods":[{"name":"run","calls":[{"owner":"helper","target":"act","resolution":"resolved","resolvedMethodId":"p:H#act"}]}]});
    let mut with_logs = base.clone();
    with_logs["methods"][0]["calls"].as_array_mut().unwrap().extend([
        json!({"owner":"log","target":"info","resolution":"unresolved"}),
        json!({"owner":"LOGGER","receiver":"Logger","target":"debug","resolution":"unresolved"}),
        json!({"owner":"out","target":"println","resolution":"unresolved"}),
        json!({"owner":"console","target":"log","resolution":"unresolved"}),
        json!({"target":"print","resolution":"unresolved"}),
    ]);
    assert_eq!(method(&base, "run"), method(&with_logs, "run"));

    let mut with_resolved_log = base.clone();
    with_resolved_log["methods"][0]["calls"].as_array_mut().unwrap().push(
        json!({"owner":"log","target":"info","resolution":"resolved","resolvedMethodId":"p:AuditLog#info"}),
    );
    assert_ne!(method(&base, "run"), method(&with_resolved_log, "run"));

    let mut with_business_call = base.clone();
    with_business_call["methods"][0]["calls"].as_array_mut().unwrap().push(
        json!({"owner":"payment","target":"charge","resolution":"unresolved"}),
    );
    assert_ne!(method(&base, "run"), method(&with_business_call, "run"));
}
