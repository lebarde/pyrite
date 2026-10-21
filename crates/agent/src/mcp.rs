//! MCP server over stdio: JSON-RPC 2.0, one message per line. Tools map onto commands, so an
//! agent can do everything a person can, and check its work with `inspect_document`.

use std::io::{BufRead, Write};

use pyrite_engine::Session;
use serde_json::{Value, json};

pub const PROTOCOL_VERSION: &str = "2025-06-18";

fn tools() -> Value {
    json!([
        {"name": "list_commands", "description": "Every command: id, label, location, shortcut, params, example.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "execute", "description": "Run one command by id with its params. A failed command changes nothing.",
         "inputSchema": {"type": "object", "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]}},
        {"name": "batch", "description": "Run commands in order; stops at the first error and says which step failed.",
         "inputSchema": {"type": "object", "properties": {"steps": {"type": "array", "items": {"type": "object",
            "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]}}}, "required": ["steps"]}},
        {"name": "get_text", "description": "The document's plain text.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "inspect_document", "description": "Structure as JSON: blocks, kinds, selection, undo list.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "open_document", "description": "Open a file (inside the read root when confined).",
         "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}},
        {"name": "save_document", "description": "Save to a file (inside the write root when confined); the extension picks the format.",
         "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}},
    ])
}

fn call_tool(s: &mut Session, name: &str, args: &Value) -> Result<Value, String> {
    let req = |method: &str, params: Value| json!({"method": method, "params": params});
    let r = match name {
        "list_commands" => crate::protocol::handle(s, &req("engine.commands", json!({}))),
        "execute" => crate::protocol::handle(s, &req("engine.execute", args.clone())),
        "batch" => crate::protocol::handle(s, &req("engine.batch", args.clone())),
        "get_text" => crate::protocol::handle(s, &req("document.getText", json!({}))),
        "inspect_document" => crate::protocol::handle(s, &req("document.inspect", json!({}))),
        "open_document" => crate::protocol::handle(s, &req("file.open", args.clone())),
        "save_document" => crate::protocol::handle(s, &req("file.saveAs", args.clone())),
        other => return Err(format!("unknown tool `{}`", other.chars().take(60).collect::<String>())),
    };
    if r.get("ok") == Some(&Value::Bool(true)) {
        Ok(r.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(r.get("error").and_then(Value::as_str).unwrap_or("error").to_string())
    }
}

/// One JSON-RPC message → its reply (`None` for notifications).
pub fn handle_message(s: &mut Session, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let id = id?; // notifications (no id) get no reply
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "pyrite", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Drive Pyrite through its commands: list_commands, then execute or batch. \
                             Check your work with inspect_document. A failed command changes nothing.",
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            // Tool failures are results with isError, so the agent reads and corrects them.
            Ok(match call_tool(s, name, &args) {
                Ok(v) => json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            })
        }
        _ => Err(
            json!({"code": -32601, "message": format!("method not found: {}", method.chars().take(60).collect::<String>())}),
        ),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    })
}

/// Serve MCP on stdin/stdout until stdin closes.
pub fn serve_stdio(s: &mut Session) -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle_message(s, &msg),
            Err(_) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}})),
        };
        if let Some(r) = reply {
            writeln!(stdout, "{r}").map_err(|e| e.to_string())?;
            stdout.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_engine::sample::sample_document;

    #[test]
    fn initialize_list_and_call() {
        let mut s = Session::new(sample_document());
        let r =
            handle_message(&mut s, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})).unwrap();
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(handle_message(&mut s, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let r = handle_message(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        assert!(r["result"]["tools"].as_array().unwrap().len() >= 5);
        let r = handle_message(
            &mut s,
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "execute", "arguments": {"command": "text.insert", "params": {"text": "Hi "}}}}),
        )
        .unwrap();
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert!(s.tab.doc.plain_text().starts_with("Hi "));
    }

    #[test]
    fn errors_are_readable_results() {
        let mut s = Session::new(sample_document());
        let r = handle_message(
            &mut s,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "execute", "arguments": {"command": "nope"}}}),
        )
        .unwrap();
        assert_eq!(r["result"]["isError"], true);
        let r = handle_message(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "bogus"})).unwrap();
        assert_eq!(r["error"]["code"], -32601);
    }
}
