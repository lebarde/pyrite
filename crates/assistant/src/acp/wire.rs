//! The assistant's records as the protocol's messages, and the editor's message as one of ours.

use std::path::Path;

use pyrite_engine::chat::{ChatMode, ModelRow};
use pyrite_engine::clock::DateTime;
use pyrite_engine::conversations::Kept;
use pyrite_engine::slash::Offered;
use pyrite_harness::{Call, Outcome, Question, Record};
use pyrite_i18n::tr;
use serde_json::{Value, json};

use super::{INVALID_PARAMS, Refusal};
use crate::say;

/// What the editor answers with ([`permission`]).
pub const ALLOW: &str = "allow";
/// The same, for the tool's next calls too.
pub const ALWAYS: &str = "always";
const REFUSE: &str = "refuse";

/// A message about the conversation `id`.
pub fn update(id: &str, update: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": id, "update": update}})
}

/// Something said in the answer, part of the message `message`.
pub fn said(text: &str, message: &str) -> Value {
    json!({"sessionUpdate": "agent_message_chunk", "messageId": message, "content": {"type": "text", "text": text}})
}

/// What the editor was told of a conversation.
#[derive(Default)]
pub struct Told {
    /// Its records told whole, and the bytes told of the next one, which grows.
    records: usize,
    bytes: usize,
    /// The summary being written was announced, under this number.
    summary: Option<usize>,
    /// The person stopped the turn under way.
    pub cancelled: bool,
}

impl Told {
    /// What the person just typed is on their screen already.
    pub fn skip_what_was_typed(&mut self, records: &[Record]) {
        let typed = matches!(records.last(), Some(Record::User(_) | Record::Command { .. }));
        if typed {
            (self.records, self.bytes) = (records.len(), 0);
        }
    }

    /// What is new in the conversation, as updates. `replay`: all of it at once, the person's own
    /// words included.
    pub fn records(&mut self, records: &[Record], vault: &Path, summaries: bool, replay: bool) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(record) = records.get(self.records) {
            let last = self.records.saturating_add(1) == records.len();
            let message = format!("m{}", self.records);
            match record {
                Record::Assistant(text) | Record::Thought(text) => {
                    let kind = if matches!(record, Record::Thought(_)) {
                        "agent_thought_chunk"
                    } else {
                        "agent_message_chunk"
                    };
                    if let Some(more) = text.get(self.bytes..).filter(|t| !t.is_empty()) {
                        out.push(chunk(kind, &message, more));
                    }
                    self.bytes = text.len();
                    // It may grow still.
                    if last && !replay {
                        break;
                    }
                }
                Record::User(text) | Record::Command { typed: text, .. } => {
                    out.push(chunk("user_message_chunk", &message, text));
                }
                Record::Called(call) => out.push(called(call, vault)),
                Record::Returned(returned) => {
                    let of = |r: &Record| matches!(r, Record::Called(c) if c.id == returned.id);
                    let call = records.iter().find(|r| of(r));
                    out.extend(
                        call.and_then(
                            |r| if let Record::Called(c) = r { Some(done(c, &returned.outcome)) } else { None },
                        ),
                    );
                }
                Record::Compacted { summary, .. } if summaries => {
                    let id = self.summary.take().unwrap_or(self.records);
                    out.push(json!({"sessionUpdate": "compaction_update", "compactionId": format!("c{id}"),
                        "status": "completed", "summary": [{"type": "text", "text": summary}]}));
                }
                _ => {}
            }
            (self.records, self.bytes) = (self.records.saturating_add(1), 0);
        }
        out
    }

    /// A summary begins, or ended without one.
    pub fn summing_up(&mut self, now: bool, records: &[Record]) -> Option<Value> {
        let status = |id: usize, status: &str| json!({"sessionUpdate": "compaction_update", "compactionId": format!("c{id}"), "status": status});
        match (now, self.summary) {
            (true, None) => {
                self.summary = Some(records.len());
                Some(status(records.len(), "in_progress"))
            }
            (false, Some(id)) => {
                self.summary = None;
                Some(status(id, if self.cancelled { "cancelled" } else { "failed" }))
            }
            _ => None,
        }
    }
}

fn chunk(kind: &str, message: &str, text: &str) -> Value {
    json!({"sessionUpdate": kind, "messageId": message, "content": {"type": "text", "text": text}})
}

