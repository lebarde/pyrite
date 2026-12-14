//! `pyrite://` links go to the window already open, as Obsidian's do. The desktop hands each
//! link to a new process (`pyrite pyrite://…`, the entry's `%U`); that process gives the links
//! to the window running with the same profile, which opens them and comes forward, and quits
//! without a window of its own. Without one, it opens its window as before.
//!
//! The way between them is a Unix socket in the profile's folder, `window.sock`, readable by its
//! user only. A link does there only what it does from the command line: `uri.handle`.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// The most a process hands over at once, in bytes: links, not documents.
const MAX_BYTES: u64 = 64 * 1024;
/// How long the window may take to say it has the links.
const WAIT: Duration = Duration::from_secs(5);

/// The socket of the window of this profile.
fn socket() -> Option<PathBuf> {
    pyrite_engine::io::profile_dir().map(|d| d.join("window.sock"))
}

/// The command line holds links only (`pyrite://…`), to hand over.
pub fn only_links(args: &[String]) -> bool {
    !args.is_empty() && args.iter().all(|a| a.starts_with("pyrite://"))
}

/// Give `links` to the window of this profile; `true` when it took them.
pub fn hand_over(links: &[String]) -> bool {
    socket().is_some_and(|s| send(&s, links).is_ok())
}

fn send(socket: &Path, links: &[String]) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    for link in links {
        // One per line: a link can't hold a line break, but one typed with it is cut there.
        writeln!(stream, "{}", link.lines().next().unwrap_or(""))?;
    }
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = String::new();
    stream.take(16).read_to_string(&mut answer)?;
    if answer.trim() == "ok" { Ok(()) } else { Err(std::io::Error::other("the window didn't take them")) }
}

/// Listen for links on this profile's socket: each comes out of the answer, and `wake` is
/// called for it (the window repaints to take it). `None` when another window of the profile
/// listens already, or the socket can't be made (then links open new windows, as before).
pub fn listen(wake: impl Fn() + Send + 'static) -> Option<Receiver<String>> {
    let rx = listen_at(&socket()?, wake)?;
    LISTENING.store(true, std::sync::atomic::Ordering::Relaxed);
    Some(rx)
}

/// This process listens on the profile's socket ([`listen`]).
static LISTENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn listen_at(path: &Path, wake: impl Fn() + Send + 'static) -> Option<Receiver<String>> {
    let listener = match UnixListener::bind(path) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            // Another window answers there; else the socket is left from one that ended.
            if UnixStream::connect(path).is_ok() {
                return None;
            }
            std::fs::remove_file(path).ok()?;
            UnixListener::bind(path).ok()?
        }
        Err(e) => {
            pyrite_engine::log::debug(&format!("links: no socket at {}: {e}", path.display()));
            return None;
        }
    };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).ok()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(WAIT));
            let mut took = false;
            for line in BufReader::new((&stream).take(MAX_BYTES)).lines().map_while(Result::ok) {
                if line.starts_with("pyrite://") {
                    if tx.send(line).is_err() {
                        return;
                    }
                    took = true;
                }
            }
            if took {
                wake();
            }
            let _ = (&stream).write_all(if took { b"ok\n" } else { b"no\n" });
        }
    });
    Some(rx)
}

/// The socket goes with the window that listened on it, so that the next link opens a window
/// of its own.
pub fn forget() {
    if LISTENING.load(std::sync::atomic::Ordering::Relaxed)
        && let Some(s) = socket()
    {
        let _ = std::fs::remove_file(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_reach_the_window_listening() {
        let dir = std::env::temp_dir().join(format!("pyrite-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("window.sock");
        // Left from a window that ended: taken over.
        drop(UnixListener::bind(&path).unwrap());
        let rx = listen_at(&path, || {}).expect("listens");
        assert!(listen_at(&path, || {}).is_none(), "a second window doesn't listen");
        let links = vec!["pyrite://open?vault=V&file=A".to_string(), "pyrite://search?query=x".to_string()];
        send(&path, &links).unwrap();
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), links[0]);
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), links[1]);
        assert!(send(&path, &["https://example.org".to_string()]).is_err(), "only pyrite:// links");
        assert!(only_links(&links) && !only_links(&[]) && !only_links(&["--vault".into(), links[0].clone()]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
