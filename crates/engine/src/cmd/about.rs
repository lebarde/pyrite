//! What Pyrite says about itself: the information a bug report needs, what each version brought
//! (its changelog), and the vault read again from the disk.

use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::params::NoParams;
use crate::shows::Shows;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// The changelog, a table of dated rows, most recent first: the release notes.
const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");
/// Release notes shown by default, and at most.
const NOTES: usize = 30;
const MAX_NOTES: usize = 500;

/// The build's identifier, given by the app at its start (`pyrite_build::ID`).
static BUILD: OnceLock<String> = OnceLock::new();

/// The app names its build (its commit, `-dirty` if files changed since): shown beside the
/// version. Once; later calls change nothing.
pub fn set_build(id: Option<&str>) {
    if let Some(id) = id {
        let _ = BUILD.set(id.to_string());
    }
}

/// The build's identifier, if the app named it.
pub fn build() -> Option<&'static str> {
    BUILD.get().map(String::as_str)
}

/// The version and the build, as shown: `0.6.1 (3f2a9c1d4e)`, or `0.6.1` alone.
pub fn version() -> String {
    let v = env!("CARGO_PKG_VERSION");
    build().map_or_else(|| v.to_string(), |b| format!("{v} ({b})"))
}

/// The sandbox vault's folder, in the user's cache folder.
pub const SANDBOX_DIR: &str = "sandbox";

params! {
    pub struct Sandbox {
        /// Write its notes again as they first were, even those that are there (default: only
        /// the missing ones; the files you added stay either way).
        reset: Option<bool>,
        /// Give up new notes with unsaved changes and no file (another vault's notes close).
        discard: Option<bool>,
    }
}

