//! `pyrite://` links, which reach Pyrite from outside: `open`, `new`, `daily`, `unique`,
//! `search`, `choose-vault`.
//!
//! Anything on the web can ask for such a link, so what one can do is bounded: it opens what
//! the vault has, or adds a new note. It never changes or replaces a note (`overwrite` and
//! `append` are refused), and reaches only vaults the user opened and notes the vault lists.

use std::collections::BTreeMap;
use std::path::Path;

use pyrite_formats::percent_decode;
use pyrite_model::VaultPath;
use serde_json::{Map, Value, json};

use crate::params::Toggle;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Longer than this, a link isn't one a person or a script meant.
const MAX_URI_BYTES: usize = 1024 * 1024;
/// Addresses a callback may not name: they would run or read things in the opener.
const REFUSED_CALLBACKS: [&str; 6] = ["javascript", "data", "file", "vbscript", "about", "blob"];

params! {
    pub struct Handle {
        /// The whole `pyrite://…` link.
        uri: String,
    }
}

params! {
    pub struct OpenNote {
        /// The vault's folder name (default: the open vault).
        vault: Option<String>,
        /// The note, as a link names it; `#Heading` or `#^block` for a place in it.
        file: Option<String>,
    }
}

params! {
    pub struct NewNote {
        /// The vault's folder name (default: the open vault).
        vault: Option<String>,
        /// The note's name, in the folder for new notes.
        name: Option<String>,
        /// Or its path in the vault.
        file: Option<String>,
        /// Its text.
        content: Option<String>,
        /// Create it without opening it.
        silent: Option<bool>,
    }
}

params! {
    pub struct InVault {
        /// The vault's folder name (default: the open vault).
        vault: Option<String>,
    }
}

params! {
    pub struct UniqueNote {
        /// The vault's folder name (default: the open vault).
        vault: Option<String>,
        /// Its text, after its template's.
        content: Option<String>,
    }
}

