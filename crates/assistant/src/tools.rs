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

fn search(s: &mut Session, p: &Value) -> Result<String, String> {
    let params = json!({"query": text(p, "query")?, "limit": MAX_FOUND});
    let found = s.run("search.global", &params).map_err(|e| e.to_string())?;
    Ok(cut(&found.to_string()))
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
