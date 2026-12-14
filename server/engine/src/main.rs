use codial_engine::{fingerprints, match_routes};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn dispatch(request: Value) -> Value {
    let id = &request["id"];
    let error = |code: i32, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if request["jsonrpc"] != "2.0" || !id.is_u64() || !request["method"].is_string() {
        return error(-32600, "Invalid Request");
    }
    let params = &request["params"];
    let result = match request["method"].as_str() {
        Some("engine.initialize") => Some(json!({"version":1})),
        Some("routes.match") => match_routes(params),
        Some("files.fingerprints") => fingerprints(params),
        _ => return error(-32601, "Method not found"),
    };
    match result {
        Some(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        None => error(-32602, "Invalid params"),
    }
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let reply = match serde_json::from_str(&line?) {
            Ok(value) => dispatch(value),
            Err(_) => {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
            }
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_in_stable_order() {
        let pairs = match_routes(&json!({
            "endpoints": ["GET /璁㈠崟", "POST /orders", "GET /璁㈠崟"],
            "requests": ["DELETE /orders", "GET /璁㈠崟", "POST /orders"]
        }));
        assert_eq!(pairs, Some(json!([[1, 0], [1, 2], [2, 1]])));
    }

    #[test]
    fn rejects_bad_inputs_without_crashing() {
        assert_eq!(match_routes(&json!({"endpoints": [],"requests":[1]})), None);
        let req = json!({"jsonrpc":"2.0","id":2,"method":"unknown"});
        assert_eq!(dispatch(req)["error"]["code"], -32601);
    }
}
