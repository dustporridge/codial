//! An isolated local ACP roundtrip. The parent process never edits user settings.
use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use codial_app::workflows::workspace::init;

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
async fn workspace_explorer_round_trip() {
    // The registry is global. Never point this test at the desktop user's real home.
    if std::env::var_os("CODIAL_EXPLORER_CHILD").is_none() {
        let home = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("CODIAL_HOME", home.path())
            .env("CODIAL_EXPLORER_CHILD", home.path())
            .args([
                "--exact",
                "http::spec_tests::workspace_explorer_round_trip",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(home.path().join("verified").is_file());
        return;
    }
    let home = PathBuf::from(std::env::var_os("CODIAL_EXPLORER_CHILD").unwrap());
    assert_eq!(
        home,
        PathBuf::from(std::env::var_os("CODIAL_HOME").unwrap())
    );
    let ws = codial_app::workflows::registry::closed_workspace().unwrap();
    let state = Service::new(ws.clone(), ws.load().unwrap(), false);
    let api = build_router(state, None).unwrap();
    let current = "/api/workspace";
    let board = "/api/workbench";
    let projects = "/api/projects";
    assert!(ok(&api, current, Value::Null).await["workspace"].is_null());
    assert_eq!(request(&api, "/api/specs", Value::Null).await.0, 409);
    assert_eq!(
        request(&api, "/api/workspaces/create", json!({})).await.0,
        400
    );
    let root = home.join("测试目录 A");
    let open = json!({"root":root, "initialize":true, "name":"平台"});
    ok(&api, current, open.clone()).await;
    assert_eq!(ok(&api, current, Value::Null).await["root"], json!(root));
    assert!(root.join(".codial/state.sqlite3").is_file());
    assert_eq!(ok(&api, board, Value::Null).await["projects"], json!([]));
    for path in [
        "",
        "..",
        "../outside",
        "a/b",
        "a\\b",
        "C:app",
        "codial",
        ".git",
        ".codial",
    ] {
        let req = json!({"root":root, "path":path, "create":true});
        assert_eq!(request(&api, projects, req).await.0, 400, "{path}");
    }
    let create = json!({"root":root, "path":"backend", "create":true});
    ok(&api, projects, create.clone()).await;
    let dir = root.join("backend");
    assert!(dir.is_dir());
    std::fs::write(dir.join("app.py"), "def hello(): return 1").unwrap();
    assert_eq!(request(&api, projects, create.clone()).await.0, 400);
    assert_eq!(
        ok(&api, board, Value::Null).await["projects"][0]["id"],
        "backend"
    );
    ok(&api, "/api/scan", json!({})).await;
    let external = home.join("external");
    std::fs::create_dir(&external).unwrap();
    std::fs::write(external.join("App.java"), "class App { void run() {} }").unwrap();
    ok(
        &api,
        projects,
        json!({"root":root, "path":external, "scan":true}),
    )
    .await;
    let facts = ok(&api, "/api/facts?workbench=1", Value::Null).await;
    assert_eq!(facts["workbench"]["projects"].as_array().unwrap().len(), 2);
    assert_eq!(facts["units"].as_array().unwrap().len(), 2);
    let second = home.join("B");
    ok(&api, current, json!({"root":second, "initialize":true})).await;
    assert_eq!(request(&api, projects, create).await.0, 409);
    assert!(!second.join("backend").exists());
    assert_eq!(ok(&api, board, Value::Null).await["projects"], json!([]));
    ok(&api, current, open.clone()).await;
    assert_eq!(
        ok(&api, "/api/workspaces", Value::Null)
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        ok(&api, board, Value::Null).await["projects"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    ok(&api, "/api/projects/remove", json!({"id":"backend"})).await;
    assert!(dir.join("app.py").is_file());
    assert_eq!(
        ok(&api, board, Value::Null).await["projects"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let legacy = home.join("legacy");
    std::fs::create_dir_all(legacy.join("codial")).unwrap();
    std::fs::create_dir_all(legacy.join(".codial")).unwrap();
    std::fs::write(legacy.join(".codial/.spec.lock"), "").unwrap();
    let file = legacy.join("codial/workspace.json");
    let raw=json!({"version":1,"name":"original","projects":[{"id":"external","path":external}],"modules":[]}).to_string();
    std::fs::write(&file, &raw).unwrap();
    let request_open = json!({"root":legacy,"initialize":true,"name":"22"});
    ok(&api, current, json!({"root":legacy})).await;
    let missing = home.join("missing");
    assert_eq!(request(&api, current, json!({"root":missing})).await.0, 400);
    assert!(!missing.exists());
    assert_eq!(ok(&api, current, Value::Null).await["root"], json!(legacy));
    ok(&api, current, open).await;
    assert_eq!(ok(&api, current, Value::Null).await["root"], json!(root));
    ok(&api, current, request_open.clone()).await;
    assert_eq!(
        ok(&api, board, Value::Null).await["projects"][0]["id"],
        "external"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), raw);
    assert_eq!(
        codial_found::registration::read(&legacy).unwrap().name,
        "original"
    );
    std::fs::write(file, "invalid").unwrap();
    ok(&api, current, request_open).await;
    std::fs::write(home.join("verified"), "ok").unwrap();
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
    codial_agent::managed::acp_config::upsert(serde_json::from_value(json!({"id":"spec-fixture","name":"Fixture","command":path.trim(),"enabled":true,"args":[fixture,stamp]})).unwrap()).unwrap();
    init(root, &[]).unwrap();
    let ws = Workspace::open(root.to_owned()).unwrap();
    let facts = ws.load().unwrap();
    let state = Service::new(ws, facts, false);
    let api = build_router(state.clone(), None).unwrap();
    let specs = "/api/specs";
    let link = "/api/specs/link";
    let scope = json!({"kind":"workspace"});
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
    let permission = format!("/api/acp/sessions/{sid}/permission-mode");
    assert_eq!(
        ok(&api, &permission, json!({"mode":"turbo"})).await["permissionMode"],
        "turbo"
    );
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
    req["action"] = json!("propose");
    req["section"] = Value::Null;
    req["document"] = json!("execution");
    req["replacement"] = json!("- T1 task");
    let p = ok(&api, link, req.clone()).await;
    req["action"] = json!("adopt");
    req["proposalId"] = p["proposal"]["id"].clone();
    let applied = ok(&api, link, req.clone()).await;
    assert_eq!(applied["record"]["stage"], "draft");
    assert_eq!(applied["record"]["definition"]["execution"], "- T1 task");
    req["revision"] = json!(3);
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
    let edit = json!({"action":"save","workspace":key,"id":r["id"],"revision":3,"owner":scope,"title":"edited","impacts":[],"spec":"- AC1 manually changed","execution":""});
    ok(&api, specs, edit).await;
    req["revision"] = json!(4);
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
    let planning = ok(&api, "/api/acp/sessions", json!({"agentId":"spec-fixture","scope":"workspace","profile":"spec-plan","permissionMode":"turbo"})).await;
    assert_eq!(planning["permissionMode"], "turbo");
    state.acp.close_session(planning["sessionId"].as_str().unwrap()).await;
    let ordinary = ok(&api, "/api/acp/sessions", json!({"agentId":"spec-fixture","scope":"workspace","permissionMode":"review"})).await;
    assert_eq!(ordinary["permissionMode"], "review");
    let ordinary_id = ordinary["sessionId"].as_str().unwrap();
    let permission = format!("/api/acp/sessions/{ordinary_id}/permission-mode");
    for mode in ["auto", "turbo", "review"] {
        assert_eq!(ok(&api, &permission, json!({"mode":mode})).await["permissionMode"], mode);
        let live = state.acp.get_session(ordinary_id).await.unwrap();
        assert_eq!(json!(live.permission_mode()), mode);
    }
    state.acp.close_session(ordinary_id).await;
    std::fs::write(home.join("verified"), "ok").unwrap();
}

async fn verify_notes(api: &Router, key: &Value, root: &std::path::Path, scope: &Value) {
    let path = "/api/knowledge";
    let url = format!(
        "/api/knowledge?workspace={}&scope=%7B%22kind%22%3A%22workspace%22%7D",
        key.as_str().unwrap()
    );
    let v = ok(api, &url, Value::Null).await;
    let mut body = json!({"workspace":key,"scope":scope,"action":"generate","agentId":"spec-fixture","base":v["base"],"stamp":v["stamp"]});
    let draft = ok(api, path, body.clone()).await;
    assert_eq!(draft["proposal"]["content"], "# Draft");
    assert!(!root.join(".codial/project.md").exists());
    body["proposalId"] = draft["proposal"]["id"].clone();
    body["action"] = json!("adopt");
    let saved = ok(api, path, body.clone()).await;
    let note = root.join(".codial/project.md");
    assert_eq!(saved["content"], "# Draft");
    assert_eq!(ok(api, &url, Value::Null).await["content"], "# Draft");
    assert_eq!(request(api, path, body.clone()).await.0, 409);
    let mut r = ok(
        api,
        "/api/specs",
        json!({"workspace":key,"action":"create","associations":[{"scope":scope,"role":"core"}],"title":"accepted update","spec":"- AC1 check","execution":"- T1 fix verified-note"}),
    )
    .await;
    body["action"] = json!("generate");
    body["specId"] = r["id"].clone();
    body["revision"] = r["revision"].clone();
    body["base"] = saved["base"].clone();
    assert_eq!(request(api, path, body.clone()).await.0, 409);
    for op in ["run", "progress", "done"] {
        r = ok(
            api,
            "/api/specs",
            json!({"action":op,"id":r["id"],"revision":r["revision"],"workspace":key,"done":["T1"]}),
        )
        .await;
    }
    let refreshed = ok(api, &url, Value::Null).await;
    assert_eq!(refreshed["factsChanged"], true);
    body["stamp"] = refreshed["stamp"].clone();
    body["revision"] = r["revision"].clone();
    let proposal = ok(api, path, body.clone()).await;
    assert_eq!(proposal["proposal"]["content"], "# Updated");
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "# Draft");
    body["proposalId"] = proposal["proposal"]["id"].clone();
    body["action"] = json!("adopt");
    ok(api, path, body).await;
    assert_eq!(std::fs::read_to_string(note).unwrap(), "# Updated");
}
