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

use pyrite_engine::Session;
use serde_json::{Value, json};

pub const MAX_LINE: usize = 1024 * 1024;
pub const AUTH_DEADLINE: Duration = Duration::from_secs(30);

/// The profile folder: `PYRITE_PROFILE_DIR`, else the platform's settings folder.
pub fn profile_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("PYRITE_PROFILE_DIR") {
        return Some(PathBuf::from(d));
    }
    if cfg!(target_os = "windows") {
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Pyrite"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/Pyrite"));
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|c| c.join("pyrite"))
}

pub fn key_path(port: u16) -> Option<PathBuf> {
    profile_dir().map(|d| d.join(format!("control-key.local-{port}")))
}

/// What the session tells of a control channel on `port` (`tools.agentControl`): the port and
/// where its key is, never the key.
pub fn channel(port: u16) -> pyrite_engine::agents::Channel {
    pyrite_engine::agents::Channel {
        kind: "control".into(),
        port: Some(port),
        key_file: key_path(port).map(|p| p.display().to_string()),
    }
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
    let path = key_path(port).ok_or("no profile folder: set PYRITE_PROFILE_DIR")?;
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
    use pyrite_engine::sample::sample_document;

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
