//! Probe only saved servers, without invoking any of their tools.
use crate::managed::capabilities::Server;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
};

struct Probe<'a> {
    server: &'a Server,
    child: Option<Child>,
    reader: Option<BufReader<tokio::io::Take<tokio::process::ChildStdout>>>,
    session: Option<String>,
}
impl Probe<'_> {
    async fn exchange(&mut self, request: Value) -> Result<Value> {
        let mut text = request.to_string();
        let notify = request.get("id").is_none();
        if let Some(child) = &mut self.child {
            text.push('\n');
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(text.as_bytes())
                .await?;
            if notify {
                return Ok(Value::Null);
            }
            loop {
                text.clear();
                ensure!(
                    self.reader.as_mut().unwrap().read_line(&mut text).await? > 0,
                    "MCP 进程退出或输出超限"
                );
                let result: Value = serde_json::from_str(&text)?;
                if result["id"] == request["id"] {
                    return response(result);
                }
            }
        }
        let mut cmd = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
        cmd.kill_on_drop(true).args([
            "-q",
            "--silent",
            "--fail",
            "--max-time",
            "10",
            "--max-filesize",
            "2097152",
            "-i",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json, text/event-stream",
            "-H",
            "MCP-Protocol-Version: 2025-06-18",
        ]);
        if let Some(session) = &self.session {
            cmd.arg("-H").arg(format!("Mcp-Session-Id: {session}"));
        }
        let out = cmd
            .arg("--data-binary")
            .arg(text)
            .arg("--url")
            .arg(&self.server.command)
            .output()
            .await?;
        ensure!(out.status.success(), "MCP HTTP 连接失败，请检查地址和认证");
        if notify {
            return Ok(Value::Null);
        }
        let raw = String::from_utf8(out.stdout)?;
        let (headers, body) = raw
            .split_once("\r\n\r\n")
            .context("MCP HTTP 响应缺少头部")?;
        for line in headers.lines() {
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("mcp-session-id")
                    && value.trim().bytes().all(|b| b.is_ascii_graphic())
                {
                    self.session = Some(value.trim().to_owned());
                }
            }
        }
        let value = serde_json::from_str::<Value>(body)
            .ok()
            .or_else(|| {
                body.lines()
                    .filter_map(|l| {
                        serde_json::from_str::<Value>(l.strip_prefix("data:")?.trim()).ok()
                    })
                    .find(|v| v["id"] == request["id"])
            })
            .context("无法解析 MCP 响应")?;
        ensure!(value["id"] == request["id"], "MCP 响应 ID 不匹配");
        response(value)
    }
}
fn response(mut value: Value) -> Result<Value> {
    ensure!(value.get("result").is_some(), "MCP 请求被拒绝");
    Ok(value["result"].take())
}
pub async fn tools(server: &Server) -> Result<Value> {
    let mut probe = Probe {
        server,
        child: None,
        reader: None,
        session: None,
    };
    if server.transport == "stdio" {
        let mut cmd = Command::new(&server.command);
        for (k, v) in &server.env {
            cmd.env(
                k,
                std::env::var(v).with_context(|| format!("缺少环境变量 {v}"))?,
            );
        }
        let mut child = cmd
            .args(&server.args)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        probe.reader = Some(BufReader::new(child.stdout.take().unwrap().take(2097152)));
        probe.child = Some(child);
    }
    probe.exchange(json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"codial","version":"1"}}})).await?;
    probe
        .exchange(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await?;
    let mut names = vec![];
    let mut params = json!({});
    for id in 2..=33 {
        let page = probe
            .exchange(json!({"jsonrpc":"2.0","method":"tools/list","id":id,"params":params}))
            .await?;
        for tool in page["tools"].as_array().context("缺少 MCP 工具列表")? {
            if let Some(name) = tool["name"].as_str() {
                names.push(name.to_owned());
            }
        }
        let Some(cursor) = page["nextCursor"].as_str() else {
            return Ok(json!({"tools":names}));
        };
        params = json!({"cursor":cursor});
    }
    anyhow::bail!("工具清单超过 32 页")
}
