use crate::{query::filter, Workspace};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const READ: &[&str] = &[
    "status", "facts", "units", "links", "entries", "chains", "tables", "modules",
];

fn execute(ws: &Workspace, request: &Value) -> Result<Value, (i32, String)> {
    let params = &request["params"];
    match request["method"].as_str() {
        Some("initialize") => Ok(json!({"protocolVersion":"2025-06-18",
            "capabilities":{"tools":{}},"serverInfo":{"name":"codial","version":env!("CARGO_PKG_VERSION")}})),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => {
            let tools:Vec<_> = READ.iter().map(|key| json!({
                "name":format!("codial_{key}"),"description":format!("Read Codial {key} from the current workspace"),
                "inputSchema":{"type":"object","properties":{"projectId":{"type":"string"},"kind":{"type":"string"},
                    "unitId":{"type":"string"},"chainId":{"type":"string"},"stack":{"type":"string"}}},
                "annotations":{"readOnlyHint":true}
            })).collect();
            Ok(json!({"tools":tools}))
        }
        Some("tools/call") => {
            let key = params["name"]
                .as_str()
                .and_then(|s| s.strip_prefix("codial_"))
                .filter(|k| READ.contains(k))
                .ok_or((-32602, "Unknown tool".into()))?;
            let args =
                serde_json::from_value(params.get("arguments").cloned().unwrap_or(json!({})))
                    .map_err(|_| (-32602, "Expected string filters".to_owned()))?;
            let facts = ws.load(false).map_err(|e| (-32603, e.to_string()))?;
            let result = match key {
                "status" => ws.status(&facts),
                "facts" => facts,
                _ => Value::Array(filter(&facts, key, &args)),
            };
            Ok(json!({"content":[{"type":"text","text":result.to_string()}]}))
        }
        _ => Err((-32601, "Unknown method".into())),
    }
}

pub fn run(ws: &Workspace) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?).unwrap_or(Value::Null);
        if request.get("id").is_none() && request["method"].is_string() {
            continue;
        }
        let mut response = json!({"jsonrpc":"2.0","id":request["id"]});
        if request.is_null() {
            response["error"] = json!({"code":-32700,"message":"Parse error"});
        } else if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
            response["error"] = json!({"code":-32600,"message":"Invalid request"});
        } else {
            match execute(ws, &request) {
                Ok(v) => response["result"] = v,
                Err((code, message)) => response["error"] = json!({"code":code,"message":message}),
            }
        }
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(())
}
