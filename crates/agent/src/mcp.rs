//! MCP server over stdio: JSON-RPC 2.0, one message per line. Tools map onto commands, so an
//! agent can do everything a person can, and check its work with `inspect_document`.
//!
//! One generic `execute` tool, not one tool per command: about 200 commands would exceed what
//! clients list (and cost every turn their schemas); `list_commands` answers each command's
//! JSON Schema (all of them, an area's, or one), and a wrong parameter is refused with a
//! message naming it and the accepted ones (docs/mcp.md).

use std::io::{BufRead, Write};

use pyrite_engine::Session;
use serde_json::{Value, json};

/// The version of MCP answered, whichever a client offers: it may then refuse, as the protocol says.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

fn tools(s: &Session) -> Value {
    let ids: Vec<&str> = s.registry().all().iter().map(|c| c.id).collect();
    json!([
        {"name": "list_commands",
         "description": "Commands with their parameters' JSON Schema (`schema`), a one-line summary (`params`) and an \
                         example. Give `command` for one, `area` (`file`, `format`…) for an area's; none: all.",
         "inputSchema": {"type": "object", "properties": {
            "command": {"type": "string", "description": "a command id"},
            "area": {"type": "string", "description": "the part of ids before the dot"}},
            "additionalProperties": false}},
        {"name": "execute",
         "description": "Run one command by id; `params` follow its schema (list_commands). Unknown or mistyped \
                         parameters are refused, naming them. A failed command changes nothing.",
         "inputSchema": {"type": "object", "properties": {"command": {"type": "string", "enum": ids}, "params": {"type": "object"}}, "required": ["command"]}},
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
        "list_commands" => return Ok(list_commands(s, args)),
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

/// The commands `args` asks for (`command`, `area`, else all), each with its schema.
fn list_commands(s: &Session, args: &Value) -> Value {
    let one = args.get("command").and_then(Value::as_str);
    let area = args.get("area").and_then(Value::as_str);
    let all = s.registry().describe();
    let keep = |c: &Value| {
        let id = c.get("id").and_then(Value::as_str).unwrap_or("");
        one.is_none_or(|o| o == id) && area.is_none_or(|a| id.split('.').next() == Some(a))
    };
    Value::Array(all.as_array().map_or(Vec::new(), |a| a.iter().filter(|c| keep(c)).cloned().collect()))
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
        "tools/list" => Ok(json!({"tools": tools(s)})),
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

    /// R3: each command's schema reaches the agent, and a wrong parameter is named.
    #[test]
    fn schemas_are_listed_and_wrong_parameters_named() {
        let mut s = Session::new(sample_document());
        let call = |s: &mut Session, name: &str, args: Value| {
            let r = handle_message(
                s,
                &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}),
            )
            .unwrap();
            let text = r["result"]["content"][0]["text"].as_str().unwrap().to_string();
            (r["result"]["isError"] == true, text)
        };
        let (err, text) = call(&mut s, "list_commands", json!({"command": "file.rename"}));
        assert!(!err);
        let listed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["schema"]["required"], json!(["to"]));
        let (_, text) = call(&mut s, "list_commands", json!({"area": "format"}));
        let listed: Value = serde_json::from_str(&text).unwrap();
        assert!(listed.as_array().unwrap().iter().all(|c| c["id"].as_str().unwrap().starts_with("format.")));
        let (err, text) = call(&mut s, "execute", json!({"command": "text.insert", "params": {"txt": "Hi"}}));
        assert!(err && text.contains("`txt`") && text.contains("`text`"), "{text}");
        let tools = handle_message(&mut s, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let execute = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "execute").unwrap();
        assert!(execute["inputSchema"]["properties"]["command"]["enum"].as_array().unwrap().len() > 100);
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
