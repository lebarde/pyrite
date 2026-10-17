# 05 · L5 `agent` : canal de contrôle et serveur MCP

Ce qui rend l'application **pilotable** par un script, un test ou un agent IA, sans
fenêtre et sans focus clavier. Voir [`../doc/07-pilotage-par-agents.md`](../doc/07-pilotage-par-agents.md)
et [`../doc/15-securite.md`](../doc/15-securite.md).

Trois modules, une seule logique :

| Module | Rôle |
|---|---|
| `protocol` | Fonction pure `handle(&mut Session, &Value) -> Value` : la requête JSON → la réponse. Testée sans réseau. |
| `control` | Serveur TCP **local** (`127.0.0.1`), une requête JSON par ligne, protégé par une clé aléatoire de 256 bits écrite dans un fichier `0600`. Limites : ligne ≤ 1 Mio, 30 s pour s'authentifier, connexion fermée sur JSON invalide. |
| `mcp` | Serveur [Model Context Protocol](https://modelcontextprotocol.io) sur stdio (JSON-RPC 2.0, une ligne par message) : les commandes deviennent des outils pour un agent. |

L'interface graphique (L6) branche le **même** `protocol::handle` sur sa propre session et
ajoute ses méthodes `ui.*` (clic, touche, capture d'écran). Un agent pilote donc l'application
headless (`{{app}}-cli mcp`) ou la fenêtre ouverte, avec le même vocabulaire.

<!-- file: crates/agent/Cargo.toml -->
````toml
[package]
name = "{{app}}-agent"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} L5: control channel and MCP server"

[dependencies]
{{app}}-engine = { workspace = true }
serde_json = { workspace = true }
getrandom = { workspace = true }

[lints]
workspace = true
````

<!-- file: crates/agent/src/lib.rs -->
````rust
//! L5: drive a [`Session`](`{{app}}_engine::Session`) from outside: the keyed local control
//! channel ([`control`]) and the MCP server ([`mcp`]), both over [`protocol::handle`].
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod control;
pub mod mcp;
pub mod protocol;
````

<!-- file: crates/agent/src/protocol.rs -->
````rust
//! The control protocol: one JSON request, one JSON reply. Pure (no I/O), so it is tested
//! directly and shared by the TCP channel, the MCP bridge and the UI.
//!
//! Request: `{"id": any, "method": "engine.execute", "params": {"command": "text.insert", "params": {...}}}`
//! Reply:   `{"id": any, "ok": true, "result": ...}` or `{"id": any, "ok": false, "error": "message"}`

use {{app}}_engine::{Session, catalog};
use serde_json::{Value, json};

/// Steps one `engine.batch` may carry.
pub const MAX_BATCH: usize = 10_000;

pub fn handle(s: &mut Session, req: &Value) -> Value {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
    match dispatch(s, method, &params) {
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
    use {{app}}_engine::sample::sample_document;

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
        assert!(s.doc.plain_text().ends_with('!'));
        let r = handle(&mut s, &json!({"id": 3, "method": "nope.nope"}));
        assert_eq!((r["id"].clone(), r["ok"].clone()), (json!(3), json!(false)));
        assert!(r["error"].as_str().unwrap().contains("unknown command"));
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
````

<!-- file: crates/agent/src/control.rs -->
````rust
//! The control channel: JSON lines over TCP on 127.0.0.1, each request carrying the window's
//! key (or one `{"method": "auth", "key": …}` per connection). The key is 256 random bits,
//! written to `<profile>/control-key.local-<port>` (mode 0600 on Unix) and removed on exit.
//!
//! Any local program (and possibly a web page) can reach a loopback port: hence the key, the
//! line limit, the authentication deadline and closing the connection on invalid JSON (so an
//! HTTP request sent to the port can't run anything).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use {{app}}_engine::Session;
use serde_json::{Value, json};

pub const MAX_LINE: usize = 1024 * 1024;
pub const AUTH_DEADLINE: Duration = Duration::from_secs(30);

/// The profile folder: `{{APP}}_PROFILE_DIR`, else the platform's settings folder.
pub fn profile_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("{{APP}}_PROFILE_DIR") {
        return Some(PathBuf::from(d));
    }
    if cfg!(target_os = "windows") {
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("{{App}}"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/{{App}}"));
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|c| c.join("{{app}}"))
}

pub fn key_path(port: u16) -> Option<PathBuf> {
    profile_dir().map(|d| d.join(format!("control-key.local-{port}")))
}

/// 256 random bits as hex.
pub fn new_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no system randomness: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Removes the key file when dropped (the window or server closed).
pub struct KeyFile(PathBuf);

impl Drop for KeyFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn write_key(path: &Path, key: &str) -> Result<KeyFile, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(key.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(KeyFile(path.to_path_buf()))
}

/// Constant-time comparison (the key is a secret).
fn same_key(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Read one line of at most `MAX_LINE` bytes. `Ok(None)` at end of stream.
fn read_line(r: &mut impl BufRead) -> Result<Option<String>, String> {
    let mut buf = Vec::new();
    let n = r.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut buf).map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE {
        return Err("line too long".into());
    }
    String::from_utf8(buf).map(Some).map_err(|_| "not UTF-8".into())
}

/// What answers a request: the headless session below, or the window's UI thread (the desktop
/// app forwards requests to it through a channel).
pub type Handler = Arc<dyn Fn(&Value) -> Value + Send + Sync>;

/// A handler over a shared headless session.
pub fn session_handler(session: Arc<Mutex<Session>>) -> Handler {
    Arc::new(move |req: &Value| {
        // A poisoned lock means a thread panicked while holding it: the session is still
        // consistent (Session::run restores on panic), so keep going.
        let mut s = session.lock().unwrap_or_else(|p| p.into_inner());
        crate::protocol::handle(&mut s, req)
    })
}

/// Serve one connection until it closes or misbehaves.
pub fn serve_connection(stream: TcpStream, handler: &Handler, key: &str) {
    let _ = stream.set_read_timeout(Some(AUTH_DEADLINE));
    let Ok(write_half) = stream.try_clone() else { return };
    let mut out = write_half;
    let mut reader = BufReader::new(stream);
    let mut authorised = false;
    let started = std::time::Instant::now();
    let reply = |out: &mut TcpStream, v: Value| -> bool { writeln!(out, "{v}").and_then(|_| out.flush()).is_ok() };
    loop {
        if !authorised && started.elapsed() > AUTH_DEADLINE {
            return;
        }
        let line = match read_line(&mut reader) {
            Ok(Some(l)) => l,
            Ok(None) => return,
            Err(e) => {
                reply(&mut out, json!({"ok": false, "error": e}));
                return;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            reply(&mut out, json!({"ok": false, "error": "invalid JSON"}));
            return;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let given = if req.get("method").and_then(Value::as_str) == Some("auth") {
            req.get("key").or_else(|| req.get("params").and_then(|p| p.get("key")))
        } else {
            req.get("key")
        };
        if let Some(k) = given.and_then(Value::as_str) {
            if !same_key(k, key) {
                reply(&mut out, json!({"id": id, "ok": false, "error": "unauthorized"}));
                return;
            }
            if !authorised {
                authorised = true;
                let _ = reader.get_ref().set_read_timeout(None);
            }
        }
        if !authorised {
            reply(&mut out, json!({"id": id, "ok": false, "error": "unauthorized"}));
            return;
        }
        if req.get("method").and_then(Value::as_str) == Some("auth") {
            if !reply(&mut out, json!({"id": id, "ok": true, "result": {}})) {
                return;
            }
            continue;
        }
        if !reply(&mut out, handler(&req)) {
            return;
        }
    }
}

/// Bind 127.0.0.1:`port`, write the key file, serve connections (one thread each) forever.
pub fn serve(handler: Handler, port: u16) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    let key = new_key()?;
    let path = key_path(port).ok_or("no profile folder: set {{APP}}_PROFILE_DIR")?;
    let _guard = write_key(&path, &key)?;
    eprintln!("control: listening on 127.0.0.1:{port}, key in {}", path.display());
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let (handler, key) = (Arc::clone(&handler), key.clone());
        std::thread::spawn(move || serve_connection(stream, &handler, &key));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use {{app}}_engine::sample::sample_document;

    fn roundtrip(lines: &[String]) -> Vec<Value> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = session_handler(Arc::new(Mutex::new(Session::new(sample_document()))));
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_connection(stream, &handler, "secret");
        });
        let mut c = TcpStream::connect(addr).unwrap();
        for l in lines {
            writeln!(c, "{l}").unwrap();
        }
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let replies: Vec<Value> =
            BufReader::new(c).lines().map_while(Result::ok).filter_map(|l| serde_json::from_str(&l).ok()).collect();
        server.join().unwrap();
        replies
    }

    #[test]
    fn requests_need_the_key() {
        let r = roundtrip(&[r#"{"id":1,"method":"document.inspect"}"#.into()]);
        assert_eq!(r[0]["error"], "unauthorized");
        let r = roundtrip(&[r#"{"id":1,"key":"wrong","method":"document.inspect"}"#.into()]);
        assert_eq!(r[0]["error"], "unauthorized");
    }

    #[test]
    fn auth_once_then_commands() {
        let r = roundtrip(&[
            r#"{"id":1,"method":"auth","key":"secret"}"#.into(),
            r#"{"id":2,"method":"engine.execute","params":{"command":"tools.wordCount"}}"#.into(),
        ]);
        assert_eq!(r[0]["ok"], true);
        assert!(r[1]["result"]["words"].as_u64().unwrap() > 5);
    }

    #[test]
    fn invalid_json_closes_the_connection() {
        // An HTTP request sent to the port (a web page) gets one error line, then the end.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = session_handler(Arc::new(Mutex::new(Session::new(sample_document()))));
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_connection(stream, &handler, "secret");
        });
        let mut c = TcpStream::connect(addr).unwrap();
        writeln!(c, "GET / HTTP/1.1").unwrap();
        let mut reader = BufReader::new(c);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["error"], "invalid JSON");
        server.join().unwrap();
        line.clear();
        assert_eq!(reader.read_line(&mut line).unwrap_or(0), 0, "the connection is closed");
    }

    #[test]
    fn keys_are_random_and_long() {
        let (a, b) = (new_key().unwrap(), new_key().unwrap());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }
}
````

<!-- file: crates/agent/src/mcp.rs -->
````rust
//! MCP server over stdio: JSON-RPC 2.0, one message per line. Tools map onto commands, so an
//! agent can do everything a person can, and check its work with `inspect_document`.

use std::io::{BufRead, Write};

use {{app}}_engine::Session;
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
            "serverInfo": {"name": "{{app}}", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Drive {{App}} through its commands: list_commands, then execute or batch. \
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
    use {{app}}_engine::sample::sample_document;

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
        assert!(s.doc.plain_text().starts_with("Hi "));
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
````
