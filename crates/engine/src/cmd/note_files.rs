//! Notes named by their path, for agents, the rest: moved or renamed, deleted, put back from the
//! trash (`note.move`, `note.delete`, `note.restore`). Beside `cmd::notes`, with the same promise:
//! they act on the note they name and leave the tab and the caret where they are.
//!
//! Two things set them apart from what a person runs (`file.rename`, `file.delete`):
//!
//! - **They say first what they would do** (`preview`): how many links follow, where the note goes.
//!   The chat's assistant shows it with its question ([`plan_move`], [`plan_delete`]).
//! - **`AGENTS.md` is never written**, not even to follow a note that moved: a note renamed to a
//!   sentence would otherwise put that sentence in what the assistant obeys
//!   (`a_move_never_writes_the_instructions`). The link there stays as it is, and the answer
//!   says so.

use std::path::{Path, PathBuf};

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use super::file::{Bin, bin, delete_one, relocate};
use super::notes::{has_vault, in_active_tab, note, text_of};
use crate::slash::is_the_persons;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params, system_trash};

/// Notes named one by one in an answer, at most: past them, only their number.
const MAX_NAMED: usize = 20;

params! {
    pub struct MoveNote {
        /// The note's path in the vault, such as `Folder/Note.md`.
        path: String,
        /// Its new path (`Folder/New name.md`), or a folder followed by `/` (`Archive/`).
        to: String,
        /// Say what it would do, and do nothing.
        preview: Option<bool>,
    }
}

params! {
    pub struct DeleteNote {
        /// The note's path in the vault, such as `Folder/Note.md`.
        path: String,
        /// Say what it would do, and do nothing.
        preview: Option<bool>,
    }
}

crate::choice! {
    /// Where a note deleted went.
    pub enum Trash {
        /// the vault's .trash folder
        Vault = "vault",
        /// the system's trash
        System = "system",
        /// nowhere: deleted for good
        None = "none",
    }
}