params! {
    pub struct SearchVault {
        /// The vault's folder name (default: the open vault).
        vault: Option<String>,
        /// What to search for.
        query: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let area = "Links › URI";
    vec![
        CommandSpec::new("uri.handle", "Handle a pyrite:// Link", area, handle)
            .note("what the system runs for a link; `uri.open`, `uri.new`, `uri.daily`, `uri.unique`, `uri.search`, `uri.chooseVault` (`choose-vault`) are its actions. Links' commands: the palette has its own (Quick Switcher, New Note, Daily Note, Search in All Files)")
            .not_in_palette()
            .example(r#"{"uri": "pyrite://open?file=My%20Note"}"#),
        CommandSpec::new("uri.open", "Open a Note by URI", area, open).not_in_palette().example(r#"{"file": "My Note"}"#),
        CommandSpec::new("uri.new", "Create a Note by URI", area, new_note)
            .not_in_palette()
            .example(r#"{"name": "From a link", "content": "Hello", "silent": true}"#),
        CommandSpec::new("uri.daily", "Open the Daily Note by URI", area, daily).not_in_palette(),
        CommandSpec::new("uri.unique", "Unique Note by URI", area, unique)
            .not_in_palette()
            .note("a new unique note, named by the time (tools.newUniqueNote), the link's `content` after its template's")
            .example(r#"{"content": "From a link"}"#),
        CommandSpec::new("uri.search", "Search by URI", area, search).not_in_palette().example(r#"{"query": "word"}"#),
        CommandSpec::new("uri.chooseVault", "Choose a Vault by URI", area, choose_vault)
            .not_in_palette()
            .note("the window opens its vault picker; answers the vaults opened here")
            .keeps_document(),
        CommandSpec::new("uri.setCallbacks", "Allow URI Callbacks", "Settings › Files and links", set_callbacks)
            .example(r#"{"value": true}"#)
            .keeps_document(),
    ]
}

/// The action and parameters of a `pyrite://action?key=value&…` link.
fn parse(uri: &str) -> Result<(String, BTreeMap<String, String>), CmdError> {
    if uri.len() > MAX_URI_BYTES {
        return Err(CmdError::Params("the link is too long".into()));
    }
    let rest = uri.strip_prefix("pyrite://").ok_or_else(|| CmdError::Params("not a pyrite:// link".into()))?;
    let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
    let pairs = query.split('&').filter(|p| !p.is_empty());
    let params = pairs
        .map(|p| {
            let (key, value) = p.split_once('=').unwrap_or((p, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect();
    Ok((action.trim_end_matches('/').to_string(), params))
}

/// Which parameters of a link each action takes; `None`: no such action.
fn accepted(action: &str) -> Option<&'static [&'static str]> {
    match action {
        "open" => Some(&["vault", "file"]),
        "new" => Some(&["vault", "name", "file", "content", "silent"]),
        "daily" => Some(&["vault"]),
        "unique" => Some(&["vault", "content"]),
        "search" => Some(&["vault", "query"]),
        "choose-vault" => Some(&[]),
        _ => None,
    }
}

/// An address a callback may open.
fn callback_allowed(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            && !REFUSED_CALLBACKS.iter().any(|r| scheme.eq_ignore_ascii_case(r))
    })
}

fn handle(s: &mut Session, v: Handle) -> CmdResult {
    let (action, mut link) = parse(&v.uri)?;
    if link.contains_key("overwrite") || link.contains_key("append") || link.contains_key("prepend") {
        return Err(CmdError::Params("a link can't change a note that exists".into()));
    }
    let (success, failure) = (link.remove("x-success"), link.remove("x-error"));
    let keys = accepted(&action).ok_or_else(|| CmdError::Params(format!("no action `{action}`")))?;
    let mut params = Map::new();
    for key in keys {
        if let Some(value) = link.remove(*key) {
            params.insert((*key).to_string(), param_value(key, value));
        }
    }
    let command = if action == "choose-vault" { "uri.chooseVault".to_string() } else { format!("uri.{action}") };
    let result = s.run(&command, &Value::Object(params));
    let callback = if result.is_ok() { success } else { failure };
    s.pending_url = callback.filter(|url| s.options.uri_callbacks && callback_allowed(url));
    result
}

fn param_value(key: &str, value: String) -> Value {
    if key == "silent" { json!(value != "false") } else { json!(value) }
}

/// The vault a link names is the open one: opened if it is another the user has opened.
fn go_to_vault(s: &mut Session, name: Option<&str>) -> Result<(), CmdError> {
    let Some(name) = name else {
        return if s.vault_root.is_some() { Ok(()) } else { Err(CmdError::Disabled("no vault is open".into())) };
    };
    let is_it = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy() == name);
    if s.vault_root.as_deref().is_some_and(is_it) {
        return Ok(());
    }
    let known = s.recent_vaults.as_deref().map(crate::recent::read).transpose()?.unwrap_or_default();
    let path = known.into_iter().find(|p| is_it(p));
    let path = path.ok_or_else(|| CmdError::Params(format!("no vault named `{name}` was opened here")))?;
    s.run("vault.open", &json!({"path": path}))?;
    Ok(())
}

fn open(s: &mut Session, v: OpenNote) -> CmdResult {
    go_to_vault(s, v.vault.as_deref())?;
    let Some(file) = v.file.as_deref().filter(|f| !f.trim().is_empty()) else { return Ok(json!({"opened": null})) };
    let (note, place) = file.split_once('#').map_or((file, ""), |(n, p)| (n, p));
    let found = s.graph.resolve(note.trim()).cloned();
    let found = found.ok_or_else(|| CmdError::Params(format!("no note `{note}` in the vault")))?;
    s.run("file.open", &json!({"path": found.as_str()}))?;
    crate::cmd::anchors::go_to_anchor(s, place);
    Ok(json!({"opened": found.as_str()}))
}

/// The folder and name of a new note, from a link's `file` or `name`.
fn new_note_place(s: &Session, v: &NewNote) -> Result<(String, String), CmdError> {
    if let Some(file) = v.file.as_deref().filter(|f| !f.trim().is_empty()) {
        let path = VaultPath::new(file.trim())?;
        let folder = path.parent().map(|f| f.as_str().to_string()).unwrap_or_default();
        return Ok((folder, path.note_name().to_string()));
    }
    let name = v.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| s.options.new_note_name());
    Ok((crate::cmd::links::new_note_folder(s), name))
}

/// Always a new file, under a free name: a link never replaces a note.
fn new_note(s: &mut Session, v: NewNote) -> CmdResult {
    go_to_vault(s, v.vault.as_deref())?;
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let (folder, name) = new_note_place(s, &v)?;
    let dir = if folder.is_empty() { root } else { root.join(VaultPath::new(&folder)?.as_str()) };
    let name = crate::appearance::file_name(&name);
    let path = crate::io::free_name(&dir, name.strip_suffix(".md").unwrap_or(&name), "md");
    crate::io::ensure_folder(&s.access, &dir)?;
    crate::io::write_text(&s.access, &path, v.content.as_deref().unwrap_or(""))?;
    crate::vault::saved(s, &path);
    s.files_version = s.files_version.wrapping_add(1);
    if v.silent != Some(true) {
        s.run("file.open", &json!({"path": path, "newTab": true}))?;
    }
    Ok(json!({"created": crate::vault::note_path(s, &path).map(|n| n.as_str().to_string())}))
}

fn daily(s: &mut Session, v: InVault) -> CmdResult {
    go_to_vault(s, v.vault.as_deref())?;
    s.run("tools.openDailyNote", &json!({}))
}

/// Always a new note: its content goes after its template's, saved, never into a note that
/// exists.
fn unique(s: &mut Session, v: UniqueNote) -> CmdResult {
    go_to_vault(s, v.vault.as_deref())?;
    let made = s.run("tools.newUniqueNote", &json!({}))?;
    if let Some(content) = v.content.as_deref().filter(|c| !c.is_empty()) {
        s.run("caret.docEnd", &json!({}))?;
        let joined = if s.tab.doc.plain_text().is_empty() { content.to_string() } else { format!("\n{content}") };
        s.run("text.insert", &json!({"text": joined}))?;
        s.run("file.save", &json!({}))?;
    }
    Ok(made)
}

fn choose_vault(s: &mut Session, _: crate::params::NoParams) -> CmdResult {
    s.choose_vault = true;
    let known = s.recent_vaults.as_deref().map(crate::recent::read).transpose()?.unwrap_or_default();
    Ok(json!({"vaults": known}))
}

fn search(s: &mut Session, v: SearchVault) -> CmdResult {
    go_to_vault(s, v.vault.as_deref())?;
    s.run("workspace.showSearch", &json!({"query": v.query.unwrap_or_default()}))
}

fn set_callbacks(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.uri_callbacks = v.value.unwrap_or(!s.options.uri_callbacks);
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"callbacks": s.options.uri_callbacks, "settings": report}))
}

/// The local path of a `file://` link, which desktops hand over for a file opened with Pyrite.
pub fn file_url_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    path.starts_with('/').then(|| percent_decode(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_with_their_escapes() {
        let (action, p) = parse("pyrite://open?vault=My%20Vault&file=a%2Fb%23Sec").unwrap();
        assert_eq!(action, "open");
        assert_eq!(p["vault"], "My Vault");
        assert_eq!(p["file"], "a/b#Sec");
        assert_eq!(parse("pyrite://daily/").unwrap().0, "daily");
        assert!(parse("https://x").is_err());
    }

    #[test]
    fn a_callback_cant_run_or_read_anything() {
        assert!(callback_allowed("shortcuts://done"));
        assert!(callback_allowed("https://example.com/x"));
        for bad in ["javascript:alert(1)", "JavaScript:x", "file:///etc/passwd", "data:text/html,x", "nothing", ":x"] {
            assert!(!callback_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn file_links_become_paths() {
        assert_eq!(file_url_path("file:///a/My%20Note.md").as_deref(), Some("/a/My Note.md"));
        assert_eq!(file_url_path("file://localhost/a.md").as_deref(), Some("/a.md"));
        assert_eq!(file_url_path("file://other-host/a.md"), None);
        assert_eq!(file_url_path("/a.md"), None);
    }
}
