use super::{CodialClient, encode_path_segment};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    time::Duration,
};

pub fn endpoint(kind: &str, id: &str, action: &str) -> String {
    format!("{kind}/{}{}", encode_path_segment(id), action)
}

#[derive(Debug)]
pub(crate) struct AcpError(pub u16, pub String);
impl std::fmt::Display for AcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ACP {} · {}", self.0, self.1)
    }
}
impl std::error::Error for AcpError {}

#[derive(Debug)]
pub(crate) struct SubscribeFailed;
impl std::fmt::Display for SubscribeFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("无法订阅 Agent 事件")
    }
}
impl std::error::Error for SubscribeFailed {}

fn request_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "desktop-{}-{stamp}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

impl CodialClient {
    pub fn acp(&self, method: &str, path: &str, body: Value) -> Result<Value> {
        let full_path = format!("/api/acp/{path}");
        let req_str = (!body.is_null()).then(|| body.to_string());
        let started = std::time::Instant::now();
        let req = self
            .agent
            .request(method, &format!("{}{full_path}", self.base_url))
            .timeout(Duration::from_secs(120));
        let response = if let Some(ref payload) = req_str {
            req.set("Content-Type", "application/json")
                .send_string(payload)
        } else {
            req.call()
        };
        match response {
            Ok(resp) => {
                let status = resp.status();
                let val: Value = serde_json::from_reader(BufReader::new(resp.into_reader()))?;
                super::netlog::record(
                    method,
                    &full_path,
                    Some(status),
                    true,
                    started.elapsed().as_millis() as u64,
                    req_str.as_deref(),
                    &val.to_string(),
                );
                Ok(val)
            }
            Err(ureq::Error::Status(code, resp)) => {
                let v: Value = serde_json::from_reader(resp.into_reader()).unwrap_or_default();
                let msg = v["error"]
                    .as_str()
                    .or_else(|| v["message"].as_str())
                    .unwrap_or("请求失败");
                super::netlog::record(
                    method,
                    &full_path,
                    Some(code),
                    false,
                    started.elapsed().as_millis() as u64,
                    req_str.as_deref(),
                    &v.to_string(),
                );
                Err(AcpError(code, msg.to_owned()).into())
            }
            Err(err) => {
                let msg = err.to_string();
                super::netlog::record(
                    method,
                    &full_path,
                    None,
                    false,
                    started.elapsed().as_millis() as u64,
                    req_str.as_deref(),
                    &msg,
                );
                Err(err.into())
            }
        }
    }

    pub fn run_task(
        &self,
        id: &str,
        body: Value,
        mut emit: impl FnMut(Value) -> bool,
    ) -> Result<()> {
        let path = if id == "__node__" {
            "node/tasks".to_owned()
        } else {
            endpoint("agents", id, "/tasks")
        };
        let started = self.acp("POST", &path, body)?;
        let seq = started["id"].as_u64().context("未返回任务编号")?;
        loop {
            let mut tasks = self.acp("GET", "tasks", Value::Null)?;
            let task = tasks[id].take();
            if task["id"] != seq {
                bail!("任务已被替换，请刷新设置");
            }
            let running = matches!(
                task["status"].as_str(),
                Some("running" | "saving" | "cancelling")
            );
            if !emit(task) || !running {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(550));
        }
    }

