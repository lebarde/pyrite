//! What the assistant can do in a vault. Tools name the note they act on, and never touch the
//! tab or the caret: the person goes on writing meanwhile.

use pyrite_engine::model::VaultPath;
use pyrite_engine::{Session, io};
use pyrite_harness::{Effect, Tool};
use serde_json::{Value, json};

/// Characters of one result, at most: the model's memory is short.
const MAX_RESULT: usize = 20_000;

/// Notes a search gives, at most.
const MAX_FOUND: usize = 20;

/// Lines of a note a search gives, at most: for more, the model reads the note.
const MAX_LINES: usize = 5;

/// The tools that only read.
pub fn reading() -> Vec<Tool<Session>> {
    vec![
        Tool::new(
            "list_notes",
            "The vault's notes, by path.",
            Effect::Read,
            json!({"type": "object", "properties": {}}),
            list_notes,
        ),
        Tool::new(
            "search",
            "Find notes: words that must all appear, \"exact phrases\", -excluded, tag:…, path:….",
            Effect::Read,
            json!({"type": "object", "required": ["query"], "properties": {"query": {"type": "string"}}}),
            search,
        ),
        Tool::new(
            "open_note",
            "The note the person has on the screen, and what is selected in it: what they mean by \"this note\", \"here\" or \"this\".",
            Effect::Read,
            json!({"type": "object", "properties": {}}),
            open_note,
        ),
        Tool::new(
            "read_note",
            "A note's lines, numbered, as Pyrite has it (saved or not, properties included); by range for a long one.",
            Effect::Read,
            json!({"type": "object", "required": ["path"], "properties": {
                "path": {"type": "string", "description": "Its path in the vault, such as Folder/Note.md"},
                "from": {"type": "integer", "description": "The first line, from 1"},
                "to": {"type": "integer", "description": "The last line"}}}),
            read_note,
        ),
        Tool::new(
            "links",
            "A note's links (and the notes they lead to), the notes that link to it, and its neighbours one link further.",
            Effect::Read,
            json!({"type": "object", "required": ["path"], "properties": {"path":
                {"type": "string", "description": "Its path in the vault, such as Folder/Note.md"}}}),
            links,
        ),
    ]
}

/// The tools that change notes, each of which can be put back ([`put_back`]).
pub fn writing() -> Vec<Tool<Session>> {
    vec![
        Tool::new(
            "edit_note",
            "Replace a passage of a note by another: `old` must be in the note exactly once, as read_note gives it (without the line numbers). Read the note first.",
            Effect::Undoable,
            json!({"type": "object", "required": ["path", "old", "new"], "properties": {
                "path": {"type": "string", "description": "Its path in the vault, such as Folder/Note.md"},
                "old": {"type": "string", "description": "The passage as it is, there once only"},
                "new": {"type": "string", "description": "What it becomes"}}}),
            edit_note,
        ),
        Tool::new(
            "create_note",
            "Create a note, never over another; its folders are made.",
            Effect::Undoable,
            json!({"type": "object", "required": ["path", "text"], "properties": {
                "path": {"type": "string", "description": "Its path in the vault, such as Folder/Note.md"},
                "text": {"type": "string", "description": "Its Markdown"}}}),
            create_note,
        ),
    ]
}

/// Refused, whatever the mode: a note read could tell the assistant to write there what it
/// would then follow at every message.
fn not_the_persons(path: &str) -> Result<(), String> {
    if pyrite_engine::slash::is_the_persons(path) {
        return Err("Only the person writes there: it holds what they tell you. Give them the text to add.".into());
    }
    Ok(())
}

fn edit_note(s: &mut Session, p: &Value) -> Result<String, String> {
    not_the_persons(text(p, "path")?)?;
    let params = json!({"path": text(p, "path")?, "old": text(p, "old")?, "new": text(p, "new")?});
    let done = command(s, "note.edit", &params)?;
    let line = done.get("line").and_then(Value::as_u64).unwrap_or(0);
    Ok(format!("Done: {} changed at line {line}.", text(p, "path")?))
}

fn create_note(s: &mut Session, p: &Value) -> Result<String, String> {
    not_the_persons(text(p, "path")?)?;
    let done = command(s, "note.create", &json!({"path": text(p, "path")?, "text": text(p, "text")?}))?;
    let created = done.get("created").and_then(Value::as_str).unwrap_or_default();
    Ok(format!("Done: {created} created."))
}

/// Put back what a call of [`writing`]'s tools changed: the passage it wrote becomes what it
/// replaced; the note it created goes where deleted files go. Refused when that can't be
/// told for sure: the note changed since, or the passage written was empty.
pub fn put_back(s: &mut Session, tool: &str, p: &Value) -> Result<(), String> {
    match tool {
        "edit_note" => {
            let (old, new) = (text(p, "old")?, text(p, "new")?);
            if new.is_empty() {
                return Err("a passage removed can't be put back from here: Undo in the note, or File recovery".into());
            }
            command(s, "note.edit", &json!({"path": text(p, "path")?, "old": new, "new": old})).map(|_| ())
        }
        "create_note" => {
            let read = command(s, "note.read", &json!({"path": created_path(text(p, "path")?)}))?;
            let now = read.get("text").and_then(Value::as_str).unwrap_or_default();
            if now.trim_end() != text(p, "text")?.trim_end() {
                return Err("the note changed since it was created: it stays".into());
            }
            command(s, "file.delete", &json!({"path": created_path(text(p, "path")?)})).map(|_| ())
        }
        _ => Err(format!("`{tool}` changes nothing that can be put back")),
    }
}

