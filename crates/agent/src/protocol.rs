//! The control protocol: one JSON request, one JSON reply. Pure (no I/O), so it is tested
//! directly and shared by the TCP channel, the MCP bridge and the UI.
//!
//! Request: `{"id": any, "method": "engine.execute", "params": {"command": "text.insert", "params": {...}}}`
//! Reply:   `{"id": any, "ok": true, "result": ...}` or `{"id": any, "ok": false, "error": "message"}`

use pyrite_engine::{Session, catalog};
use serde_json::{Value, json};

/// Steps one `engine.batch` may carry.
pub const MAX_BATCH: usize = 10_000;

/// Answer one request. It never fails: whatever is wrong with `req` is said in the reply.
pub fn handle(s: &mut Session, req: &Value) -> Value {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
    let reply = dispatch(s, method, &params);
    // The session keeps a log of what agents asked (Inspect Agent Control).
    let asked = if method == "engine.execute" {
        params.get("command").and_then(Value::as_str).unwrap_or(method)
    } else {
        method
    };
    if asked != "tools.agentControl" {
        s.agents.record(asked, reply.as_ref().err().map(String::as_str));
    }
    match reply {
        Ok(result) => json!({"id": id, "ok": true, "result": result}),
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    }
}

fn dispatch(s: &mut Session, method: &str, params: &Value) -> Result<Value, String> {
    match method {
        "" => Err("`method` is required".into()),
        "engine.execute" => {
            let command = params.get("command").and_then(Value::as_str).ok_or("`params.command` is required")?;
            let p = params.get("params").cloned().unwrap_or_else(|| json!({}));
            s.run(command, &p).map_err(|e| e.to_string())
        }
        "engine.batch" => {
            let steps = params.get("steps").and_then(Value::as_array).ok_or("`params.steps` (array) is required")?;
            if steps.len() > MAX_BATCH {
                return Err(format!("at most {MAX_BATCH} steps"));
            }
            let mut results = Vec::new();
            for (i, step) in steps.iter().enumerate() {
                let command =
                    step.get("command").and_then(Value::as_str).ok_or(format!("step {i}: `command` is required"))?;
                let p = step.get("params").cloned().unwrap_or_else(|| json!({}));
                // A batch stops at the first error and says where; earlier steps stay done.
                let r = s.run(command, &p).map_err(|e| format!("step {i} ({command}): {e}"))?;
                results.push(r);
            }
            Ok(Value::Array(results))
        }
        "engine.commands" => Ok(s.registry().describe()),
        "engine.parity" => Ok(catalog::parity(s.registry())),
        "document.inspect" => s.run("document.inspect", &json!({})).map_err(|e| e.to_string()),
        // Any other method is a command id: `{"method": "format.bold"}` works.
        other => s.run(other, params).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_engine::sample::sample_document;

    #[test]
    fn execute_batch_and_errors() {
        let mut s = Session::new(sample_document());
        let r =
            handle(&mut s, &json!({"id": 1, "method": "engine.execute", "params": {"command": "document.getText"}}));
        assert_eq!(r["ok"], true);
        let r = handle(
            &mut s,
            &json!({"id": 2, "method": "engine.batch", "params": {"steps": [
            {"command": "caret.docEnd"}, {"command": "text.insert", "params": {"text": "!"}}]}}),
        );
        assert_eq!(r["ok"], true, "{r}");
        assert!(s.tab.doc.plain_text().ends_with('!'));
        let r = handle(&mut s, &json!({"id": 3, "method": "nope.nope"}));
        assert_eq!((r["id"].clone(), r["ok"].clone()), (json!(3), json!(false)));
        assert!(r["error"].as_str().unwrap().contains("unknown command"));
    }

    /// Inspect Agent Control: the requests agents made are logged in the session.
    #[test]
    fn agent_requests_are_logged() {
        let mut s = Session::new(sample_document());
        handle(&mut s, &json!({"id": 1, "method": "engine.execute", "params": {"command": "caret.docEnd"}}));
        handle(&mut s, &json!({"id": 2, "method": "nope.nope"}));
        let r = handle(&mut s, &json!({"id": 3, "method": "tools.agentControl"}));
        let r = &r["result"];
        assert_eq!((r["count"].clone(), r["failed"].clone()), (json!(2), json!(1)));
        assert_eq!(r["recent"][0]["command"], json!("caret.docEnd"));
        assert_eq!(r["recent"][1]["ok"], json!(false));
        assert_eq!(r["listening"], json!(false));
    }

    #[test]
    fn junk_requests_get_errors() {
        let mut s = Session::new(sample_document());
        for junk in
            [json!(null), json!([]), json!({"method": 5}), json!({"method": "engine.batch", "params": {"steps": 3}})]
        {
            assert_eq!(handle(&mut s, &junk)["ok"], false, "{junk}");
        }
    }
}
