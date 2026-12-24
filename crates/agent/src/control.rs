//! The control channel: JSON lines over TCP on 127.0.0.1, each request carrying the window's
//! key (or one `{"method": "auth", "key": …}` per connection). The key is 256 random bits,
//! written to `<profile>/control-key.local-<port>` (mode 0600 on Unix) and removed on exit.
//!
//! Any local program (and possibly a web page) can reach a loopback port: hence the key
//! (`requests_need_the_key`), the line limit, the authentication deadline
//! (`a_slow_or_crowding_client_is_turned_away`) and closing the connection on invalid JSON, so an
//! HTTP request sent to the port can't run anything (`invalid_json_closes_the_connection`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pyrite_engine::Session;
use serde_json::{Value, json};

/// The longest request, in bytes: a batch fits, a client that never ends its line is cut off.
pub const MAX_LINE: usize = 1024 * 1024;
/// How long a connection may stay without giving the key (`UntilAuthorised` measures it).
pub const AUTH_DEADLINE: Duration = Duration::from_secs(30);
/// Connections served at once: agents open one or two; past this, a program opening them by
/// the thousand (one thread each) is turned away.
pub const MAX_CONNECTIONS: usize = 64;

/// A connection's stream until it authenticates: a read past the deadline fails, so a client
/// sending a byte now and then can't hold its thread longer than [`AUTH_DEADLINE`].
struct UntilAuthorised {
    stream: TcpStream,
    deadline: Option<std::time::Instant>,
}

impl Read for UntilAuthorised {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let Some(deadline) = self.deadline {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "not authorised in time"));
            }
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buf)
    }
}

/// Where the key of a channel on `port` is written: one file a port, so that two windows don't
/// overwrite each other's. `None` when there is no profile folder to put it in.
pub fn key_path(port: u16) -> Option<PathBuf> {
    pyrite_engine::io::profile_dir().map(|d| d.join(format!("control-key.local-{port}")))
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

/// Write the key where only the user can read it, for as long as the [`KeyFile`] lives. The right to
/// read is set when the file is made, never after: between the two, anyone could.
pub fn write_key(path: &Path, key: &str) -> Result<KeyFile, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // Made anew: a file left there (a crash) or put there keeps its own rights when opened, and
    // a link would lead the key elsewhere.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", path.display())),
        _ => {}
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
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
    let Ok(write_half) = stream.try_clone() else { return };
    let mut out = write_half;
    let deadline = Some(std::time::Instant::now() + AUTH_DEADLINE);
    let mut reader = BufReader::new(UntilAuthorised { stream, deadline });
    let mut authorised = false;
    let reply = |out: &mut TcpStream, v: Value| -> bool { writeln!(out, "{v}").and_then(|_| out.flush()).is_ok() };
    loop {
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
                reader.get_mut().deadline = None;
                let _ = reader.get_ref().stream.set_read_timeout(None);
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

/// One of the [`MAX_CONNECTIONS`] served at once, given back when dropped.
struct Slot(Arc<std::sync::atomic::AtomicUsize>);

impl Slot {
    fn take(open: &Arc<std::sync::atomic::AtomicUsize>) -> Option<Slot> {
        let slot = Slot(Arc::clone(open));
        // Over the limit, the slot just taken is given back as it drops.
        (open.fetch_add(1, std::sync::atomic::Ordering::AcqRel) < MAX_CONNECTIONS).then_some(slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// Bind 127.0.0.1:`port`, write the key file, serve connections (one thread each) forever.
pub fn serve(handler: Handler, port: u16) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    let key = new_key()?;
    let path = key_path(port).ok_or("no profile folder: set PYRITE_PROFILE_DIR")?;
    let _guard = write_key(&path, &key)?;
    eprintln!("control: listening on 127.0.0.1:{port}, key in {}", path.display());
    let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let Some(slot) = Slot::take(&open) else {
            let mut stream = stream;
            let _ = writeln!(stream, "{}", json!({"ok": false, "error": "too many connections"}));
            continue;
        };
        let (handler, key) = (Arc::clone(&handler), key.clone());
        std::thread::spawn(move || {
            serve_connection(stream, &handler, &key);
            drop(slot);
        });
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

    /// Before it authenticates, a connection's reads fail past the deadline, however slowly
    /// its bytes come; at most [`MAX_CONNECTIONS`] are served at once.
    #[test]
    fn a_slow_or_crowding_client_is_turned_away() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        client.write_all(b"{").unwrap();
        let mut late = UntilAuthorised { stream, deadline: Some(std::time::Instant::now()) };
        let err = late.read(&mut [0u8; 8]).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let slots: Vec<Slot> = (0..MAX_CONNECTIONS).map_while(|_| Slot::take(&open)).collect();
        assert_eq!(slots.len(), MAX_CONNECTIONS);
        assert!(Slot::take(&open).is_none());
        drop(slots);
        assert!(Slot::take(&open).is_some(), "given back");
    }

    /// A key file left from before (a crash) with wider rights is made anew, readable by its
    /// user only.
    #[cfg(unix)]
    #[test]
    fn the_key_file_is_readable_by_its_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("pyrite-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("control-key.local-1");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let guard = write_key(&path, "new").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        drop(guard);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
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
