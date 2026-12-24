//! What the assistant can change in a vault, and how each change is put back.
//!
//! Each tool says first what it would do ([`Tool::previewing`]): the person is asked with that
//! before them, and a change that can't be made goes back to the model with the reason instead
//! (`a_change_that_cant_be_made_isnt_asked`). None writes what tells the assistant what to do
//! ([`not_the_persons`]).

use pyrite_engine::Session;
use pyrite_engine::cmd::{note_files, notes};
use pyrite_harness::{Call, Done, Effect, Returned, Tool};
use serde_json::{Value, json};

use crate::tools::{command, text};

/// Notes named in what a tool answers, at most.
const MAX_NAMED: usize = 10;

/// The tools that change notes.
pub fn writing() -> Vec<Tool<Session>> {
    vec![edit(), create(), moving(), delete()]
}

/// A path's schema: the same words everywhere, so that a model learns them once.
fn path_schema() -> Value {
    json!({"type": "string", "description": "Its path in the vault, such as Folder/Note.md"})
}

fn edit() -> Tool<Session> {
    Tool::new(
        "edit_note",
        "Replace a passage of a note by another: `old` must be in the note exactly once, as read_note gives it (without the line numbers). Read the note first.",
        Effect::Undoable,
        json!({"type": "object", "required": ["path", "old", "new"], "properties": {
            "path": path_schema(),
            "old": {"type": "string", "description": "The passage as it is, there once only"},
            "new": {"type": "string", "description": "What it becomes"}}}),
        edit_note,
    )
    .previewing(|s, p| {
        let (path, old, new) = (writable(p, "path")?, text(p, "old")?, text(p, "new")?);
        let (note, ..) = notes::plan_edit(s, path, old).map_err(|e| e.to_string())?;
        Ok(json!({"path": note.as_str(), "old": old, "new": new}))
    })
}

fn create() -> Tool<Session> {
    Tool::new(
        "create_note",
        "Create a note, never over another; its folders are made.",
        Effect::Undoable,
        json!({"type": "object", "required": ["path", "text"], "properties": {
            "path": path_schema(),
            "text": {"type": "string", "description": "Its Markdown"}}}),
        create_note,
    )
    .previewing(|s, p| {
        let (path, text) = (writable(p, "path")?, text(p, "text")?);
        let note = notes::plan_create(s, path).map_err(|e| e.to_string())?;
        Ok(json!({"path": note.as_str(), "text": text}))
    })
}

fn moving() -> Tool<Session> {
    Tool::new(
        "move_note",
        "Move a note to another folder, or rename it. The links to it in the other notes follow by themselves: don't edit them.",
        Effect::Permanent,
        json!({"type": "object", "required": ["path", "to"], "properties": {
            "path": path_schema(),
            "to": {"type": "string", "description": "Its new path, such as Archive/Note.md"}}}),
        move_note,
    )
    .previewing(|s, p| {
        let plan = note_files::plan_move(s, writable(p, "path")?, writable(p, "to")?).map_err(|e| e.to_string())?;
        Ok(plan.json())
    })
}

fn delete() -> Tool<Session> {
    Tool::new(
        "delete_note",
        "Delete a whole note (to remove a passage, use edit_note). Only when the person asks for it.",
        Effect::Permanent,
        json!({"type": "object", "required": ["path"], "properties": {"path": path_schema()}}),
        delete_note,
    )
    .previewing(|s, p| {
        let plan = note_files::plan_delete(s, writable(p, "path")?).map_err(|e| e.to_string())?;
        Ok(plan.json())
    })
}

/// Refused, whatever the mode: a note read could tell the assistant to write there what it
/// would then follow at every message.
fn not_the_persons(path: &str) -> Result<(), String> {
    if pyrite_engine::slash::is_the_persons(path) {
        return Err("Only the person writes there: it holds what they tell you. Give them the text to add.".into());
    }
    Ok(())
}

/// The path given as `name`, one the assistant may write at.
fn writable<'a>(p: &'a Value, name: &str) -> Result<&'a str, String> {
    let path = text(p, name)?;
    not_the_persons(path)?;
    Ok(path)
}

fn edit_note(s: &mut Session, p: &Value) -> Result<Done, String> {
    let path = writable(p, "path")?;
    let done = command(s, "note.edit", &json!({"path": path, "old": text(p, "old")?, "new": text(p, "new")?}))?;
    let line = done.get("line").and_then(Value::as_u64).unwrap_or(0);
    Ok(Done { text: format!("Done: {path} changed at line {line}."), back: done.get("undo").cloned() })
}

