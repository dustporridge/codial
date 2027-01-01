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
        assert!(state["summary"].get("l5Pending").is_none());
        assert!(status.get("l5").is_none());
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
fn route_change_requires_module_reconfirmation() -> anyhow::Result<()> {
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
        let (next, _) = ws.configure(
            "module_plan_propose",
            json!({"projectId":"backend","revision":page["revision"],"apply":true,
                "modules":[{"name":"Orders","id":"orders","summary":"orders","rationale":"entry",
                    "chainIds":[{"chainId":id,"name":"list"}],"evidence":[{"kind":"chain","id":id}]}]
            }),
            facts,
        )?;
        Ok(next)
    };
    let ws = module(&ws, &initial)?;
    let clean = ws.sync_state(&ws.scan()?, None)?;
    assert_eq!(clean["summary"]["l3Pending"], 0);
    assert_eq!(clean["needsAgent"], false);
    write("/sales/orders")?;
    let changed = ws.scan()?;
    let state = ws.sync_state(&changed, None)?;
    assert_eq!(state["summary"]["l3Changed"], 1);
    assert_eq!(state["summary"]["l3Pending"], 1);
    let ws = module(&ws, &changed)?;
    let after = ws.sync_state(&ws.load()?, None)?;
    assert_eq!(after["summary"]["l3Pending"], 0);
    let reopened = Workspace::open(dir.path().into())?;
    let state = reopened.sync_state(&reopened.load()?, None)?;
    assert_eq!(state["summary"]["l3Pending"], 0);
    assert_eq!(state["needsAgent"], false);
    Ok(())
}

#[test]
fn legacy_workspace_domains_and_historical_domain_specs_remain_compatible() -> anyhow::Result<()> {
    use codial_app::workflows::{spec_bridge, workbench_view};
    use codial_shared::{Scope, Target};
    use codial_spec::explorer::{commands, store::LocalSpecs};

    let dir = tempfile::tempdir()?;
    workspace::init(dir.path(), &[])?;
    let backend = dir.path().join("backend");
    let frontend = dir.path().join("frontend");
    fs::create_dir(&backend)?;
    fs::create_dir(&frontend)?;
    fs::create_dir_all(backend.join("src/main/resources"))?;
    fs::write(
        backend.join("src/main/resources/application.yml"),
        "server:\n  port: 8080\n",
    )?;
    fs::write(
        backend.join("OrderApi.java"),
        "@RestController class OrderApi { @GetMapping(\"/api/orders\") public String list() { return \"ok\"; } }",
    )?;
    fs::create_dir_all(frontend.join("src/router"))?;
    fs::create_dir_all(frontend.join("src/views"))?;
    fs::write(
        frontend.join("package.json"),
        r#"{"name":"fe","dependencies":{"vue":"^3.4.0","vue-router":"^4.3.0"}}"#,
    )?;
    fs::write(
        frontend.join("vite.config.ts"),
        "export default { server: { proxy: { '/api': 'http://localhost:8080' } } };",
    )?;
    fs::write(
        frontend.join("src/router/index.ts"),
        "import { createRouter, createWebHistory } from 'vue-router';\nimport OrdersView from '../views/OrdersView.vue';\nexport default createRouter({ history: createWebHistory(), routes: [{ path: '/orders', component: OrdersView }] });",
    )?;
    fs::write(
        frontend.join("src/views/OrdersView.vue"),
        "<template><button @click=\"load\">Load</button></template>\n<script setup lang=\"ts\">\nasync function load() { return fetch('http://backend/api/orders'); }\n</script>",
    )?;

    let (ws, _) = Workspace::open(dir.path().into())?.import_project(AddProject {
        path: backend.to_string_lossy().into_owned(),
        id: Some("backend".into()),
        name: Some("Backend".into()),
        stacks: Some(vec!["java".into()]),
    })?;
    let (mut ws, _) = ws.import_project(AddProject {
        path: frontend.to_string_lossy().into_owned(),
        id: Some("frontend".into()),
        name: Some("Frontend".into()),
        stacks: Some(vec!["vue".into(), "typescript".into()]),
    })?;

    // Simulate historical L5 fields persisted in workspace config.
    let prev = ws.config.clone();
    ws.config.extra.insert(
        "businessDomains".into(),
        json!([{"id": "legacy-trade", "name": "历史交易域", "members": [{"projectId": "backend", "moduleId": "orders", "scope": "all"}]}]),
    );
    ws.config.extra.insert(
        "businessDomainDraft".into(),
        json!({"proposalId": "old-draft", "domains": []}),
    );
    ws.config
        .extra
        .insert("domainBaselines".into(), json!({"legacy-trade": {}}));
    codial_found::registration::save(dir.path(), &prev, &ws.config)?;

    let reopened = Workspace::open(dir.path().into())?;
    let facts = reopened.scan()?;
    let wb = workbench_view::project(&facts, &reopened.config);
    assert_eq!(wb["projects"].as_array().unwrap().len(), 2);
    assert!(wb.get("businessDomains").is_none());
    // Cross-project contract edge between frontend and backend is preserved.
    assert!(
        wb["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["label"].as_str().is_some_and(|l| l.contains("/api/orders"))),
        "expected cross-project edge in workbench: {wb}"
    );

    // Keep historical data readable, but reject new feedback from the retired layer.
    let error = reopened
        .submit_layer_feedback(json!({"fromLayer":"L5","toLayer":"L3"}), &facts)
        .unwrap_err();
    assert!(error.to_string().contains("fromLayer"));

    let targets = spec_bridge::note_scopes(&reopened, &facts);
    assert!(targets.iter().any(|t| matches!(t.scope, Scope::Module { .. })));
    assert!(!targets.iter().any(|t| matches!(t.scope, Scope::Domain { .. })));
    // By default only workspace and project notes auto-update.
    let notes = spec_bridge::note_sync_state(&reopened, &facts, &json!({}))?;
    assert_eq!(notes["total"], 3);

    // Simulate a historical Spec associated with a retired `Scope::Domain`.
    let key = spec_bridge::key(&reopened);
    let store = LocalSpecs::open(dir.path())?;
    let legacy_targets = vec![Target {
        scope: Scope::Domain {
            domain_id: "legacy-trade".into(),
        },
        label: "历史交易域".into(),
    }];
    let created = commands::command(
        &store,
        &legacy_targets,
        json!({
            "action": "create",
            "workspace": key,
            "associations": [{"scope": {"kind": "domain", "domainId": "legacy-trade"}, "role": "core"}],
            "title": "历史业务域需求",
            "spec": "## 目标\n保留可读\n## 验收\n- AC1 兼容读取",
            "execution": "- T1 检查历史记录"
        }),
        store.new_id()?,
    )?;
    let spec_id = created["id"].as_str().unwrap();

    // Reading the historical Spec via spec_bridge succeeds and flags the retired domain in invalidScopes.
    let detail = spec_bridge::operate(
        &reopened,
        &facts,
        json!({"id": spec_id}),
        false,
        false,
        true,
    )?;
    assert_eq!(detail["record"]["definition"]["title"], "历史业务域需求");
    assert_eq!(
        detail["invalidScopes"],
        json!([{"kind": "domain", "domainId": "legacy-trade"}])
    );
    Ok(())
}
