//! A call of the assistant's in a person's words and language: for the window's chat, and for the
//! editors that show it through the Agent Client Protocol.

use pyrite_engine::chat::ChatMode;
use pyrite_harness::Call;
use pyrite_i18n::{fill, tr};
use serde_json::Value;

/// Characters of a title, a search or an error shown on one line.
pub const MAX_SHOWN: usize = 300;

/// A mode's name, and what it lets the assistant do.
pub fn mode(mode: ChatMode) -> (&'static str, &'static str) {
    match mode {
        ChatMode::Plan => (tr("Reads only"), tr("The assistant reads your notes and changes nothing")),
        ChatMode::Ask => (tr("Asks first"), tr("The assistant asks before each change it makes")),
        ChatMode::Auto => {
            (tr("Auto"), tr("The assistant edits and creates notes by itself, and asks before moving or deleting one"))
        }
    }
}

/// What a call does, on a line.
pub fn title(call: &Call) -> String {
    let note = || note_name(given(call, "path"));
    match call.tool.as_str() {
        "read_note" => fill(tr("Reads {note}"), &[("note", &one_line(without_md(given(call, "path")), MAX_SHOWN))]),
        "search" => fill(tr("Searches for “{words}”"), &[("words", &one_line(given(call, "query"), MAX_SHOWN))]),
        "current_note" | "open_note" => tr("Reads the open note").to_string(),
        "list_notes" => tr("Lists the notes").to_string(),
        "links" => fill(tr("Follows the links of {note}"), &[("note", &note())]),
        "edit_note" => fill(tr("Edits {note}"), &[("note", &note())]),
        "create_note" => fill(tr("Creates {note}"), &[("note", &note())]),
        "move_note" => fill(tr("Moves {note} to {place}"), &[("note", &note()), ("place", &place(given(call, "to")))]),
        "delete_note" => fill(tr("Deletes {note}"), &[("note", &note())]),
        "remember" => fill(tr("Remembers: {fact}"), &[("fact", &one_line(given(call, "fact"), MAX_SHOWN))]),
        tool => one_line(tool, MAX_SHOWN),
    }
}

/// What a call would do that its title and its text don't say, a sentence each: `shown` is what
/// its tool's preview gave.
pub fn details(call: &Call, shown: &Value) -> Vec<String> {
    match call.tool.as_str() {
        "move_note" => moving(shown),
        "delete_note" => deleting(shown),
        "remember" => {
            let before = shown.get("instead").and_then(Value::as_str);
            before.map(|b| fill(tr("In place of: {fact}"), &[("fact", &b)])).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

fn moving(shown: &Value) -> Vec<String> {
    let links = shown.get("links").and_then(Value::as_u64).unwrap_or(0);
    let follow = (links > 0).then(|| fill(tr("Links to it that will follow: {n}"), &[("n", &links)]));
    let kept = names(shown, "linksKept")
        .into_iter()
        .map(|file| fill(tr("The link to it in {file} stays as it is: only you write there"), &[("file", &file)]));
    follow.into_iter().chain(kept).collect()
}

fn deleting(shown: &Value) -> Vec<String> {
    let place = match shown.get("trash").and_then(Value::as_str) {
        Some("vault") => tr("It goes to the vault's trash"),
        Some("system") => tr("It goes to the system's trash"),
        _ => tr("It is deleted for good"),
    };
    let count = shown.get("linkedFromCount").and_then(Value::as_u64).unwrap_or(0);
    let linked = (count > 0).then(|| {
        let named: Vec<String> = names(shown, "linkedFrom").into_iter().map(note_name).collect();
        let more = if (named.len() as u64) < count { "…" } else { "" };
        fill(tr("Notes that link to it: {notes}"), &[("notes", &format!("{}{more}", named.join(", ")))])
    });
    std::iter::once(place.to_string()).chain(linked).collect()
}

fn names<'a>(shown: &'a Value, key: &str) -> Vec<&'a str> {
    shown.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

/// A text parameter of a call, or nothing.
pub fn given<'a>(call: &'a Call, name: &str) -> &'a str {
    call.parameters.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// A note's name, from its path.
pub fn note_name(path: &str) -> String {
    one_line(without_md(path.rsplit('/').next().unwrap_or(path)), MAX_SHOWN)
}

/// Where a note goes: its new path, or the folder it was given.
pub fn place(to: &str) -> String {
    let to = to.trim();
    one_line(if to.len() > 1 { without_md(to.trim_end_matches('/')) } else { to }, MAX_SHOWN)
}

fn without_md(path: &str) -> &str {
    path.strip_suffix(".md").unwrap_or(path)
}

/// A text on one line, at most `max` characters of it.
pub fn one_line(text: &str, max: usize) -> String {
    let line: String = text.chars().take(max).map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    let cut = text.chars().nth(max).is_some();
    if cut { format!("{}…", line.trim_end()) } else { line }
}
