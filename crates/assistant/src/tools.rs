//! What the assistant can do in a vault: tools that name the note they act on, and never move
//! the caret.

use std::path::PathBuf;

use pyrite_engine::model::{MAX_DOC_BYTES, VaultPath};
use pyrite_engine::{Session, io, recovery, vault};
use rig_core::completion::ToolAnnotations;
use serde_json::{Value, json};

use crate::Tool;

/// Characters of one result, at most: the model's memory is short.
const MAX_RESULT: usize = 20_000;

/// Every tool, for a session with a vault.
pub fn vault_tools() -> Vec<Tool<Session>> {
    let reads = ToolAnnotations::default().with_read_only(true).with_open_world(false);
    // Undone with the note's history (File recovery).
    let undoable = ToolAnnotations::default().with_destructive(false).with_open_world(false);
    let path = json!({"type": "string", "description": "The note's path in the vault, such as Folder/Note.md"});
    [
        Tool::new(
            "list_notes",
            "The vault's notes, by path.",
            reads.clone(),
            json!({"type": "object", "properties": {}}),
            list_notes,
        ),
        Tool::new(
            "search",
            "Find notes: words that must all appear, \"exact phrases\", -excluded, tag:…, path:….",
            reads.clone(),
            json!({"type": "object", "required": ["query"], "properties": {"query": {"type": "string"}}}),
            search,
        ),
        Tool::new(
            "read_note",
            "A note's text.",
            reads,
            json!({"type": "object", "required": ["path"], "properties": {"path": path}}),
            read_note,
        ),
        Tool::new(
            "edit_note",
            "Replace one passage of a note by another. The old one must be there exactly once.",
            undoable,
            json!({"type": "object", "required": ["path", "old", "new"], "properties": {
                "path": path, "old": {"type": "string"}, "new": {"type": "string"}}}),
            edit_note,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn list_notes(s: &mut Session, _: &Value) -> Result<Value, String> {
    let mut notes: Vec<&str> = s.graph.notes().map(VaultPath::as_str).collect();
    notes.sort_unstable();
    Ok(cut(&notes.join("\n")))
}

fn search(s: &mut Session, p: &Value) -> Result<Value, String> {
    let found = s.run("search.global", &json!({"query": text(p, "query")?, "limit": 20})).map_err(|e| e.to_string())?;
    Ok(cut(&found.to_string()))
}

fn read_note(s: &mut Session, p: &Value) -> Result<Value, String> {
    let (_, text) = note(s, p)?;
    Ok(cut(&text))
}

fn edit_note(s: &mut Session, p: &Value) -> Result<Value, String> {
    let (file, before) = note(s, p)?;
    let (old, new) = (text(p, "old")?, text(p, "new")?);
    match before.matches(old).count() {
        1 => {}
        0 => return Err("`old` isn't in the note: read it again and copy the passage exactly.".into()),
        n => return Err(format!("`old` is there {n} times: give more of the text around it.")),
    }
    // A trial's limit: editing an open note must go through its document and its undo.
    if s.tab.path.as_ref() == Some(&file) {
        return Err("This note is open in the window: it can't be edited yet.".into());
    }
    recovery::take(s, &file, &before, true);
    io::write_text(&s.access, &file, &before.replacen(old, new, 1)).map_err(|e| e.to_string())?;
    vault::reindex(s);
    Ok(json!("Done."))
}

/// The note a call names: its file and its text.
fn note(s: &Session, p: &Value) -> Result<(PathBuf, String), String> {
    let root = s.vault_root.as_ref().ok_or("No vault is open.")?;
    let path = VaultPath::new(text(p, "path")?).map_err(|e| e.to_string())?;
    if !s.graph.contains(&path) {
        return Err(format!("No note at `{}`: use list_notes or search.", path.as_str()));
    }
    let file = root.join(path.as_str());
    let text = io::read_text(&s.access, &file, MAX_DOC_BYTES).map_err(|e| e.to_string())?;
    Ok((file, text))
}

fn text<'a>(p: &'a Value, name: &str) -> Result<&'a str, String> {
    p.get(name).and_then(Value::as_str).ok_or_else(|| format!("`{name}` is missing, or isn't a text."))
}

fn cut(text: &str) -> Value {
    match text.char_indices().nth(MAX_RESULT).and_then(|(end, _)| text.get(..end)) {
        Some(start) => json!(format!("{start}\n[cut at {MAX_RESULT} characters]")),
        None => json!(text),
    }
}
