//! The system's folder and file dialogs on Linux and the BSDs, through the XDG desktop portal
//! (`org.freedesktop.portal.FileChooser`) over D-Bus, in pure Rust (zbus, already in the tree
//! through the window's accessibility). `rfd` loads `libdbus-1.so` at run time, which some
//! systems (NixOS) don't have where it looks: its dialog never opened (owner's bug).

use std::collections::HashMap;

use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use zbus::export::futures_core::Stream;

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// Ask the portal for a folder, starting in `start`: the folder chosen, `Ok(None)` when the
/// dialog was cancelled, an error when there is no portal.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    zbus::block_on(pick(title, start, true)).map_err(|e| e.to_string())
}

/// Ask the portal for a file, as [`pick_folder`] asks for a folder.
pub fn pick_file(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    zbus::block_on(pick(title, start, false)).map_err(|e| e.to_string())
}

async fn pick(title: &str, start: Option<&Path>, folder: bool) -> zbus::Result<Option<PathBuf>> {
    let conn = zbus::Connection::session().await?;
    // The portal answers on a request object named after our bus name and a token: listen
    // there before asking, so the answer can't be missed.
    let token = format!("pyrite{}", std::process::id());
    let sender = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let expected = format!("{PATH}/request/{sender}/{token}");
    let mut answers = responses(&conn, &expected).await?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("directory", Value::from(folder));
    options.insert("modal", Value::from(true));
    if let Some(dir) = start {
        let mut bytes = dir.as_os_str().as_bytes().to_vec();
        bytes.push(0);
        options.insert("current_folder", Value::from(bytes));
    }
    let reply = conn
        .call_method(Some(DESKTOP), PATH, Some("org.freedesktop.portal.FileChooser"), "OpenFile", &("", title, options))
        .await?;
    let handle: OwnedObjectPath = reply.body().deserialize()?;
    // An old portal names the request itself.
    if handle.as_str() != expected {
        answers = responses(&conn, handle.as_str()).await?;
    }
    let msg = std::future::poll_fn(|cx| std::pin::Pin::new(&mut answers).poll_next(cx))
        .await
        .ok_or_else(|| zbus::Error::Failure("the portal closed the connection".into()))??;
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let uris = results.get("uris").and_then(|v| Vec::<String>::try_from(v.clone()).ok()).unwrap_or_default();
    Ok(uris.first().and_then(|u| file_path(u)))
}

async fn responses(conn: &zbus::Connection, path: &str) -> zbus::Result<zbus::MessageStream> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(path)?
        .build();
    zbus::MessageStream::for_match_rule(rule, conn, None).await
}

/// The path of a `file://` URI (percent-decoded); `None` for another scheme.
pub fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file://host/path`: the path starts at the first slash.
    let rest = rest.get(rest.find('/')?..)?;
    let raw = rest.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while let Some(&b) = raw.get(i) {
        let hex = |k: usize| raw.get(k).and_then(|c| (*c as char).to_digit(16));
        match (b, hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_become_paths() {
        assert_eq!(file_path("file:///home/a%20b/%C3%A9t%C3%A9"), Some(PathBuf::from("/home/a b/été")));
        assert_eq!(file_path("file://host/srv/x"), Some(PathBuf::from("/srv/x")));
        assert_eq!(file_path("file:///bad%2"), Some(PathBuf::from("/bad%2")));
        assert_eq!(file_path("https://example.org/"), None);
    }
}
