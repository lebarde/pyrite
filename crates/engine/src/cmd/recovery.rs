//! File recovery commands ([`crate::recovery`]): the open note's snapshots, one shown, one put
//! back, one taken now, and the two settings.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::options::{MAX_SNAPSHOT_DAYS, MAX_SNAPSHOT_MINUTES};
use crate::{CmdError, CmdResult, CommandSpec, Session, p, recovery};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("recovery.list", "Open Local History", "File › Recovery", list)
            .params(r#"{"path"?: string (default: the open note)} (its snapshots, newest first: id, time, size)"#)
            .when(keeps)
            .pure(),
        CommandSpec::new("recovery.show", "Show Snapshot", "File › Recovery", show)
            .params(r#"{"id": n (from recovery.list), "path"?: string (default: the open note)}"#)
            .example(r#"{"id": 1}"#)
            .when(keeps)
            .pure(),
        CommandSpec::new("recovery.restore", "Restore Snapshot", "File › Recovery", restore)
            .params(r#"{"id": n} (the open note's text becomes the snapshot's; Undo takes it back)"#)
            .example(r#"{"id": 1}"#)
            .when(keeps),
        CommandSpec::new("recovery.snapshot", "Take Snapshot Now", "File › Recovery", snapshot)
            .params(r#"{} (of the open note, whatever the interval)"#)
            .when(keeps)
            .pure(),
        CommandSpec::new("recovery.setInterval", "Snapshot Interval", "Settings › File recovery", set_interval)
            .params(r#"{"minutes": n (0: at every save; at most 1440)}"#)
            .example(r#"{"minutes": 5}"#)
            .pure(),
        CommandSpec::new("recovery.setKeepDays", "History Length", "Settings › File recovery", set_keep_days)
            .params(r#"{"days": n (1 to 3650)}"#)
            .example(r#"{"days": 7}"#)
            .pure(),
    ]
}

fn keeps(s: &Session) -> Option<&'static str> {
    if s.snapshots.is_none() { Some("this session keeps no snapshots") } else { None }
}

/// The note a command is about: `path` (in the vault when relative), else the open note.
fn note(s: &Session, v: &Value) -> Result<PathBuf, CmdError> {
    match p::str(v, "path") {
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

fn id(v: &Value) -> Result<u64, CmdError> {
    v.get("id").and_then(Value::as_u64).ok_or_else(|| CmdError::Params("`id` (a snapshot's number) is required".into()))
}

fn list(s: &mut Session, v: &Value) -> CmdResult {
    let path = note(s, v)?;
    let snaps: Vec<Value> =
        recovery::list(s, &path).iter().map(|sn| json!({"id": sn.id, "time": sn.time(), "size": sn.size})).collect();
    Ok(json!({"path": path, "snapshots": snaps}))
}

fn show(s: &mut Session, v: &Value) -> CmdResult {
    let path = note(s, v)?;
    Ok(json!({"text": recovery::read(s, &path, id(v)?)?}))
}

fn restore(s: &mut Session, v: &Value) -> CmdResult {
    let path = s.tab.path.clone().ok_or_else(|| CmdError::Params("open the note first".into()))?;
    let text = recovery::read(s, &path, id(v)?)?;
    // What the file holds goes through the Markdown reader, like opening it.
    let doc = pyrite_formats::read(pyrite_formats::Format::Markdown, text.as_bytes())?;
    let title = std::mem::take(&mut s.tab.doc.title);
    s.tab.doc = doc;
    s.tab.doc.title = title;
    s.clamp_selection();
    Ok(json!({"restored": id(v)?}))
}

fn snapshot(s: &mut Session, _: &Value) -> CmdResult {
    let path = s.tab.path.clone().ok_or_else(|| CmdError::Params("open a note with a file first".into()))?;
    let text = recovery::text_of(&s.tab.doc).unwrap_or_default();
    Ok(json!({"taken": recovery::take(s, &path, &text, true)}))
}

fn number(v: &Value, k: &str, max: u32) -> Result<u32, CmdError> {
    v.get(k)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n <= max)
        .ok_or_else(|| CmdError::Params(format!("`{k}` is a whole number from 0 to {max}")))
}

fn set_interval(s: &mut Session, v: &Value) -> CmdResult {
    s.options.snapshot_minutes = number(v, "minutes", MAX_SNAPSHOT_MINUTES)?;
    let report = s.options.save(&s.access, s.vault_root.as_deref());
    Ok(json!({"minutes": s.options.snapshot_minutes, "settings": report}))
}

fn set_keep_days(s: &mut Session, v: &Value) -> CmdResult {
    s.options.snapshot_days = number(v, "days", MAX_SNAPSHOT_DAYS)?.max(1);
    let report = s.options.save(&s.access, s.vault_root.as_deref());
    Ok(json!({"days": s.options.snapshot_days, "settings": report}))
}