/// The protocol's kinds of tools, for the editor to pick an icon.
fn kind(tool: &str) -> &'static str {
    match tool {
        "read_note" | "current_note" | "open_note" | "list_notes" | "links" => "read",
        "search" => "search",
        "edit_note" | "create_note" => "edit",
        "move_note" => "move",
        "delete_note" => "delete",
        _ => "other",
    }
}

/// Where a note is on the disk, as this system writes it.
fn on_disk(vault: &Path, note: &str) -> std::path::PathBuf {
    note.split('/').fold(vault.to_path_buf(), |at, part| at.join(part))
}

/// The note a call is about, by its path on the disk: the editor opens it.
fn locations(call: &Call, vault: &Path) -> Vec<Value> {
    let path = say::given(call, "path");
    if path.is_empty() { Vec::new() } else { vec![json!({"path": on_disk(vault, path)})] }
}

/// What a change writes, as the editor's differences.
fn diff(call: &Call, vault: &Path) -> Option<Value> {
    let path = on_disk(vault, say::given(call, "path"));
    match call.tool.as_str() {
        "edit_note" => Some(json!({"type": "diff", "path": path,
            "oldText": say::given(call, "old"), "newText": say::given(call, "new")})),
        "create_note" => Some(json!({"type": "diff", "path": path, "newText": say::given(call, "text")})),
        _ => None,
    }
}

fn text_content(text: &str) -> Value {
    json!({"type": "content", "content": {"type": "text", "text": text}})
}

fn called(call: &Call, vault: &Path) -> Value {
    json!({"sessionUpdate": "tool_call", "toolCallId": call.id, "title": say::title(call), "name": call.tool,
        "kind": kind(&call.tool), "status": "pending", "rawInput": call.parameters,
        "locations": locations(call, vault), "content": diff(call, vault).into_iter().collect::<Vec<_>>()})
}

/// How a call ended. A change that was made keeps its differences on the screen.
fn done(call: &Call, outcome: &Outcome) -> Value {
    let status = if outcome.is_done() { "completed" } else { "failed" };
    let mut update = json!({"sessionUpdate": "tool_call_update", "toolCallId": call.id, "status": status});
    let differs = matches!(call.tool.as_str(), "edit_note" | "create_note") && outcome.is_done();
    if let (false, Some(u)) = (differs, update.as_object_mut()) {
        let text = match outcome {
            Outcome::Refused => tr("Not allowed"),
            Outcome::Cancelled => tr("Cancelled before it ran"),
            other => other.for_model(),
        };
        u.insert("content".into(), json!([text_content(text)]));
    }
    update
}

/// The editor is asked for the person's yes: with the differences, or what the change would do.
pub fn permission(number: u64, id: &str, question: &Question<'_>, vault: &Path) -> Value {
    let call = question.call;
    let details = question.shown.map(|shown| say::details(call, shown)).unwrap_or_default();
    let mut content: Vec<Value> = diff(call, vault).into_iter().collect();
    if !details.is_empty() {
        content.push(text_content(&details.join("\n\n")));
    }
    let option = |id: &str, name: &str, kind: &str| json!({"optionId": id, "name": name, "kind": kind});
    let mut options = vec![option(ALLOW, tr("Allow"), "allow_once")];
    if question.always {
        options.push(option(ALWAYS, tr("Always in this conversation"), "allow_always"));
    }
    options.push(option(REFUSE, tr("Refuse"), "reject_once"));
    json!({"jsonrpc": "2.0", "id": number, "method": "session/request_permission", "params": {
        "sessionId": id,
        "toolCall": {"toolCallId": call.id, "title": say::title(call), "kind": kind(&call.tool), "status": "pending",
            "rawInput": call.parameters, "locations": locations(call, vault), "content": content},
        "options": options,
    }})
}

const MODES: [ChatMode; 3] = [ChatMode::Plan, ChatMode::Ask, ChatMode::Auto];

/// The modes, for the editors that know them only this way.
pub fn modes(current: ChatMode) -> Value {
    let all = MODES.map(|m| {
        let (name, description) = say::mode(m);
        json!({"id": m.as_str(), "name": name, "description": description})
    });
    json!({"currentModeId": current.as_str(), "availableModes": all})
}

/// The conversation's options: its mode and its model.
pub fn options(mode: ChatMode, model: &str, models: &[ModelRow]) -> Value {
    let modes = MODES.map(|m| {
        let (name, description) = say::mode(m);
        json!({"value": m.as_str(), "name": name, "description": description})
    });
    let models: Vec<Value> =
        models.iter().map(|m| json!({"value": m.model, "name": m.name, "description": m.connector})).collect();
    json!([
        {"id": "mode", "name": tr("Mode"), "category": "mode", "type": "select",
            "currentValue": mode.as_str(), "options": modes},
        {"id": "model", "name": tr("Model"), "category": "model", "type": "select",
            "currentValue": model, "options": models},
    ])
}

