//! Notes named by their path: read, their links, edited, created. For agents (the chat's
//! assistant, Claude Code through MCP, the command line): unlike the editor's commands, they
//! act on the note they name, wherever it is, and never move the tab or the caret, so the
//! person can go on writing meanwhile (`docs/harness/pyrite.md`, step A1).
//!
//! A note open in the active tab is read and edited there, saved or not: an edit is one undo
//! step. Any other note is read from its file (a note in a tab in the background is always
//! saved) and an edit writes it back, its former text kept first in its File Recovery history.
//! `cmd::note_files` moves and deletes them.

use std::collections::{HashMap, HashSet};

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

/// Lines `note.read` gives at once, at most: a model's memory is short, and a range reads the
/// rest.
pub const MAX_READ_LINES: usize = 2_000;
/// Links of each kind `note.links` gives, at most.
const MAX_LINKS: usize = 200;
/// Neighbours `note.links` gives, at most.
const MAX_NEIGHBOURS: usize = 20;
/// The note's own links and backlinks whose links are followed to find its neighbours.
const MAX_NEAR: usize = 500;

/// Why an edit that changes nothing is refused.
pub const SAME: &str = "`new` is the same as `old`: nothing would change";
/// Notes named for one that isn't there, at most.
const MAX_MEANT: usize = 3;
/// Lines taken on each side of an edit, at most, to tell its place ([`undo`]).
const MAX_UNDO_LINES: usize = 20;

params! {
    pub struct ReadNote {
        /// Its path in the vault, such as `Folder/Note.md`.
        path: String,
        /// The first line to give, from 1; default 1.
        from: Option<usize>,
        /// The last line to give; default: `MAX_READ_LINES` lines from `from`.
        to: Option<usize>,
    }
}

params! {
    pub struct NotePath {
        /// Its path in the vault, such as `Folder/Note.md`.
        path: String,
    }
}

params! {
    pub struct EditNote {
        /// Its path in the vault, such as `Folder/Note.md`.
        path: String,
        /// The passage to replace, exactly as it is in the note (Markdown and properties
        /// included); it must be there once only.
        old: String,
        /// What takes its place (line breaks allowed; empty: the passage is removed).
        new: String,
    }
}

