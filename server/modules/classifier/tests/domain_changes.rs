use codial_classifier::{
    incremental::{domains::annotate, DomainChanges},
    planning::domains::{decorate, update},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[test]
fn scoped_domains_and_contracts_refresh_only_after_confirmation() -> anyhow::Result<()> {
    let mut extra = BTreeMap::new();
    let board = |extra: &BTreeMap<String, Value>, other: &str, contract: &str| {
        let mut g = json!({"projects":[{"id":"p"},{"id":"q"}],"modules":[
        {"id":"m","projectId":"p","features":[{"id":"a"},{"id":"b"}]},
        {"id":"n","projectId":"q","features":[{"id":"c"}]}],
        "edges":[{"kind":"http","from":"a","to":"c","sourceModuleId":"m","targetModuleId":"n","label":contract}]});
        annotate(
            &mut g,
            &json!({"functionalChains":[{"id":"a","boundaryFp":"A"},{"id":"b","boundaryFp":other}]}),
        );
        decorate(g, extra, false)
    };
    let submit = |extra: &mut BTreeMap<String, Value>, g: Value, scope: &str| {
        let mut member = json!({"projectId":"p","moduleId":"m","role":"core","scope":scope});
        if scope == "selected" {
            member["chainIds"] = json!(["a"]);
        }
        let args = json!({"revision":g["revision"],"apply":true,"domains":[{
        "id":"orders","name":"Orders","summary":"Orders","rationale":"Order entry",
        "members":[member],"evidence":[{"kind":"module","id":"m"}]}]});
        update(extra, g, "propose", &args)
    };
    let initial = board(&extra, "B", "GET /a");
    submit(&mut extra, initial, "selected")?;
    let unchanged = board(&extra, "B2", "GET /a");
    assert!(DomainChanges::evaluate(&unchanged, None).dirty.is_empty());
    let drift = board(&extra, "B2", "POST /a");
    assert_eq!(drift["domainChanges"]["orders"], json!(["contract"]));
    assert_eq!(DomainChanges::evaluate(&drift, None).dirty.len(), 1);
    assert!(DomainChanges::evaluate(&drift, Some("q")).dirty.is_empty());
    submit(&mut extra, drift, "all")?;
    let ack = board(&extra, "B2", "POST /a");
    assert!(DomainChanges::evaluate(&ack, None).dirty.is_empty());
    let changed = board(&extra, "B3", "POST /a");
    assert_eq!(changed["domainChanges"]["orders"], json!(["boundary"]));
    let rev = changed["revision"].clone();
    for bad in [
        json!({"removeMembers":[{"domainId":"orders","projectId":"p","moduleId":"absent"}]}),
        json!({"addMembers":[{"domainId":"orders","member":{"projectId":"p","moduleId":"m","scope":"selected","chainIds":["c"],"role":"core"}}]}),
        json!({"addMembers":[{"domainId":"orders","member":{"projectId":"p","moduleId":"m","scope":"all","role":"core"}}]}),
    ] {
        let mut patch = bad;
        patch["revision"] = rev.clone();
        let previous = extra.clone();
        assert!(update(&mut extra, changed.clone(), "patch", &patch).is_err());
        assert_eq!(previous, extra);
    }
    update(&mut extra, changed, "patch", &json!({"revision":rev}))?;
    assert_eq!(
        DomainChanges::evaluate(&board(&extra, "B3", "POST /a"), None)
            .dirty
            .len(),
        1
    );
    Ok(())
}

#[test]
fn legacy_plan_uses_previous_scan_and_never_overwrites_an_accepted_stamp() {
    use codial_classifier::incremental::legacy;
    let mut extra = BTreeMap::from([
        (
            "modules".to_owned(),
            json!([{"id":"m","projectId":"p","chainIds":[{"chainId":"a"}]}]),
        ),
        (
            "businessDomains".to_owned(),
            json!([{"id":"d","confirmedBy":"agent","members":[{"moduleId":"m","projectId":"p","scope":"all"}]}]),
        ),
    ]);
    let graph = |fp: &str| json!({"modules":[{"id":"m","projectId":"p","features":[{"id":"a","boundaryFp":fp}]}],"businessDomains":[{"id":"d","members":[{"moduleId":"m","projectId":"p","scope":"all"}]}]});
    let old = json!({"functionalChains":[{"id":"a","topologyFp":"t","boundaryFp":"old"}]});
    assert!(legacy::needed(&extra));
    let baseline = legacy::capture(&old, &graph("old"), &extra);
    legacy::restore(&baseline, &mut extra);
    assert!(!legacy::needed(&extra));
    assert_eq!(extra["modules"][0]["chainIds"][0]["boundaryFp"], "old");
    let mut changed = graph("new");
    codial_classifier::incremental::domains::detect(&mut changed, &extra);
    assert_eq!(changed["domainChanges"]["d"], json!(["boundary"]));
    extra.get_mut("modules").unwrap()[0]["chainIds"][0]["boundaryFp"] = json!("new");
    legacy::restore(&baseline, &mut extra);
    assert_eq!(extra["modules"][0]["chainIds"][0]["boundaryFp"], "new");
}
