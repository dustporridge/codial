use codial_classifier::{
    incremental::{chains, ChangeSet},
    planning::modules,
    review::Reviews,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[test]
fn directed_edges_are_distinct_from_business_boundaries() -> anyhow::Result<()> {
    let mut fc = json!({"projectId":"p","id":"fc:u#a","anchorUnitId":"u","anchorMethod":"a",
        "entries":[{"method":"GET","path":"/order"}],"methodIds":["u#a","u#b","u#c"],
        "callEdges":[["u#a","u#b"],["u#b","u#c"]],"tables":["order"]});
    let annotate = |fc: &mut Value| chains::annotate(&Value::Null, std::slice::from_mut(fc));
    annotate(&mut fc);
    let original = fc.clone();
    let mut extra = BTreeMap::new();
    let graph = json!({"projects":[{"id":"p"}]});
    let ctx = |fc: &Value, extra: &mut BTreeMap<String, Value>, filter: &str| {
        modules::plan(
            "p",
            &json!({"functionalChains":[fc],"domains":{"domains":extra.get("modules")}}),
            extra,
            "module_plan_context",
            &json!({"filter":filter}),
        )
    };
    let save = |fc: &Value, extra: &mut BTreeMap<String, Value>| -> anyhow::Result<()> {
        let revision = ctx(fc, extra, "all")?["revision"].clone();
        modules::plan(
            "p",
            &json!({"functionalChains":[fc]}),
            extra,
            "module_plan_propose",
            &json!({
                "revision":revision,"apply":true,"modules":[{"name":"Order","id":"order","summary":"orders","rationale":"entry",
                "chainIds":[{"chainId":fc["id"],"name":"order"}],"evidence":[{"kind":"chain","id":fc["id"]}]}]
            }),
        )?;
        Ok(())
    };
    save(&fc, &mut extra)?;
    let counts = |fc: &Value, extra: &BTreeMap<String, Value>| {
        let data = json!({"functionalChains":[fc],"domains":{"domains":extra["modules"]}});
        let set = ChangeSet::evaluate(&data, &graph, &Reviews::default(), extra, None);
        json!(set.projects["p"].l3)
    };
    fc["methodIds"] = json!(["u#b", "u#a", "u#c"]);
    annotate(&mut fc);
    assert_eq!(fc["topologyFp"], original["topologyFp"]);
    fc["callEdges"] = json!([["u#a", "u#c"], ["u#c", "u#b"]]);
    annotate(&mut fc);
    assert_ne!(fc["topologyFp"], original["topologyFp"]);
    assert_eq!(counts(&fc, &extra)["driftedChains"], 1);
    assert_eq!(ctx(&fc, &mut extra, "pending")?["total"], 0);
    fc["tables"] = json!(["refund"]);
    annotate(&mut fc);
    assert_eq!(counts(&fc, &extra)["pending"], 1);
    assert_eq!(
        ctx(&fc, &mut extra, "pending")?["chains"][0]["reasonTag"],
        "boundary-changed"
    );
    let mut manual = extra.clone();
    manual.get_mut("modules").unwrap()[0]["confirmedBy"] = json!("human");
    assert_eq!(ctx(&fc, &mut manual, "pending")?["total"], 0);
    assert_eq!(counts(&fc, &manual)["humanPending"], 1);
    save(&fc, &mut extra)?;
    assert_eq!(counts(&fc, &extra)["pending"], 0);
    Ok(())
}
