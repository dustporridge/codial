use codial_classifier::{
    incremental::{feedback_units, ChangeSet},
    planning::{domains, modules},
    review::{classify_queue, Decision, Reviews},
};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};

fn stale(reviews: &mut Reviews, id: &str, method: Option<&str>, source: &str) {
    let d: Decision = serde_json::from_value(json!({
        "target":{"unitId":id,"method":method}, "role":{"category":"component","layer":"function"},
        "source":source,"step":"test","confidence":1,"fingerprint":"old"
    }))
    .unwrap();
    reviews.decisions.insert(d.target.key(), d);
}

#[test]
fn agent_and_human_tasks_are_deduplicated_per_unit_and_filtered_per_target() -> anyhow::Result<()> {
    let facts = json!({"units":[
        {"projectId":"p","id":"p:u","role":{"category":"unclassified"},
            "methods":[{"name":"manual"},{"name":"auto"}]},
        {"projectId":"p","id":"p:locked","role":{"category":"unclassified"}},
        {"projectId":"p","id":"p:both","role":{"category":"support"},
            "methods":[{"name":"run"}]},
        {"projectId":"q","id":"q:other","role":{"category":"unclassified"}}
    ]});
    let mut reviews = Reviews::default();
    stale(&mut reviews, "p:u", None, "agent");
    stale(&mut reviews, "p:u", Some("manual"), "human");
    stale(&mut reviews, "p:u", Some("auto"), "agent");
    stale(&mut reviews, "p:locked", None, "human");
    stale(&mut reviews, "p:both", None, "human");
    stale(&mut reviews, "p:both", Some("run"), "agent");
    stale(&mut reviews, "p:missing", None, "agent");
    let graph = json!({"projects":[{"id":"p"},{"id":"q"}]});
    let changes = ChangeSet::evaluate(&facts, &graph, &reviews, &BTreeMap::new(), Some("p"));
    let summary = &changes.projects["p"].l1;
    assert_eq!(changes.projects.len(), 1);
    assert_eq!(summary.pending, 2);
    assert_eq!(summary.human_pending, 3);
    assert_eq!(summary.stale_decisions, 6);
    assert_eq!(summary.orphan_decisions, 1);
    let queue = |mode: &str| {
        classify_queue(
            &facts,
            &reviews,
            &Default::default(),
            &HashMap::from([
                ("projectId".into(), "p".into()),
                ("mode".into(), mode.into()),
            ]),
        )
    };
    let page = queue("review")?;
    assert_eq!(page["total"], summary.pending);
    assert_eq!(page["reasonCounts"], json!({"stale-override":2}));
    assert_eq!(page["items"][0]["unitId"], "p:both");
    assert_eq!(page["items"][0]["humanLocked"], true);
    assert_eq!(page["items"][0]["staleMethods"], json!(["run"]));
    assert_eq!(page["items"][1]["staleMethods"], json!(["auto"]));
    assert_eq!(page["items"][1]["lockedMethods"], json!(["manual"]));
    let manual = queue("human")?;
    assert_eq!(manual["total"], summary.human_pending);
    assert_eq!(manual["items"][2]["staleMethods"], json!(["manual"]));
    assert_eq!(queue("interactive")?["total"], 3);
    Ok(())
}