params! {
    pub struct CreateNote {
        /// Its path in the vault, such as `Folder/Note.md` (`.md` is added when missing).
        path: String,
        /// Its Markdown; default: empty.
        text: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("note.read", "Read a Note", "File", read)
            .icon("read")
            .note("as Pyrite has it, saved or not, properties included; `from` and `to` count lines from 1; `total` says how many there are")
            .example(r#"{"path": "Projects/Plan.md", "from": 1, "to": 40}"#)
            .when(has_vault)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("note.links", "A Note's Links", "File", links)
            .icon("link")
            .note("its links (each with the note it leads to, or null), the notes that link to it, and its neighbours: the notes most often one link away from those")
            .example(r#"{"path": "Projects/Plan.md"}"#)
            .when(has_vault)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("note.edit", "Edit a Note", "File", edit)
            .icon("edit")
            .note("replaces `old`, which must be in the note exactly once, by `new`; in the active tab, one undo step; elsewhere the file is written, its former text kept in File Recovery first; the caret and the tab stay where they are. `undo`, when there is one, is the `old` and `new` that put it back; otherwise the same ones the other way round do")
            .example(r#"{"path": "Projects/Plan.md", "old": "- [ ] Call the hall", "new": "- [x] Call the hall"}"#)
            .when(has_vault)
            .not_in_palette()
            .files(),
        CommandSpec::new("note.create", "Create a Note", "File", create)
            .icon("new")
            .note("never over another note: fails if the path is taken; its folders are made; it isn't opened")
            .example(r##"{"path": "Projects/Ideas.md", "text": "# Ideas\n"}"##)
            .when(has_vault)
            .not_in_palette()
            .keeps_document()
            .files(),
    ]
}

pub(super) fn has_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_some() { None } else { Some("open a vault first") }
}

/// The note `path` names, which must be one of the vault's.
pub(crate) fn note(s: &Session, path: &str) -> Result<VaultPath, CmdError> {
    let note = VaultPath::new(path.trim())?;
    if s.graph.contains(&note) {
        return Ok(note);
    }
    let meant = namesakes(s, &note);
    let hint =
        if meant.is_empty() { " (paths end in .md)".into() } else { format!(": did you mean {}?", meant.join(" or ")) };
    Err(CmdError::Params(format!("no note `{}` in the vault{hint}", note.as_str())))
}

/// The notes of the same name as `wanted` in other folders, case aside: a model often gives a
/// note's name for its path.
fn namesakes(s: &Session, wanted: &VaultPath) -> Vec<String> {
    let name = wanted.note_name().to_lowercase();
    let same = s.graph.notes().filter(|n| n.note_name().to_lowercase() == name);
    same.take(MAX_MEANT).map(|n| format!("`{}`", n.as_str())).collect()
}

/// Whether `note` is the one in the active tab.
pub(super) fn in_active_tab(s: &Session, note: &VaultPath) -> bool {
    s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p)).as_ref() == Some(note)
}

/// The note's Markdown as Pyrite has it: the active tab's, saved or not, else its file's.
pub fn text_of(s: &Session, note: &VaultPath) -> Result<String, CmdError> {
    if in_active_tab(s, note) {
        return crate::recovery::text_of(&s.tab.doc)
            .ok_or_else(|| CmdError::Failed(format!("couldn't write {} as Markdown", note.as_str())));
    }
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    io::read_text(&s.access, &root.join(note.as_str()), pyrite_model::MAX_DOC_BYTES)
}

fn read(s: &mut Session, v: ReadNote) -> CmdResult {
    let note = note(s, &v.path)?;
    let text = text_of(s, &note)?;
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let from = v.from.unwrap_or(1).max(1);
    let to = v.to.unwrap_or(usize::MAX).min(from.saturating_add(MAX_READ_LINES - 1)).min(total);
    let shown = lines.get(from.saturating_sub(1)..to).map_or_else(String::new, |l| l.join("\n"));
    Ok(
        json!({"path": note.as_str(), "total": total, "from": from, "to": to.max(from.saturating_sub(1)), "text": shown}),
    )
}

fn links(s: &mut Session, v: NotePath) -> CmdResult {
    let note = note(s, &v.path)?;
    let outgoing: Vec<Value> = s
        .graph
        .outgoing_links(&note)
        .iter()
        .take(MAX_LINKS)
        .map(|l| json!({"target": l.target, "note": s.graph.resolve(&l.target).map(VaultPath::as_str)}))
        .collect();
    let mut backlinks = s.graph.backlinks(&note);
    backlinks.sort_unstable();
    let linked: Vec<VaultPath> =
        s.graph.outgoing_links(&note).iter().filter_map(|l| s.graph.resolve(&l.target)).cloned().collect();
    let neighbours = neighbours(s, &note, &linked, &backlinks);
    let names =
        |v: &[VaultPath]| v.iter().take(MAX_LINKS).map(VaultPath::as_str).map(str::to_string).collect::<Vec<_>>();
    Ok(json!({
        "path": note.as_str(),
        "outgoing": outgoing,
        "backlinks": names(&backlinks),
        "neighbours": names(&neighbours),
    }))
}

/// The notes one link away from the note's own links and backlinks, that it isn't linked with
/// itself: the most often reached first, then by path. A hub's thousands of links are cut to
/// [`MAX_NEAR`] first.
fn neighbours(s: &Session, note: &VaultPath, linked: &[VaultPath], backlinks: &[VaultPath]) -> Vec<VaultPath> {
    let direct: HashSet<&VaultPath> = linked.iter().chain(backlinks).collect();
    let mut count: HashMap<VaultPath, usize> = HashMap::new();
    for near in linked.iter().chain(backlinks).take(MAX_NEAR) {
        let further: Vec<VaultPath> =
            s.graph.outgoing_links(near).iter().filter_map(|l| s.graph.resolve(&l.target)).cloned().collect();
        for other in further.into_iter().chain(s.graph.backlinks(near)) {
            if &other != note && !direct.contains(&other) {
                *count.entry(other).or_insert(0) += 1;
            }
        }
    }
    let mut found: Vec<(VaultPath, usize)> = count.into_iter().collect();
    found.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found.into_iter().take(MAX_NEIGHBOURS).map(|(n, _)| n).collect()
}

/// The note `note.edit` would change, its text now, and where in it the passage is; or why it
/// can't. Nothing is changed.
pub fn plan_edit(s: &Session, path: &str, old: &str) -> Result<(VaultPath, String, usize), CmdError> {
    let note = note(s, path)?;
    if old.is_empty() {
        return Err(CmdError::Params("`old` is empty: give the passage to replace".into()));
    }
    let text = text_of(s, &note)?;
    let at = once(&text, old, note.as_str())?;
    Ok((note, text, at))
}

fn edit(s: &mut Session, v: EditNote) -> CmdResult {
    if v.old == v.new && !v.old.is_empty() {
        return Err(CmdError::Params(SAME.into()));
    }
    // Checked before anything changes, to say where the passage is.
    let (note, text, at) = plan_edit(s, &v.path, &v.old)?;
    let line = text.get(..at).map_or(0, |before| before.matches('\n').count()) + 1;
    let (old, new) = (v.old, v.new);
    let done = crate::rewrite::each_note(s, [note.clone()], |doc| {
        let text = crate::recovery::text_of(doc)
            .ok_or_else(|| CmdError::Failed("couldn't write the note as Markdown".into()))?;
        let at = once(&text, &old, "the note")?;
        let mut edited = String::with_capacity(text.len().saturating_add(new.len()));
        edited.push_str(text.get(..at).unwrap_or_default());
        edited.push_str(&new);
        edited.push_str(text.get(at.saturating_add(old.len())..).unwrap_or_default());
        let mut changed = pyrite_formats::read(pyrite_formats::Format::Markdown, edited.as_bytes())?;
        changed.title = std::mem::take(&mut doc.title);
        changed.path = doc.path.take();
        *doc = changed;
        Ok(1)
    })?;
    if let Some(why) = done.failed.first() {
        return Err(CmdError::Failed(why.clone()));
    }
    let mut answer = json!({"path": note.as_str(), "line": line});
    if let (Some(undo), Some(o)) = (undo(&text, at, &old, &new), answer.as_object_mut()) {
        o.insert("undo".into(), undo);
    }
    Ok(answer)
}

/// The passages that put an edit back, when giving `new` for `old` wouldn't: nothing took the
/// passage's place, or what did is elsewhere in the note too. Lines around it are taken until it
/// is there once only.
fn undo(text: &str, at: usize, old: &str, new: &str) -> Option<Value> {
    let (before, after) = (text.get(..at)?, text.get(at.checked_add(old.len())?..)?);
    let edited = [before, new, after].concat();
    let once = |passage: &str| !passage.is_empty() && edited.match_indices(passage).nth(1).is_none();
    if once(new) {
        return None;
    }
    let (mut head, mut tail) = (before.len(), 0usize);
    for _ in 0..MAX_UNDO_LINES {
        // One more line on each side: the rest of the line first.
        head = before.get(..head)?.trim_end_matches('\n').rfind('\n').map_or(0, |i| i + 1);
        let rest = after.get(tail..)?;
        tail += rest.find('\n').map_or(rest.len(), |i| i + 1);
        let around = |middle: &str| Some([before.get(head..)?, middle, after.get(..tail)?].concat());
        let (is, was) = (around(new)?, around(old)?);
        if once(&is) {
            return Some(json!({"old": is, "new": was}));
        }
    }
    None
}

/// Where `passage` is in `text`, when it is there exactly once.
fn once(text: &str, passage: &str, note: &str) -> Result<usize, CmdError> {
    let mut found = text.match_indices(passage);
    match (found.next(), found.next()) {
        (Some((at, _)), None) => Ok(at),
        (None, _) => {
            Err(CmdError::Params(format!("`old` isn't in {note}: give the passage exactly as it is (note.read)")))
        }
        (Some(_), Some(_)) => {
            let n = 2 + found.count();
            Err(CmdError::Params(format!("`old` is in {note} {n} times: give a longer passage, there once only")))
        }
    }
}

/// The note `note.create` would make, or why it can't. Nothing is changed.
pub fn plan_create(s: &Session, path: &str) -> Result<VaultPath, CmdError> {
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let trimmed = path.trim();
    let wanted = if trimmed.to_lowercase().ends_with(".md") { trimmed.to_string() } else { format!("{trimmed}.md") };
    let note = VaultPath::new(&wanted)?;
    if io::exists(&s.access, &root.join(note.as_str())) || s.graph.contains(&note) {
        return Err(CmdError::Failed(format!("`{}` is taken: a note is never created over another", note.as_str())));
    }
    Ok(note)
}

fn create(s: &mut Session, v: CreateNote) -> CmdResult {
    let note = plan_create(s, &v.path)?;
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let file = root.join(note.as_str());
    if let Some(dir) = file.parent() {
        io::ensure_folder(&s.access, dir)?;
    }
    io::write_text(&s.access, &file, v.text.as_deref().unwrap_or_default())?;
    crate::vault::saved(s, &file);
    Ok(json!({"created": note.as_str()}))
}