    // Open the subscription before submitting a turn. Dropping the reader after
    // done keeps the server session alive without accumulating idle listeners.
    pub fn turn(
        &self,
        sid: &str,
        mut prompt: Value,
        mut emit: impl FnMut(Value) -> bool,
    ) -> Result<()> {
        let path = endpoint("sessions", sid, "/events");
        let stream = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout_read(Duration::from_secs(55))
            .build()
            .get(&format!("{}/api/acp/{path}", self.base_url))
            .set("Accept", "text/event-stream")
            .call()
            .context(SubscribeFailed)?;
        let id = prompt["requestId"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(request_id);
        prompt["requestId"] = json!(id);
        let lookup = || self.acp("GET", &endpoint("turns", &id, ""), Value::Null);
        let result = match self.acp("POST", &endpoint("sessions", sid, "/prompt"), prompt) {
            Ok(reply) => reply,
            Err(err)
                if err
                    .downcast_ref::<AcpError>()
                    .is_some_and(|e| (400..500).contains(&e.0)) =>
            {
                return Err(err);
            }
            Err(err) => {
                let receipt = lookup().unwrap_or_default();
                if receipt["state"] != "notExecuted" {
                    emit(json!({"type":"accepted","chatId":receipt["chatId"],"requestId":id}));
                }
                return Err(err.context(format!(
                    "请求 {id} 回执丢失，状态 {}，未重发",
                    receipt["state"]
                )));
            }
        };
        emit(json!({"type":"accepted","chatId":result["chatId"],"requestId":id}));
        if result["duplicate"].is_object() {
            bail!(
                "请求已受理，状态 {}，请刷新会话",
                result["duplicate"]["state"]
            );
        }
        let mut terminal = None;
        let read = read_turn(BufReader::new(stream.into_reader()), |v| {
            if matches!(v["type"].as_str(), Some("done" | "error")) {
                terminal = Some(v);
                true
            } else {
                emit(v)
            }
        });
        if result["requestId"] == id && (terminal.is_some() || read.is_err()) {
            // The ACP terminal event can race the recorder's SQLite commit.
            for attempt in 0..100 {
                let Ok(receipt) = lookup() else { break };
                match receipt["state"].as_str() {
                    Some("preparing" | "dispatching") if terminal.is_some() => {
                        if attempt == 99 {
                            bail!("请求 {id} 尚未确认保存，请稍后刷新会话");
                        }
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    Some("notExecuted") => {
                        let mut event = terminal
                            .take()
                            .unwrap_or_else(|| json!({"type":"error","message":"消息未发送"}));
                        event["notExecuted"] = true.into();
                        emit(event);
                        return Ok(());
                    }
                    Some("outcomeUnknown")
                        if terminal.as_ref().is_some_and(|e| e["type"] == "done") =>
                    {
                        bail!("请求 {id} 的执行结果未确认，请核对会话，未自动重发");
                    }
                    _ => break,
                }
            }
        }
        read?;
        if let Some(event) = terminal {
            emit(event);
        }
        Ok(())
    }
}

fn read_turn(reader: impl BufRead, mut emit: impl FnMut(Value) -> bool) -> Result<()> {
    let mut data = String::new();
    let mut syncing = false;
    for line in reader.lines() {
        let line = line?;
        if let Some(part) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(part.trim_start());
        } else if line.is_empty() && !data.is_empty() {
            let mut event: Value = serde_json::from_str(&data).context("无法解析 Agent 事件")?;
            data.clear();
            let finished = matches!(event["type"].as_str(), Some("done" | "error"));
            if event["update"]["sessionUpdate"] == "codial_sync" {
                syncing = event["update"]["status"] == "syncing";
            }
            if finished && syncing {
                event["notExecuted"] = true.into();
            }
            if !emit(event) || finished {
                return Ok(());
            }
        }
    }
    bail!("Agent 事件流中断，未自动重发。请检查会话状态。")
}

#[test]
fn stream_handles_heartbeat_permission_chunks_and_terminal_event() {
    let raw = ": alive\r\n\r\ndata: {\"type\":\"permission_request\"}\r\n\r\ndata: {\"type\":\"message\",\ndata: \"text\":\"你好\"}\n\ndata: {\"type\":\"done\"}\n\ndata: invalid\n\n";
    let mut events = vec![];
    read_turn(raw.as_bytes(), |v| {
        events.push(v);
        true
    })
    .unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[1]["text"], "你好");
    assert!(read_turn("data: {}\n\n".as_bytes(), |_| true).is_err());
}