/// The path `note.create` gave a note asked for as `path`.
fn created_path(path: &str) -> String {
    let path = path.trim();
    if path.to_lowercase().ends_with(".md") { path.to_string() } else { format!("{path}.md") }
}

fn list_notes(s: &mut Session, _: &Value) -> Result<String, String> {
    let mut notes: Vec<&str> = s.graph.notes().map(VaultPath::as_str).collect();
    notes.sort_unstable();
    Ok(cut(&notes.join("\n")))
}

/// The notes found, each with its lines that match: whole notes are left out until it fits,
/// for JSON cut short would be read as nothing.
fn search(s: &mut Session, p: &Value) -> Result<String, String> {
    let params = json!({"query": text(p, "query")?, "limit": MAX_FOUND});
    let found = command(s, "search.global", &params)?;
    let notes = found.get("results").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut results: Vec<Value> = notes.iter().map(note_found).collect();
    let mut truncated = found.get("truncated").and_then(Value::as_bool).unwrap_or(false);
    loop {
        let answer = json!({"count": results.len(), "truncated": truncated, "results": results}).to_string();
        if answer.chars().count() <= MAX_RESULT || results.pop().is_none() {
            return Ok(answer);
        }
        truncated = true;
    }
}

/// A note `search.global` found, as the model needs it: its path, its first lines that match,
/// and how many more the search gathered.
fn note_found(note: &Value) -> Value {
    let matches = note.get("matches").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let lines: Vec<&str> =
        matches.iter().filter_map(|m| m.get("text").and_then(Value::as_str)).take(MAX_LINES).collect();
    let more = matches.len().saturating_sub(lines.len());
    let mut found = json!({"path": note.get("path"), "lines": lines});
    if more > 0
        && let Some(found) = found.as_object_mut()
    {
        found.insert("more".into(), json!(more));
    }
    found
}

/// As it is in the window, saved or not.
fn open_note(s: &mut Session, _: &Value) -> Result<String, String> {
    let tab = &s.tab;
    let elsewhere = tab.graph_view.is_some() || tab.canvas.is_some() || tab.base.is_some() || tab.media.is_some();
    if elsewhere || s.tab_is_empty() {
        return Err("No note is open.".into());
    }
    let path = s.vault_root.as_deref().zip(tab.path.as_deref()).and_then(|(root, p)| io::vault_relative(root, p));
    let note = json!({"path": path, "selected": cut(&s.selected_text()), "text": cut(&tab.doc.plain_text())});
    Ok(note.to_string())
}

/// Through `note.read`: each line after its number, so that the model can name a range and
/// quote a passage to edit; the range given says where it stops.
fn read_note(s: &mut Session, p: &Value) -> Result<String, String> {
    let mut params = json!({"path": text(p, "path")?});
    for bound in ["from", "to"] {
        if let (Some(n), Some(o)) = (p.get(bound).and_then(Value::as_u64), params.as_object_mut()) {
            o.insert(bound.into(), json!(n));
        }
    }
    let read = command(s, "note.read", &params)?;
    let from = read.get("from").and_then(Value::as_u64).unwrap_or(1);
    let total = read.get("total").and_then(Value::as_u64).unwrap_or(0);
    let lines = read.get("text").and_then(Value::as_str).unwrap_or_default();
    let mut out = String::new();
    let mut last = from.saturating_sub(1);
    for (n, line) in (from..).zip(lines.lines()) {
        out.push_str(&format!("{n}: {line}\n"));
        last = n;
    }
    if last < total {
        out.push_str(&format!("[lines {from} to {last} of {total}: read on with from = {}]", last + 1));
    } else if total == 0 {
        out.push_str("[the note is empty]");
    }
    Ok(cut(&out))
}

fn links(s: &mut Session, p: &Value) -> Result<String, String> {
    let found = command(s, "note.links", &json!({"path": text(p, "path")?}))?;
    Ok(cut(&found.to_string()))
}

/// A command for the model. Its error goes back to the model as the tool's answer, and the status
/// bar keeps what it showed: there it would read as the person's own mistake.
fn command(s: &mut Session, id: &str, params: &Value) -> Result<Value, String> {
    let status = s.status.clone();
    s.run(id, params).map_err(|e| {
        s.status = status;
        e.to_string()
    })
}

fn text<'a>(p: &'a Value, name: &str) -> Result<&'a str, String> {
    p.get(name).and_then(Value::as_str).ok_or_else(|| format!("`{name}` is missing, or isn't a text."))
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_RESULT).and_then(|(end, _)| text.get(..end)) {
        Some(start) => format!("{start}\n[cut at {MAX_RESULT} characters]"),
        None => text.to_string(),
    }
}