params! {
    pub struct ReleaseNotes {
        /// How many of the latest rows (default 30, at most 500).
        count: Option<usize>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("app.debugInfo", "Debug Information", "Help", debug_info)
            .note("the version, the system, the language, the theme and the vault's size, as text copied to the clipboard for a bug report; no note's name or content")
            .shows(Shows::Clipboard)
            .keeps_document(),
        CommandSpec::new("app.releaseNotes", "Release Notes", "Help", release_notes)
            .note("what landed lately, most recent first, from Pyrite's changelog (in English)")
            .example(r#"{"count": 5}"#)
            .shows(Shows::ReleaseNotes)
            .keeps_document(),
        CommandSpec::new("app.reload", "Reload the Vault", "Help", reload)
            .note("the open notes saved, then the vault's files, settings and open notes read again from the disk, the tabs as they were")
            .when(|s| {
                if s.vault_root.is_some() { None } else { Some("no vault is open") }
            })
            .loads(),
        CommandSpec::new("vault.openSandbox", "Open the Sandbox Vault", "File › Vault", open_sandbox)
            .note("a vault of sample notes in the user's cache folder, to try Pyrite without touching one's own: opened as a temporary vault (no settings written, not in the recent vaults); its notes written again when missing, or all with `reset`")
            .example(r#"{"reset": true}"#)
            .when(|s| if s.sandbox.is_some() { None } else { Some("this session keeps no sandbox vault") })
            .files(),
    ]
}

/// Write the sandbox's notes (the missing ones, or all), then open it as a temporary vault.
fn open_sandbox(s: &mut Session, v: Sandbox) -> CmdResult {
    let dir = s.sandbox.clone().ok_or_else(|| CmdError::Disabled("this session keeps no sandbox vault".into()))?;
    let reset = v.reset == Some(true);
    let mut written = Vec::new();
    for (path, text) in crate::sample::SANDBOX {
        let file = dir.join(path);
        if reset || !crate::io::exists(&s.access, &file) {
            crate::io::write_text(&s.access, &file, text)?;
            written.push(*path);
        }
    }
    let mut answer = s.run(
        "vault.open",
        &json!({"path": dir.display().to_string(), "temporary": true, "discard": v.discard == Some(true)}),
    )?;
    if let Some(o) = answer.as_object_mut() {
        o.insert("written".into(), json!(written));
    }
    Ok(answer)
}

fn release_notes(_: &mut Session, v: ReleaseNotes) -> CmdResult {
    let count = v.count.unwrap_or(NOTES).min(MAX_NOTES);
    let notes: Vec<Value> =
        changelog_rows(CHANGELOG).take(count).map(|(date, text)| json!({"date": date, "text": text})).collect();
    Ok(json!({"version": env!("CARGO_PKG_VERSION"), "build": build(), "notes": notes}))
}

/// The changelog's rows, `| YYYY-MM-DD | text |`, the text in plain words: no `**`, a link's
/// words without its target.
fn changelog_rows(md: &str) -> impl Iterator<Item = (&str, String)> {
    md.lines().filter_map(|line| {
        let (date, text) = line.strip_prefix("| ")?.split_once(" | ")?;
        let dated = date.len() == 10
            && date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
        dated.then(|| (date, plain(text.strip_suffix(" |").unwrap_or(text))))
    })
}

/// `[words](target)` → `words`, and no `**`.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        let link = after
            .find("](")
            .filter(|mid| !after.get(1..*mid).unwrap_or("[").contains(['[', ']']))
            .and_then(|mid| Some((mid, after.get(mid..)?.find(')')? + mid)));
        match link {
            Some((mid, close)) => {
                out.push_str(after.get(1..mid).unwrap_or(""));
                rest = after.get(close + 1..).unwrap_or("");
            }
            None => {
                out.push('[');
                rest = after.get(1..).unwrap_or("");
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "")
}

/// Read the vault again: what changed on the disk behind Pyrite's back shows, the tabs stay.
fn reload(s: &mut Session, _: NoParams) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    super::workspace::ready_to_close_all(s, false)?;
    let mut tabs = crate::tabs::saved::current(s, true);
    s.close_all_tabs();
    let index = crate::vault::reindex(s);
    let settings = super::file::load_settings(s);
    // The saved tabs, read again: those of a vault that couldn't be read (Android's storage
    // before the access to all files) come back when the window has none of its own.
    if s.keep_tabs {
        s.saved_tabs = None;
        let unread = s.tabs_file == crate::tabs::saved::TabsFile::Unread;
        if let Ok(saved) = crate::tabs::saved::read(s)
            && unread
            && tabs.tabs.is_empty()
            && s.options.restore_tabs
        {
            tabs = saved;
        }
    }
    let restored = crate::tabs::saved::restore(s, &tabs);
    // Notes opened, not edited.
    s.loaded = true;
    Ok(json!({"reloaded": root, "index": index, "options": settings.get("options"), "tabs": restored}))
}

fn debug_info(s: &mut Session, _: NoParams) -> CmdResult {
    let a = &s.appearance;
    let info = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "build": build(),
        "system": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "language": s.shown_language().code(),
        "theme": a.current_theme().map_or("default", |t| t.name.as_str()),
        "scheme": a.scheme().name(),
        "snippets": a.snippets.len(),
        "fontSize": a.settings.font_size,
        "zoom": a.zoom,
        "keymap": s.options.keymap,
        "vault": s.vault_root.is_some(),
        "notes": s.graph.notes().count(),
        "tabs": s.tab_count(),
    });
    Ok(json!({"info": info, "text": text(&info)}))
}

/// One `key: value` line each, as Obsidian's dialog copies them.
fn text(info: &Value) -> String {
    let mut out = String::from("Pyrite\n");
    for (k, v) in info.as_object().into_iter().flatten() {
        let v = match v {
            Value::String(s) => s.clone(),
            Value::Null => "none".into(),
            v => v.to_string(),
        };
        out.push_str(&format!("{k}: {v}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changelog_rows_read_as_plain_notes() {
        let md = "# Changelog\n\n| Date | What landed |\n|---|---|\n| 2026-11-21 | **Bold** and a [link](docs/x.md) [not one |\n| soon | no |\n";
        let rows: Vec<_> = changelog_rows(md).collect();
        assert_eq!(rows, vec![("2026-11-21", "Bold and a link [not one".to_string())]);
        assert!(changelog_rows(CHANGELOG).count() > 10, "the real changelog reads");
    }
}
