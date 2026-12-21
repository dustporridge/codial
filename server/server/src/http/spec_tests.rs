//! An isolated local ACP roundtrip. The parent process never edits user settings.
use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use codial_application::workspace::init;
use codial_infra::LocalStore;
use tower::ServiceExt;

async fn request(router: &Router, path: &str, body: Value) -> (u16, Value) {
    let req = if body.is_null() {
        Request::get(path).body(Body::empty()).unwrap()
    } else {
        Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let res = router.clone().oneshot(req).await.unwrap();
    let code = res.status().as_u16();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (code, serde_json::from_slice(&bytes).unwrap())
}
async fn ok(router: &Router, path: &str, body: Value) -> Value {
    let (code, v) = request(router, path, body).await;
    assert_eq!(code, 200, "{path} {v}");
    v
}

#[tokio::test]
async fn paired_documents_and_local_acp() {
    if std::env::var_os("CODIAL_LINK_CHILD").is_none() {
        let home = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("CODIAL_HOME", home.path())
            .env("CODIAL_LINK_CHILD", home.path())
            .args([
                "--exact",
                "http::spec_tests::paired_documents_and_local_acp",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(home.path().join("verified").is_file());
        return;
    }
    let home = PathBuf::from(std::env::var_os("CODIAL_LINK_CHILD").unwrap());
    assert_eq!(
        home,
        PathBuf::from(std::env::var_os("CODIAL_HOME").unwrap())
    );
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let stamp = root.join("fixture.txt");
    std::fs::write(&stamp, "ok").unwrap();
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/native/fixtures/acp-agent.mjs");
    let node = std::process::Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .expect("Node.js required for ACP fixture");
    let path = String::from_utf8(node.stdout).unwrap();
    codial_infra::acp_config::upsert(serde_json::from_value(json!({"id":"spec-fixture","name":"Fixture","command":path.trim(),"enabled":true,"args":[fixture,stamp]})).unwrap()).unwrap();
    init(&LocalStore, root, &[]).unwrap();
    let ws = Workspace::open(root.to_owned(), Arc::new(LocalStore)).unwrap();
    let facts = ws.load().unwrap();
    let state = Service::new(ws, facts, false);
    let api = build_router(state.clone(), None).unwrap();
    let specs = "/api/specs";
    let link = "/api/specs/link";
    let board = ok(&api, "/api/workbenches",json!({"root":root,"name":"项目 A","projectIds":[]})).await;
    let scope = json!({"kind":"workbench","workbenchId":board["id"]});
    let key = ok(&api, specs, Value::Null).await["workspace"].clone();
    let create = json!({"action":"create","workspace":key,"owner":scope,"title":"paired","impacts":[],"spec":"## 目标\n原文\n## 验收\n- AC1 校验","execution":""});
    let r = ok(&api, specs, create.clone()).await;
    let other = ok(&api, specs, create).await;
    let mut req =
        json!({"workspace":key,"id":r["id"],"revision":1,"action":"bind","agentId":"spec-fixture"});
    let chat = ok(&api, link, req.clone()).await["active"].clone();
    req["chatId"] = chat.clone();
    let history = ok(&api, "/api/acp/chats", Value::Null).await;
    assert_eq!(history["chats"][0]["specId"], r["id"]);
    req["action"] = json!("resume");
    assert_eq!(ok(&api, link, req.clone()).await["active"], chat);
    req["action"] = json!("bind");
    req["id"] = other["id"].clone();
    assert_eq!(request(&api, link, req.clone()).await.0, 409);
    req["id"] = r["id"].clone();
    let session=ok(&api,"/api/acp/sessions",json!({"workspace":key,"chatId":chat,"agentId":"spec-fixture","scope":"workspace","profile":"spec"})).await;
    let sid = session["sessionId"].as_str().unwrap();
    let active = state.acp.get_session(sid).await.unwrap();
    let mut rx = active.subscribe();
    let endpoint = format!("/api/acp/sessions/{sid}/prompt");
    assert_ne!(
        request(
            &api,
            &endpoint,
            json!({"content":"say-hello","specId":other["id"],"revision":1})
        )
        .await
        .0,
        200
    );
    ok(
        &api,
        &endpoint,
        json!({"content":"say-hello","specId":r["id"],"revision":1}),
    )
    .await;
    let mut answer = String::new();
    tokio::time::timeout(std::time::Duration::from_secs(12), async {
        loop {
            let event = serde_json::to_value(rx.recv().await.unwrap()).unwrap();
            if event["type"] == "message" {
                answer.push_str(event["text"].as_str().unwrap())
            }
            if event["type"] == "done" {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(answer, "hello-codial");
    let prompt = std::fs::read_to_string(root.join("fixture.txt.prompt")).unwrap();
    assert!(prompt.contains("原文") && prompt.contains(r["id"].as_str().unwrap()));
    let servers = std::fs::read_to_string(root.join("fixture.txt.servers")).unwrap();
    assert!(servers.contains("--read-only") && servers.contains("\"spec\""));
    req["action"] = json!("propose");
    req["document"] = json!("spec");
    req["section"] = json!("## 目标\n原文\n");
    req["replacement"] = json!(format!("## 目标\n{answer}\n"));
    let preview = ok(&api, link, req.clone()).await;
    assert_eq!(preview["record"], r);
    req["proposalId"] = preview["proposal"]["id"].clone();
    req["action"] = json!("adopt");
    let changed = ok(&api, link, req.clone()).await;
    assert_eq!(
        changed["record"]["definition"]["spec"],
        "## 目标\nhello-codial\n## 验收\n- AC1 校验"
    );
    assert_eq!(request(&api, link, req.clone()).await.0, 409);
    req["revision"] = json!(2);
    req["action"] = json!("confirm");
    ok(&api, link, req.clone()).await;
    req["revision"] = json!(3);
    req["action"] = json!("propose");
    req["section"] = Value::Null;
    req["document"] = json!("execution");
    req["replacement"] = json!("- T1 task");
    let p = ok(&api, link, req.clone()).await;
    req["action"] = json!("adopt");
    req["proposalId"] = p["proposal"]["id"].clone();
    let applied = ok(&api, link, req.clone()).await;
    assert_eq!(applied["record"]["stage"], "confirmed");
    assert_eq!(applied["record"]["definition"]["execution"], "- T1 task");
    req["revision"] = json!(4);
    req["action"] = json!("propose");
    req["replacement"] = json!("- T1 changed");
    let pending = ok(&api, link, req.clone()).await;
    let stored = ok(
        &api,
        link,
        json!({"action":"load","workspace":key,"id":r["id"]}),
    )
    .await;
    assert_eq!(stored["proposal"], pending["proposal"]);
    req["proposalId"] = stored["proposal"]["id"].clone();
    req["action"] = json!("reject");
    assert_eq!(
        ok(&api, link, req.clone()).await["record"],
        applied["record"]
    );
    req["action"] = json!("propose");
    let stale = ok(&api, link, req.clone()).await;
    req["proposalId"] = stale["proposal"]["id"].clone();
    let edit = json!({"action":"save","workspace":key,"id":r["id"],"revision":4,"owner":scope,"title":"edited","impacts":[],"spec":"- AC1 manually changed","execution":""});
    ok(&api, specs, edit).await;
    req["revision"] = json!(5);
    req["action"] = json!("adopt");
    assert_eq!(request(&api, link, req.clone()).await.0, 409);
    req["action"] = json!("reject");
    ok(&api, link, req.clone()).await;
    req["action"] = json!("unlink");
    assert!(ok(&api, link, req.clone()).await["active"].is_null());
    req["action"] = json!("resume");
    assert_eq!(request(&api, link, req).await.0, 409);
    assert!(state.acp.get_session(sid).await.is_err());
    verify_notes(&api, &key, root, &scope).await;
    std::fs::write(home.join("verified"), "ok").unwrap();
}

async fn verify_notes(api: &Router, key: &Value, root: &std::path::Path, scope: &Value) {
    let path = "/api/knowledge";
    let url = format!(
        "/api/knowledge?workspace={}&scope=%7B%22kind%22%3A%22workbench%22%2C%22workbenchId%22%3A%22{}%22%7D",
        key.as_str().unwrap(), scope["workbenchId"].as_str().unwrap()
    );
    let v = ok(api, &url, Value::Null).await;
    let mut body = json!({"workspace":key,"scope":scope,"action":"generate","agentId":"spec-fixture","base":v["base"],"stamp":v["stamp"]});
    let draft = ok(api, path, body.clone()).await;
    assert_eq!(draft["proposal"]["content"], "# Draft");
    assert!(!root.join(".codial/workbenches").exists());
    body["proposalId"] = draft["proposal"]["id"].clone();
    body["action"] = json!("adopt");
    let saved = ok(api, path, body.clone()).await;
    let note = std::fs::read_dir(root.join(".codial/workbenches")).unwrap().next().unwrap().unwrap().path().join("project.md");
    assert_eq!(saved["content"], "# Draft");
    let second = ok(api,"/api/workbenches",json!({"root":root,"name":"项目 B","projectIds":[]})).await;
    let other = url.replace(scope["workbenchId"].as_str().unwrap(),second["id"].as_str().unwrap());
    assert_eq!(ok(api,&other,Value::Null).await["content"],"");
    assert_eq!(ok(api,&url,Value::Null).await["content"],"# Draft");
    assert_eq!(request(api, path, body.clone()).await.0, 409);
    let mut r=ok(api,"/api/specs",json!({"workspace":key,"action":"create","associations":[{"scope":scope,"role":"core"}],"title":"accepted update","spec":"- AC1 check","execution":"- T1 fix"})).await;
    body["action"] = json!("generate");
    body["specId"] = r["id"].clone();
    body["revision"] = r["revision"].clone();
    body["base"] = saved["base"].clone();
    assert_eq!(request(api, path, body.clone()).await.0, 409);
    for op in [
        "confirm", "start", "progress", "review", "progress", "accept",
    ] {
        r=ok(api,"/api/specs",json!({"action":op,"id":r["id"],"revision":r["revision"],"workspace":key,"done":["T1"],"evidence":{"AC1":"verified-note"}})).await;
    }
    body["revision"] = r["revision"].clone();
    let proposal = ok(api, path, body.clone()).await;
    assert_eq!(proposal["proposal"]["content"], "# Updated");
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "# Draft");
    body["proposalId"] = proposal["proposal"]["id"].clone();
    body["action"] = json!("adopt");
    ok(api, path, body).await;
    assert_eq!(std::fs::read_to_string(note).unwrap(), "# Updated");
}