#[test]
#[ignore = "requires an isolated local Codial server running tests/native/fixtures/acp-agent.mjs"]
fn mock_acp_round_trip() -> Result<()> {
    let url = std::env::var("CODIAL_FIXTURE_URL")?;
    anyhow::ensure!(url.starts_with("http://127.0.0.1:"));
    let client = CodialClient::new(url);
    let agents = client.acp("GET", "agents", Value::Null)?;
    anyhow::ensure!(agents["agents"][0]["id"] == "desktop-fixture");
    let agent = &agents["agents"][0];
    let mut caps = client.acp("GET", "capabilities", Value::Null)?;
    caps["skills"] = json!([{"name":"demo","agents":["desktop-fixture"],"enabled":true,"content":"local fixture"}]);
    caps["servers"] = json!([{"name":"demo","agents":[],"transport":"stdio","enabled":false,"command":agent["command"],"args":agent["args"],"env":{}}]);
    let saved = client.acp("PUT", "capabilities", caps.clone())?;
    assert_eq!(saved["skills"], caps["skills"]);
    assert_eq!(saved["servers"], caps["servers"]);
    assert!(client.acp("PUT", "capabilities", caps).is_err());
    let probe = client.acp("POST", "mcp/demo/test", json!({}))?;
    assert_eq!(probe["tools"][0], "fixture_read");
    let network = client.acp(
        "PUT",
        "settings",
        json!({"proxyUrl":null,"npmRegistry":"system"}),
    )?;
    assert_eq!(network["npmRegistry"], "system");
    let defaults = client.acp("PUT", "permission-mode", json!({"mode":"review"}))?;
    assert_eq!(defaults["permissionMode"], "review");
    let mut last = Value::Null;
    client.run_task(
        "desktop-fixture",
        json!({"action":"list-auth-methods"}),
        |v| {
            last = v;
            true
        },
    )?;
    assert_eq!(last["status"], "waiting", "{last}");
    assert_eq!(last["result"]["authMethods"][0]["id"], "browser");
    client.run_task(
        "desktop-fixture",
        json!({"action":"authenticate","methodId":"browser"}),
        |v| {
            last = v;
            true
        },
    )?;
    assert_eq!(last["status"], "completed", "{last}");
    client.run_task("desktop-fixture", json!({"action":"verify"}), |v| {
        last = v;
        true
    })?;
    assert_eq!(last["status"], "completed", "{last}");
    let session = client.acp(
        "POST",
        "sessions",
        json!({"agentId":"desktop-fixture","scope":"workspace","permissionMode":"review"}),
    )?;
    let id = session["sessionId"].as_str().context("session")?;
    assert_eq!(
        session["capabilities"]["session"]["modes"]["currentModeId"],
        "ask"
    );
    let mode = client.acp(
        "POST",
        &endpoint("sessions", id, "/config"),
        json!({"key":"$mode","value":"code"}),
    )?;
    assert_eq!(mode["mode"], "code");
    let mut events = vec![];
    client.turn(
        id,
        json!({"scope":"workspace","content":"say-hello"}),
        |event| {
            events.push(event);
            true
        },
    )?;
    assert_eq!(events[0]["type"], "accepted");
    assert!(
        events.iter().any(|e| e["text"] == "hello-codial"),
        "{events:?}"
    );
    assert_eq!(events.last().unwrap()["type"], "done");
    // The server writes the response via an independent SSE subscriber.
    let mut history = Value::Null;
    for _ in 0..40 {
        history = client.acp("GET", "chats", Value::Null)?;
        if history["chats"][0]["messageCount"] == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(history["chats"][0]["messageCount"], 2);
    let record = client.acp(
        "GET",
        &endpoint("chats", history["chats"][0]["id"].as_str().unwrap(), ""),
        Value::Null,
    )?;
    assert_eq!(record["chat"]["messages"][1]["text"], "hello-codial");
    let mut requested = false;
    client.turn(
        id,
        json!({"scope":"workspace","content":"request permission"}),
        |event| {
            if event["type"] == "permission_request" {
                requested = true;
                client
                    .acp(
                        "POST",
                        &endpoint("sessions", id, "/permission"),
                        json!({"requestId":event["requestId"],"cancelled":true}),
                    )
                    .unwrap();
                client
                    .acp("POST", &endpoint("sessions", id, "/cancel"), Value::Null)
                    .unwrap();
            }
            true
        },
    )?;
    assert!(requested);
    client.acp("DELETE", &endpoint("sessions", id, ""), Value::Null)?;
    Ok(())
}

#[test]
fn only_terminal_events_before_sync_commit_restore_the_draft() {
    for ready in [true, false] {
        let mut stream = String::new();
        for status in ["syncing", "ready"] {
            if status == "ready" && !ready {
                continue;
            }
            stream.push_str(&format!(
                "data: {}\n\n",
                json!({"type":"update","update":{"sessionUpdate":"codial_sync","status":status}})
            ));
        }
        stream.push_str("data: {\"type\":\"error\"}\n\n");
        let mut events = vec![];
        read_turn(stream.as_bytes(), |v| {
            events.push(v);
            true
        })
        .unwrap();
        assert_eq!(events.last().unwrap()["notExecuted"] == true, !ready);
    }
}
