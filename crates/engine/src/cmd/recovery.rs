//! File recovery commands ([`crate::recovery`]): the open note's snapshots, one shown, one put
//! back, one taken now, and the two settings.

use crate::shows::Shows;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::options::{MAX_SNAPSHOT_DAYS, MAX_SNAPSHOT_MINUTES};
use crate::params::{FilePath, NoParams};
use crate::{CmdError, CmdResult, CommandSpec, Session, params, recovery};

params! {
    pub struct Note {
        /// The note (in the vault when relative; default: the open note).
        path: Option<FilePath>,
    }
}

params! {
    pub struct Show {
        /// A snapshot's number, from recovery.list.
        id: u64,
        /// The note (in the vault when relative; default: the open note).
        path: Option<FilePath>,
    }
}

params! {
    pub struct Id {
        /// A snapshot's number, from recovery.list.
        id: u64,
    }
}

params! {
    pub struct Minutes {
        /// 0: at every save; at most 1440.
        minutes: u64,
    }
}

params! {
    pub struct Days {
        /// 1 to 3650.
        days: u64,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("recovery.list", "Open Local History", "File › Recovery", list)
            .shows(Shows::History)
            .note("its snapshots, newest first: id, time, size")
            .when(keeps)
            .keeps_document(),
        CommandSpec::new("recovery.show", "Show Snapshot", "File › Recovery", show)
            .not_in_palette()
            .example(r#"{"id": 1}"#)
            .when(keeps)
            .keeps_document(),
        CommandSpec::new("recovery.restore", "Restore Snapshot", "File › Recovery", restore)
            .not_in_palette()
            .note("the open note's text becomes the snapshot's; Undo takes it back")
            .example(r#"{"id": 1}"#)
            .when(keeps),
        CommandSpec::new("recovery.snapshot", "Take Snapshot Now", "File › Recovery", snapshot)
            .note("of the open note, whatever the interval")
            .when(keeps)
            .keeps_document(),
        CommandSpec::new("recovery.clear", "Clear History", "Settings › File recovery", clear)
            .note("deletes the snapshots of the open vault's notes (without a vault: every snapshot); answers how many notes' histories went")
            .when(keeps)
            .keeps_document(),
        CommandSpec::new("recovery.setInterval", "Snapshot Interval", "Settings › File recovery", set_interval)
            .example(r#"{"minutes": 5}"#)
            .keeps_document(),
        CommandSpec::new("recovery.setKeepDays", "History Length", "Settings › File recovery", set_keep_days)
            .example(r#"{"days": 7}"#)
            .keeps_document(),
    ]
}

fn keeps(s: &Session) -> Option<&'static str> {
    if s.snapshots.is_none() { Some("this session keeps no snapshots") } else { None }
}

/// The note a command is about: `path` (in the vault when relative), else the open note.
fn note(s: &Session, path: Option<&str>) -> Result<PathBuf, CmdError> {
    match path {
        Some(raw) => {
            let path = PathBuf::from(raw);
            let path = match (&s.vault_root, path.is_absolute()) {
                (Some(root), false) => root.join(path),
                _ => path,
            };
            Ok(s.access.check_read(&path).unwrap_or(path))
        }
        None => s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no note is open".into())),
    }
}

fn list(s: &mut Session, v: Note) -> CmdResult {
    let path = note(s, v.path.as_deref())?;
    let snaps: Vec<Value> =
        recovery::list(s, &path).iter().map(|sn| json!({"id": sn.id, "time": sn.time(), "size": sn.size})).collect();
    Ok(json!({"path": path, "snapshots": snaps}))
}

fn show(s: &mut Session, v: Show) -> CmdResult {
    let path = note(s, v.path.as_deref())?;
    Ok(json!({"text": recovery::read(s, &path, v.id)?}))
}

fn restore(s: &mut Session, v: Id) -> CmdResult {
    let path = s.tab.path.clone().ok_or_else(|| CmdError::Params("open the note first".into()))?;
    let text = recovery::read(s, &path, v.id)?;
    // What the file holds goes through the Markdown reader, like opening it.
    let doc = pyrite_formats::read(pyrite_formats::Format::Markdown, text.as_bytes())?;
    let title = std::mem::take(&mut s.tab.doc.title);
    s.tab.doc = doc;
    s.tab.doc.title = title;
    s.clamp_selection();
    Ok(json!({"restored": v.id}))
}

fn clear(s: &mut Session, _: NoParams) -> CmdResult {
    let vault = s.vault_root.clone();
    Ok(json!({"cleared": recovery::clear(s, vault.as_deref())?}))
}

fn snapshot(s: &mut Session, _: NoParams) -> CmdResult {
    let path = s.tab.path.clone().ok_or_else(|| CmdError::Params("open a note with a file first".into()))?;
    let text = recovery::text_of(&s.tab.doc).unwrap_or_default();
    Ok(json!({"taken": recovery::take(s, &path, &text, true)}))
}

fn number(n: u64, k: &str, max: u32) -> Result<u32, CmdError> {
    u32::try_from(n)
        .ok()
        .filter(|n| *n <= max)
        .ok_or_else(|| CmdError::Params(format!("`{k}` is a whole number from 0 to {max}")))
}

fn set_interval(s: &mut Session, v: Minutes) -> CmdResult {
    s.options.snapshot_minutes = number(v.minutes, "minutes", MAX_SNAPSHOT_MINUTES)?;
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"minutes": s.options.snapshot_minutes, "settings": report}))
}

fn set_keep_days(s: &mut Session, v: Days) -> CmdResult {
    s.options.snapshot_days = number(v.days, "days", MAX_SNAPSHOT_DAYS)?.max(1);
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"days": s.options.snapshot_days, "settings": report}))
}