#[test]
fn feedback_conflicts_and_exclusions_use_the_same_primary_reason() -> anyhow::Result<()> {
    let graph = json!({"projects":[{"id":"p"}]});
    let facts = json!({"units":[
        {"projectId":"p","id":"f","role":{"category":"unclassified"}},
        {"projectId":"p","id":"r","role":{"category":"unclassified"},"signals":{"classification":{"conflict":true}}},
        {"projectId":"p","id":"m","role":{"category":"data"},"methodRoles":{"run":{"state":"conflicted"}}},
        {"projectId":"p","id":"n","role":{"category":"data","roleSource":"guess"}},
        {"projectId":"p","id":"g","role":{"category":"component","roleSource":"graph"},"signals":{"component":{"review":true}}},
        {"projectId":"p","id":"t","role":{"category":"unclassified"},"signals":{"scope":"test"}},
        {"projectId":"p","id":"c","role":{"category":"unclassified"},"signals":{"contract":true}},
        {"projectId":"p","id":"gen","role":{"category":"unclassified"},"signals":{"scope":"generated"}}
    ]});
    let extra = BTreeMap::from([(
        "layerFeedback".into(),
        json!([
            {"toLayer":"L1","targets":[{"kind":"unit","id":"f"}]},
            {"toLayer":"L1","status":"resolved","targets":[{"kind":"unit","id":"m"}]},
            {"toLayer":"L2","targets":[{"kind":"unit","id":"r"}]}
        ]),
    )]);
    let reviews = Reviews::default();
    let changes = ChangeSet::evaluate(&facts, &graph, &reviews, &extra, None);
    let summary = &changes.projects["p"].l1;
    let expected =
        json!({"upstream-feedback":1,"rule-conflict":1,"low-confidence":2,"conflicted-methods":1});
    assert_eq!(json!(summary.reason_counts), expected);
    assert_eq!(summary.pending, 5);
    let feedback = feedback_units(extra.get("layerFeedback"));
    for filters in [
        HashMap::new(),
        HashMap::from([("countsOnly".into(), "true".into())]),
    ] {
        let queue = classify_queue(&facts, &reviews, &feedback, &filters)?;
        assert_eq!(queue["reasonCounts"], expected);
        assert_eq!(queue["total"], summary.pending);
    }
    Ok(())
}

#[test]
fn plan_contexts_and_status_agree_for_missing_references_and_locks() -> anyhow::Result<()> {
    let facts = json!({
        "functionalChains":(["assigned","inherited","auto","orphan"].map(|id| json!({"id":id,"projectId":"p"}))),
        "domains":{"domains":[
            {"projectId":"p","id":"a","chainIds":[{"chainId":"assigned"},{"chainId":"inherited","inherited":true}]},
            {"projectId":"p","id":"auto:b","chainIds":[{"chainId":"auto"}]}
        ]}
    });
    let graph = json!({"projects":[{"id":"p"},{"id":"q"}],"modules":[
    {"projectId":"p","id":"a"},{"projectId":"p","id":"auto:b"},
    {"projectId":"p","id":"c"},{"projectId":"p","id":"manual"}],
    "businessDomains":[
        {"id":"changed","confirmedBy":"agent","members":[{"projectId":"p","moduleId":"a"},{"projectId":"p","moduleId":"gone"}]},
        {"id":"locked","confirmedBy":"human","dirty":true,"members":[{"projectId":"p","moduleId":"manual"}]},
        {"id":"other","confirmedBy":"agent","dirty":true,"members":[{"projectId":"q","moduleId":"missing"}]}
    ]});
    let mut extra = BTreeMap::from([(
        "modules".into(),
        json!([
            {"id":"a","projectId":"p","confirmedBy":"agent","chainIds":[{"chainId":"gone"}]},
            {"id":"manual","projectId":"p","confirmedBy":"human","chainIds":[{"chainId":"gone2"}]}
        ]),
    )]);
    let changes = ChangeSet::evaluate(&facts, &graph, &Reviews::default(), &extra, Some("p"));
    let l3 = &changes.projects["p"].l3;
    assert_eq!(l3.confirmed_chains, 1);
    assert_eq!(l3.auto_inherited_chains, 1);
    assert_eq!(l3.pending, 2);
    assert_eq!(l3.stale_module_chains, 2);
    assert_eq!(l3.human_pending, 1);
    let ctx = modules::plan(
        "p",
        &facts,
        &mut extra,
        "module_plan_context",
        &json!({"filter":"auto"}),
    )?;
    assert_eq!(ctx["total"], l3.pending);
    assert_eq!(changes.l5.human.len(), 1);
    assert_eq!(changes.l5.dirty.len(), 1);
    assert_eq!(changes.l5.dirty[0].missing_members, 1);
    assert_eq!(changes.l5.unassigned.len(), 1);
    let context = |filter: &str| {
        domains::context(
            &graph,
            "business_domain_plan_context",
            &json!({"filter":filter}),
        )
    };
    let dirty = context("dirty")?;
    assert_eq!(dirty["total"], 1);
    assert_eq!(dirty["modules"][0]["id"], "a");
    assert_eq!(
        dirty["businessDomains"][0]["members"][1]["moduleId"],
        "gone"
    );
    assert_eq!(dirty["businessDomains"][1]["humanLocked"], true);
    assert_eq!(context("unassigned")?["modules"][0]["id"], "c");
    Ok(())
}
