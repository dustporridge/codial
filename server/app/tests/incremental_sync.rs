use codial_app::workflows::{projects::AddProject, workspace, Workspace};
use serde_json::{json, Value};
use std::{collections::HashMap, fs};

/// Reproducible local baseline. Byte counts cover the serialized queue page, not model tokens.
#[test]
fn review_baseline() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    workspace::init(dir.path(), &[])?;
    let project = dir.path().join("backend");
    fs::create_dir(&project)?;
    for i in 0..12 {
        fs::write(
            project.join(format!("Worker{i}.java")),
            format!("class Worker{i} {{ public void run() {{}} }}"),
        )?;
    }
    let (ws, cold) = Workspace::open(dir.path().into())?.import_project(AddProject {
        path: project.to_string_lossy().into_owned(),
        id: None,
        name: None,
        stacks: Some(vec!["java".into()]),
    })?;
    let measure = |label: &str, data: &Value| -> anyhow::Result<Value> {
        let q = HashMap::from([("projectId".into(), "backend".into())]);
        let page = ws.review_read("classify/queue", &q, data)?;
        assert!(page["nextOffset"].is_null());
        let state = ws.sync_state(data, Some("backend"))?;
        let status = ws.layer_status(data, Some("backend"))?;
        assert_eq!(page["total"], state["summary"]["l1Pending"]);
        assert_eq!(page["total"], status["l1"]["reviewQueueTotal"]);
        assert_eq!(
            page["reasonCounts"],
            state["projects"][0]["l1"]["reasonCounts"]
        );
        assert_eq!(page["reasonCounts"], status["projects"][0]["reasonCounts"]);
        assert_eq!(state["summary"]["l3Pending"], status["l3"]["pending"]);
        assert_eq!(state["summary"]["l5Pending"], status["l5"]["pending"]);
        eprintln!(
            "{}",
            json!({
                "label":label,
                "scanUs":data["scanStats"]["projects"]["backend"]["timings"],
                "pending":state["summary"]["l1Pending"],
                "queue":page["total"],"queueBytes":serde_json::to_vec(&page)?.len(),
                "layerStatus":status["l1"]["reviewQueueTotal"]
            })
        );
        Ok(page)
    };
    let initial = measure("cold", &cold)?;
    assert_eq!(initial["total"], 12);
    let classify_agent = |row: &Value| {
        ws.agent_review(
            "classify/units",
            json!({
                "decisions":[{
                    "target":{"unitId":row["unitId"]},"role":{"category":"support"},
                    "fingerprint":row["fingerprint"],"evidence":[row["evidenceRef"]],
                    "reason":"This worker is infrastructure."
                }]
            }),
        )
    };
    let worker = initial["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["symbol"] == "Worker1")
        .unwrap();
    classify_agent(worker)?;
    let decisions: Vec<Value> = initial["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|u| u["unitId"] != worker["unitId"])
        .map(|u| {
            json!({
                "target":{"unitId":u["unitId"]},"role":{"category":"support"},
                "source":"human","step":"baseline","confidence":1
            })
        })
        .collect();
    ws.review_write("classify/units", json!({"decisions":decisions}))?;
    let warm = ws.scan()?;
    assert_eq!(measure("warm", &warm)?["total"], 0);
    fs::write(
        project.join("Worker0.java"),
        "class Worker0 { public void run() {} public void stop() {} }",
    )?;
    let changed = ws.scan()?;
    assert_eq!(measure("one-human-edit", &changed)?["total"], 0);
    let state = ws.sync_state(&changed, None)?;
    assert_eq!(state["needsAgent"], false);
    assert_eq!(state["needsHuman"], true);
    assert_eq!(state["summary"]["humanPending"], 1);
    let human = ws.review_read(
        "classify/queue",
        &HashMap::from([("mode".into(), "interactive".into())]),
        &changed,
    )?;
    assert_eq!(human["total"], 1);
    assert_eq!(human["items"][0]["humanLocked"], true);
    assert_eq!(human["items"][0]["reasonTag"], "stale-override");
    // Queue reads must not acknowledge a stale decision.
    assert_eq!(ws.sync_state(&ws.load()?, None)?, state);
    fs::write(
        project.join("Worker1.java"),
        "class Worker1 { public void run() {} public void stop() {} }",
    )?;
    let edited = ws.scan()?;
    let pending = measure("one-agent-edit", &edited)?;
    assert_eq!(pending["total"], 1);
    assert_eq!(pending["items"][0]["unitId"], worker["unitId"]);
    assert_eq!(pending["items"][0]["reasonTag"], "stale-override");
    classify_agent(&pending["items"][0])?;
    let refreshed = ws.load()?;
    assert_eq!(measure("after-review", &refreshed)?["total"], 0);
    assert_eq!(
        ws.sync_state(&refreshed, None)?["summary"]["humanPending"],
        1
    );
    Ok(())
}

#[test]
fn route_change_requires_independent_module_and_domain_confirmation() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    workspace::init(dir.path(), &[])?;
    let project = dir.path().join("backend");
    fs::create_dir(&project)?;
    let write = |path: &str| {
        fs::write(project.join("OrderApi.java"), format!(
        "@RestController class OrderApi {{ @GetMapping(\"{path}\") public String list() {{return \"ok\";}} }}"
    ))
    };
    write("/orders")?;
    let (ws, initial) = Workspace::open(dir.path().into())?.import_project(AddProject {
        path: project.to_string_lossy().into_owned(),
        id: None,
        name: None,
        stacks: Some(vec!["java".into()]),
    })?;
    let module = |ws: &Workspace, facts: &Value| -> anyhow::Result<Workspace> {
        let page = ws.module_plan(
            "module_plan_context",
            &json!({"projectId":"backend","filter":"pending"}),
        )?;
        assert_eq!(page["total"], 1);
        let id = &page["chains"][0]["chainId"];
        let (next,_) = ws.configure("module_plan_propose",json!({"projectId":"backend","revision":page["revision"],"apply":true,
            "modules":[{"name":"Orders","id":"orders","summary":"orders","rationale":"entry",
                "chainIds":[{"chainId":id,"name":"list"}],"evidence":[{"kind":"chain","id":id}]}]
        }),facts)?;
        Ok(next)
    };
    let domain = |ws: &Workspace| -> anyhow::Result<Workspace> {
        let facts = ws.load()?;
        let state = ws.sync_state(&facts, None)?;
        let (next, _) = ws.configure(
            "business-domains/propose",
            json!({"revision":state["revision"],"apply":true,
            "domains":[{"id":"sales","name":"Sales","summary":"Sales","rationale":"Order entry",
                "members":[{"projectId":"backend","moduleId":"orders","scope":"all","role":"core"}],
                "evidence":[{"kind":"module","id":"orders"}]}]}),
            &facts,
        )?;
        Ok(next)
    };
    let ws = module(&ws, &initial)?;
    assert_eq!(
        ws.sync_state(&ws.load()?, None)?["summary"]["unassignedConfirmedModules"],
        1
    );
    let ws = domain(&ws)?;
    let clean = ws.sync_state(&ws.scan()?, None)?;
    assert_eq!(clean["summary"]["l3Pending"], 0);
    assert_eq!(clean["summary"]["l5Pending"], 0);
    write("/sales/orders")?;
    let changed = ws.scan()?;
    let state = ws.sync_state(&changed, None)?;
    assert_eq!(state["summary"]["l3Changed"], 1);
    assert_eq!(state["summary"]["l3Pending"], 1);
    assert_eq!(state["summary"]["dirtyDomains"], 1);
    let ws = module(&ws, &changed)?;
    let intermediate = ws.sync_state(&ws.load()?, None)?;
    assert_eq!(intermediate["summary"]["l3Pending"], 0);
    assert_eq!(intermediate["summary"]["l5Pending"], 1);
    domain(&ws)?;
    let reopened = Workspace::open(dir.path().into())?;
    let state = reopened.sync_state(&reopened.load()?, None)?;
    assert_eq!(state["summary"]["l5Pending"], 0);
    assert_eq!(state["summary"]["l3Pending"], 0);
    Ok(())
}