/// The `/` commands that make sense in an editor: the vault's, and those of Pyrite's about the
/// conversation itself.
pub fn commands(all: &[Offered]) -> Vec<Value> {
    let ours = |o: &&Offered| !o.built_in || matches!(o.from.as_str(), "chat.compact" | "chat.makeNote");
    let shown = |o: &Offered| {
        let what = if o.built_in { tr(&o.description).to_string() } else { o.description.clone() };
        let mut command = json!({"name": o.name, "description": what});
        if let (true, Some(c)) = (o.argument, command.as_object_mut()) {
            c.insert("input".into(), json!({"hint": "…"}));
        }
        command
    };
    all.iter().filter(ours).map(shown).collect()
}

/// A kept conversation in the editor's list.
pub fn listed(kept: &Kept, cwd: &str) -> Value {
    let mut listed = json!({"sessionId": kept.id, "cwd": cwd, "title": kept.title});
    if let (Some(at), Some(l)) = (kept.updated, listed.as_object_mut()) {
        let at = pyrite_engine::clock::format("YYYY-MM-DD[T]HH:mm:ss[Z]", &DateTime::from_unix(at));
        l.insert("updatedAt".into(), json!(at));
    }
    listed
}

/// The editor's message: what the person typed, and what they attached to it, for the model. A note
/// of the vault is named, so that the model reads it as it is now; anything else is what the editor
/// gave of it.
pub fn message(blocks: &[Value], vault: &Path) -> Result<(String, String), Refusal> {
    let mut typed: Vec<&str> = Vec::new();
    let mut attached: Vec<String> = Vec::new();
    for block in blocks {
        let text = |pointer: &str| block.pointer(pointer).and_then(Value::as_str);
        match text("/type") {
            Some("text") => typed.extend(text("/text")),
            Some("resource_link") => attached.push(link(text("/uri").unwrap_or_default(), text("/name"), vault)),
            Some("resource") => {
                let uri = text("/resource/uri").unwrap_or_default();
                attached.push(match (note_at(uri, vault), text("/resource/text")) {
                    (None, Some(body)) => format!("The person attached {uri}:\n<attached>\n{body}\n</attached>"),
                    _ => link(uri, None, vault),
                });
            }
            other => {
                let what = other.unwrap_or("nothing");
                return Err(Refusal::new(INVALID_PARAMS, format!("a message can't hold {what} here")));
            }
        }
    }
    let typed = typed.join("").trim().to_string();
    if typed.is_empty() && attached.is_empty() {
        return Err(Refusal::new(INVALID_PARAMS, "the message is empty"));
    }
    Ok((typed, attached.join("\n\n")))
}

fn link(uri: &str, name: Option<&str>, vault: &Path) -> String {
    match note_at(uri, vault) {
        Some(note) => format!("The person attached the note `{note}`: read it with read_note."),
        None => format!(
            "The person attached {} ({uri}), which isn't in the vault: you can't read it.",
            name.unwrap_or("a file")
        ),
    }
}

/// The vault's note a `file:` address names.
fn note_at(uri: &str, vault: &Path) -> Option<String> {
    let path = pyrite_engine::formats::percent_decode(uri.strip_prefix("file://")?);
    // (Windows: `file:///C:/Notes/A.md` is `C:/Notes/A.md`.)
    let drive = path.strip_prefix('/').filter(|p| p.get(1..2) == Some(":"));
    let inside = Path::new(drive.unwrap_or(&path)).strip_prefix(vault).ok()?;
    let note = inside.to_str()?.replace('\\', "/");
    (note.ends_with(".md") && !note.split('/').any(|p| p == "..")).then_some(note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notes_address_is_read_on_windows_too() {
        let at = |uri: &str, vault: &str| note_at(uri, Path::new(vault));
        assert_eq!(at("file:///home/me/Notes/a%20b/C.md", "/home/me/Notes").as_deref(), Some("a b/C.md"));
        assert_eq!(at("file:///C:/Users/me/Notes/a/C.md", "C:/Users/me/Notes").as_deref(), Some("a/C.md"));
        assert_eq!(at("file:///C:/Users/me/Other/C.md", "C:/Users/me/Notes"), None);
        assert_eq!(at("file:///", "/home"), None);
    }
}
