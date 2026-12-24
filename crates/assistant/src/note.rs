//! A conversation made a note: what was said, and the notes it changed. What the model thought and
//! what its tools read stay in the conversation, which is kept beside: a note is for a person to
//! read again.

use pyrite_engine::Session;
use pyrite_engine::cmd::links::free_note;
use pyrite_harness::{Call, Record};
use pyrite_i18n::{fill, tr};
use serde_json::json;

use crate::say::{given, note_name};
use crate::talk::said;

/// Characters of the note's name.
const MAX_NAME: usize = 80;

/// Make a note of a conversation, named `name`, or after what the person said first; its path.
pub fn make(s: &mut Session, records: &[Record], name: Option<&str>) -> Result<String, String> {
    let first = records.iter().find_map(said).ok_or("nothing was said yet")?;
    let title = name.unwrap_or_else(|| first.lines().next().unwrap_or_default());
    let path = free_note(s, title, MAX_NAME).map_err(|e| e.to_string())?;
    let done = s.run("note.create", &json!({"path": path.as_str(), "text": text(records)}));
    done.map(|_| path.as_str().to_string()).map_err(|e| e.to_string())
}

/// What was said: the person's words in quotes, as the chat shows them, then the answers.
fn text(records: &[Record]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for record in records {
        match record {
            Record::User(_) | Record::Command { .. } => {
                let quoted: Vec<String> =
                    said(record).unwrap_or_default().lines().map(|l| format!("> {l}").trim_end().to_string()).collect();
                parts.push(quoted.join("\n"));
            }
            Record::Assistant(text) if !text.trim().is_empty() => parts.push(text.trim().to_string()),
            _ => {}
        }
    }
    let changed = changed(records);
    if !changed.is_empty() {
        parts.push(fill(tr("Notes changed: {notes}"), &[("notes", &changed.join(", "))]));
    }
    parts.push(String::new());
    parts.join("\n\n").trim_end().to_string() + "\n"
}

/// Links to the notes the conversation changed and didn't put back, each once.
fn changed(records: &[Record]) -> Vec<String> {
    let done = |call: &Call| {
        records.iter().any(|r| matches!(r, Record::Returned(r) if r.id == call.id && r.outcome.is_done()))
    };
    let back = |call: &Call| records.iter().any(|r| matches!(r, Record::PutBack(id) if *id == call.id));
    let mut links: Vec<String> = Vec::new();
    for record in records {
        let Record::Called(call) = record else { continue };
        let path = match call.tool.as_str() {
            "edit_note" | "create_note" => given(call, "path"),
            "move_note" => given(call, "to"),
            _ => continue,
        };
        let link = format!("[[{}]]", note_name(path));
        if done(call) && !back(call) && !links.contains(&link) {
            links.push(link);
        }
    }
    links
}