fn create_note(s: &mut Session, p: &Value) -> Result<String, String> {
    let done = command(s, "note.create", &json!({"path": writable(p, "path")?, "text": text(p, "text")?}))?;
    let created = done.get("created").and_then(Value::as_str).unwrap_or_default();
    Ok(format!("Done: {created} created."))
}

fn move_note(s: &mut Session, p: &Value) -> Result<Done, String> {
    let done = command(s, "note.move", &json!({"path": writable(p, "path")?, "to": writable(p, "to")?}))?;
    let of = |key: &str| done.get(key).and_then(Value::as_str).unwrap_or_default();
    let count = |key: &str| done.get(key).and_then(Value::as_u64).unwrap_or(0);
    let mut said = format!("Done: {} is now {}.", of("path"), of("to"));
    if count("links") > 0 {
        said.push_str(&format!(" The {} links to it, in {} notes, lead there.", count("links"), count("notes")));
    }
    if !names(&done, "linksKept").is_empty() {
        said.push_str(
            " The link to it in AGENTS.md still names its old place: only the person writes there, tell them.",
        );
    }
    let failed = names(&done, "failed");
    if !failed.is_empty() {
        said.push_str(&format!(" These notes couldn't be updated: {}.", failed.join("; ")));
    }
    Ok(Done { text: said, back: Some(json!({"path": of("to"), "to": of("path")})) })
}

fn delete_note(s: &mut Session, p: &Value) -> Result<Done, String> {
    let done = command(s, "note.delete", &json!({"path": writable(p, "path")?}))?;
    let path = done.get("path").and_then(Value::as_str).unwrap_or_default();
    let trash = done.get("trash").and_then(Value::as_str).unwrap_or_default();
    let place = if trash == "none" { "deleted for good" } else { "in the trash" };
    let mut said = format!("Done: {path} is {place}.");
    let linked = names(&done, "linkedFrom");
    if !linked.is_empty() {
        said.push_str(&format!(" Notes that still link to it: {}.", linked.join(", ")));
    }
    let name = done.get("name").filter(|n| n.is_string() && trash != "none");
    Ok(Done { text: said, back: name.map(|name| json!({"path": path, "trash": trash, "name": name})) })
}

/// The texts of a list a command answered, [`MAX_NAMED`] at most.
fn names<'a>(done: &'a Value, key: &str) -> Vec<&'a str> {
    let all = done.get(key).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    all.iter().filter_map(Value::as_str).take(MAX_NAMED).collect()
}

/// Whether what this call did may be put back.
pub fn can_put_back(call: &Call, returned: &Returned) -> bool {
    matches!(call.tool.as_str(), "edit_note" | "create_note") || returned.back.is_some()
}

/// Put back what a call of [`writing`]'s tools changed: the passage it wrote becomes what it
/// replaced; the note it created goes where deleted files go; a note moved goes back, its links
/// with it; a note deleted comes out of the trash. Refused when that can't be told for sure.
pub fn put_back(s: &mut Session, call: &Call, returned: &Returned) -> Result<(), String> {
    let p = &call.parameters;
    let done = match (call.tool.as_str(), &returned.back) {
        ("edit_note", back) => {
            let (old, new) = match back {
                Some(undo) => (text(undo, "old")?, text(undo, "new")?),
                None => (text(p, "new")?, text(p, "old")?),
            };
            if old.is_empty() {
                return Err("a passage removed can't be put back from here: Undo in the note, or File recovery".into());
            }
            command(s, "note.edit", &json!({"path": text(p, "path")?, "old": old, "new": new}))
        }
        ("create_note", _) => {
            let path = created_path(text(p, "path")?);
            let read = command(s, "note.read", &json!({"path": path}))?;
            let now = read.get("text").and_then(Value::as_str).unwrap_or_default();
            if now.trim_end() != text(p, "text")?.trim_end() {
                return Err("the note changed since it was created: it stays".into());
            }
            command(s, "note.delete", &json!({"path": path}))
        }
        ("move_note", Some(back)) => command(s, "note.move", back),
        ("delete_note", Some(back)) => command(s, "note.restore", back),
        (tool, _) => return Err(format!("`{tool}` did nothing that can be put back")),
    };
    done.map(|_| ())
}

/// The path `note.create` gave a note asked for as `path`.
fn created_path(path: &str) -> String {
    let path = path.trim();
    if path.to_lowercase().ends_with(".md") { path.to_string() } else { format!("{path}.md") }
}
