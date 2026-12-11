//! What the assistant can do in a vault. Tools name the note they act on, and never touch the
//! tab or the caret: the person goes on writing meanwhile.

use pyrite_engine::model::{MAX_DOC_BYTES, VaultPath};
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
            "A note's text.",
            Effect::Read,
            json!({"type": "object", "required": ["path"], "properties": {"path":
                {"type": "string", "description": "Its path in the vault, such as Folder/Note.md"}}}),
            read_note,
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
    let found = s.run("search.global", &params).map_err(|e| e.to_string())?;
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

fn read_note(s: &mut Session, p: &Value) -> Result<String, String> {
    let root = s.vault_root.as_ref().ok_or("No vault is open.")?;
    let path = VaultPath::new(text(p, "path")?).map_err(|e| e.to_string())?;
    if !s.graph.contains(&path) {
        return Err(format!("No note at `{}`: use list_notes or search.", path.as_str()));
    }
    let file = root.join(path.as_str());
    let text = io::read_text(&s.access, &file, MAX_DOC_BYTES).map_err(|e| e.to_string())?;
    Ok(cut(&text))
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
