//! What the assistant can read in a vault (what it can change is in `changes`). Tools name the
//! note they act on, and never touch the tab or the caret: the person goes on writing meanwhile.

use pyrite_engine::model::VaultPath;
use pyrite_engine::{CmdError, Session, io};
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
            // `open_note` first: a small model took it for a way to open the one it named.
            "current_note",
            "The note the person has on the screen now, and what is selected in it: what they mean by \"this note\", \"here\" or \"this\". For another note, use read_note.",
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
pub(crate) fn command(s: &mut Session, id: &str, params: &Value) -> Result<Value, String> {
    let status = s.status.clone();
    s.run(id, params).map_err(|e| {
        s.status = status;
        for_model(s, &e)
    })
}

/// An error as the model reads it: a vault's place on the disk, and the person's folder, often
/// their name, stay out of what is sent to a server.
pub(crate) fn for_model(s: &Session, error: &CmdError) -> String {
    let text = error.to_string();
    let home = io::home();
    let root = s.vault_root.as_ref().and_then(|r| r.to_str());
    let places = [(root, ""), (home.as_ref().and_then(|h| h.to_str()), "~/")];
    places
        .into_iter()
        .filter_map(|(place, by)| Some((place?.trim_end_matches(['/', '\\']), by)))
        .filter(|(place, _)| !place.is_empty())
        // (Windows writes its paths with either.)
        .flat_map(|(place, by)| ['/', '\\'].map(|end| (format!("{place}{end}"), by)))
        .fold(text, |text, (place, by)| text.replace(&place, by))
}

pub(crate) fn text<'a>(p: &'a Value, name: &str) -> Result<&'a str, String> {
    p.get(name).and_then(Value::as_str).ok_or_else(|| format!("`{name}` is missing, or isn't a text."))
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_RESULT).and_then(|(end, _)| text.get(..end)) {
        Some(start) => format!("{start}\n[cut at {MAX_RESULT} characters]"),
        None => text.to_string(),
    }
}