params! {
    pub struct RestoreNote {
        /// Where the note was, as `note.delete` answered.
        path: String,
        /// The trash it is in, as `note.delete` answered.
        trash: Trash,
        /// Its name there, as `note.delete` answered.
        name: String,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("note.move", "Move a Note", "File", move_note)
            .icon("folder-move")
            .note("moves or renames it, never over another; its folders are made, and the links to it follow, but in AGENTS.md, which only the person writes (`linksKept`); `links` counts them, and `notes` those they are in (a link that names the note alone may need no change); `preview` tells all this without moving anything")
            .example(r#"{"path": "Projects/Plan.md", "to": "Archive/Plan.md"}"#)
            .when(has_vault)
            .not_in_palette()
            .files(),
        CommandSpec::new("note.delete", "Delete a Note", "File", delete_note)
            .icon("trash")
            .note("to where Settings › Files and links › Deleted files says; its text is kept in File Recovery first and its attachments stay. `trash` and `name` are for `note.restore`; `linkedFrom` are the notes whose links lead nowhere without it")
            .example(r#"{"path": "Projects/Plan.md"}"#)
            .when(has_vault)
            .not_in_palette()
            .files(),
        CommandSpec::new("note.restore", "Put Back a Deleted Note", "File", restore_note)
            .icon("undo")
            .note("where it was, never over another note")
            .example(r#"{"path": "Projects/Plan.md", "trash": "vault", "name": "Plan.md"}"#)
            .when(has_vault)
            .not_in_palette()
            .files(),
    ]
}

/// What moving a note would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovePlan {
    /// The note.
    pub from: VaultPath,
    /// Where it would go.
    pub to: VaultPath,
    /// The links to it that would follow.
    pub links: usize,
    /// The notes they are in.
    pub notes: usize,
    /// The notes that link to it and would stay as they are: only the person writes them.
    pub kept: Vec<VaultPath>,
}

/// What deleting a note would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletePlan {
    /// The note.
    pub note: VaultPath,
    /// Where it would go.
    pub trash: Trash,
    /// The other notes that link to it: their links would lead nowhere.
    pub linked_from: Vec<VaultPath>,
}

impl MovePlan {
    /// As `note.move` answers it.
    pub fn json(&self) -> Value {
        json!({"path": self.from.as_str(), "to": self.to.as_str(), "links": self.links, "notes": self.notes,
            "linksKept": named(&self.kept)})
    }
}

impl DeletePlan {
    /// As `note.delete` answers it.
    pub fn json(&self) -> Value {
        json!({"path": self.note.as_str(), "trash": self.trash.as_str(),
            "linkedFrom": named(&self.linked_from), "linkedFromCount": self.linked_from.len()})
    }
}

fn named(notes: &[VaultPath]) -> Vec<&str> {
    notes.iter().take(MAX_NAMED).map(VaultPath::as_str).collect()
}

/// What `note.move` would do, or why it can't: nothing is changed.
pub fn plan_move(s: &Session, path: &str, to: &str) -> Result<MovePlan, CmdError> {
    let from = on_disk(s, path)?;
    let to = destination(s, &from, to)?;
    if to == from {
        return Err(CmdError::Params(format!("`{}` is already there", from.as_str())));
    }
    if hidden(&to) {
        return Err(CmdError::Params(format!("`{}` is in a hidden folder: a note can't go there", to.as_str())));
    }
    if s.graph.contains(&to) || io::exists(&s.access, &file_of(s, &to)?) {
        return Err(CmdError::Params(format!("`{}` is taken: a note is never moved over another", to.as_str())));
    }
    let linked = |n: &VaultPath| {
        let leads = |l: &&pyrite_model::WikiLink| s.graph.resolve(&l.target) == Some(&from);
        s.graph.outgoing_links(n).iter().filter(leads).count()
    };
    let (kept, follow): (Vec<_>, Vec<_>) =
        s.graph.backlinks(&from).into_iter().partition(|n| is_the_persons(n.as_str()));
    let links = follow.iter().map(linked).fold(0usize, usize::saturating_add);
    Ok(MovePlan { from, to, links, notes: follow.len(), kept })
}

/// What `note.delete` would do, or why it can't: nothing is changed.
pub fn plan_delete(s: &Session, path: &str) -> Result<DeletePlan, CmdError> {
    let note = on_disk(s, path)?;
    let trash = match bin(s, &file_of(s, &note)?, false)? {
        Some(Bin::Folder(_)) => Trash::Vault,
        Some(Bin::System(_)) => Trash::System,
        Some(Bin::Gone) | None => Trash::None,
    };
    let linked_from = s.graph.backlinks(&note).into_iter().filter(|n| *n != note).collect();
    Ok(DeletePlan { note, trash, linked_from })
}

/// The path `to` means for the note `from`: a new path, or a folder that takes it under its name.
fn destination(s: &Session, from: &VaultPath, to: &str) -> Result<VaultPath, CmdError> {
    let to = to.trim();
    if to.is_empty() {
        return Err(CmdError::Params("`to` is empty: give the note's new path".into()));
    }
    let folder = to.trim_matches('/');
    if to.ends_with('/') || VaultPath::new(folder).is_ok_and(|f| is_folder(s, &f)) {
        let path = if folder.is_empty() { from.file_name().into() } else { format!("{folder}/{}", from.file_name()) };
        return Ok(VaultPath::new(&path)?);
    }
    let named = if to.to_lowercase().ends_with(".md") { to.to_string() } else { format!("{to}.md") };
    let path = VaultPath::new(&named)?;
    match pyrite_model::forbidden_name_char(path.file_name()) {
        Some(c) => Err(CmdError::Params(format!("a name can't contain {c:?} (nor any of / \\ : * ? \" < > |)"))),
        None => Ok(path),
    }
}

fn is_folder(s: &Session, path: &VaultPath) -> bool {
    file_of(s, path).is_ok_and(|f| io::is_folder(&s.access, &f))
}

fn hidden(path: &VaultPath) -> bool {
    path.as_str().split('/').any(|p| p.starts_with('.'))
}

/// The note `path` names, still there: another program may have taken it since the index was read.
fn on_disk(s: &Session, path: &str) -> Result<VaultPath, CmdError> {
    let note = note(s, path)?;
    if io::exists(&s.access, &file_of(s, &note)?) {
        return Ok(note);
    }
    Err(CmdError::Params(format!("`{}` isn't there any more: another program moved or deleted it", note.as_str())))
}

fn file_of(s: &Session, path: &VaultPath) -> Result<PathBuf, CmdError> {
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    Ok(root.join(path.as_str()))
}

fn move_note(s: &mut Session, v: MoveNote) -> CmdResult {
    let plan = plan_move(s, &v.path, &v.to)?;
    if v.preview == Some(true) {
        return Ok(plan.json());
    }
    let (from, to) = (file_of(s, &plan.from)?, file_of(s, &plan.to)?);
    if let Some(dir) = to.parent() {
        io::ensure_folder(&s.access, dir)?;
    }
    let mut relink = crate::relink::before(s, &from);
    let kept = relink.as_mut().map(|b| b.leave_out(|n| is_the_persons(n.as_str()))).unwrap_or_default();
    let done = relocate(s, &from, &to, relink.map(|b| (b, true)))?;
    let failed = done.get("linksUpdated").and_then(|u| u.get("failed")).cloned().unwrap_or_else(|| json!([]));
    let mut answer = MovePlan { kept, ..plan }.json();
    if let Some(o) = answer.as_object_mut() {
        o.insert("failed".into(), failed);
    }
    Ok(answer)
}

fn delete_note(s: &mut Session, v: DeleteNote) -> CmdResult {
    let plan = plan_delete(s, &v.path)?;
    if v.preview == Some(true) {
        return Ok(plan.json());
    }
    let file = file_of(s, &plan.note)?;
    // What is typed and not saved goes to the trash with the rest.
    if in_active_tab(s, &plan.note) {
        crate::cmd::workspace::leave(s)?;
    }
    if let Ok(text) = text_of(s, &plan.note) {
        crate::recovery::take(s, &file, &text, true);
    }
    let done = delete_one(s, &file, false)?;
    let trashed = done.get("trash").and_then(Value::as_str).map(PathBuf::from);
    let name = trashed.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    let mut answer = plan.json();
    if let Some(o) = answer.as_object_mut() {
        o.insert("name".into(), json!(name));
    }
    Ok(answer)
}

fn restore_note(s: &mut Session, v: RestoreNote) -> CmdResult {
    let path = VaultPath::new(v.path.trim())?;
    if hidden(&path) || !path.is_markdown() {
        return Err(CmdError::Params(format!("`{}` isn't a note of the vault", path.as_str())));
    }
    let one_name = !v.name.is_empty() && !v.name.contains(['/', '\\']) && v.name != "." && v.name != "..";
    if !one_name || !v.name.ends_with(".md") {
        return Err(CmdError::Params("`name` is a note's name in the trash".into()));
    }
    let file = file_of(s, &path)?;
    if io::exists(&s.access, &file) {
        return Err(CmdError::Failed(format!("`{}` is taken: nothing is put back over it", path.as_str())));
    }
    let gone = || CmdError::Failed(format!("`{}` isn't in the trash any more", v.name));
    // The vault's trash, by a path of the vault that is there: the note's folder may be gone.
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    match (v.trash, bin(s, &root.join(".trash"), false)?) {
        (Trash::Vault, Some(Bin::Folder(trash))) => {
            let trashed = trash.join(&v.name);
            if !io::exists(&s.access, &trashed) {
                return Err(gone());
            }
            if let Some(dir) = file.parent() {
                io::ensure_folder(&s.access, dir)?;
            }
            io::move_path(&s.access, &trashed, &file)?;
        }
        (Trash::System, Some(Bin::System(trash))) => system_trash::take_back(&s.access, &trash, &v.name, &file)?,
        _ => return Err(gone()),
    }
    crate::vault::added(s, &file);
    Ok(json!({"restored": path.as_str()}))
}
