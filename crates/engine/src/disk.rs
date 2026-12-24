//! Files changed outside Pyrite (a `git pull`, a sync tool, another editor). Pyrite remembers
//! each file's [`FileStamp`] when it reads or writes it:
//!
//! - a save over a file whose stamp changed is refused ([`CmdError::Conflict`]), and
//!   `file.resolveConflict` says which version to keep (mine, the disk's, or both);
//! - `vault.refresh` (the window runs it when it gets the focus back) reloads the open notes
//!   that changed and have no unsaved edits, flags a conflict for one that has, and indexes again
//!   the notes created, changed or deleted outside.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use pyrite_model::VaultPath;
use serde_json::json;

use crate::io::{self, FileStamp};
use crate::{CmdError, CmdResult, Session};

/// What Pyrite last saw of the files it has open and of the vault's notes.
#[derive(Clone, Debug, Default)]
pub struct Disk {
    /// Open notes (any tab), by file.
    open: HashMap<PathBuf, FileStamp>,
    /// The vault's notes as indexed.
    notes: HashMap<VaultPath, FileStamp>,
    /// The active note changed on disk while it had unsaved edits: the window asks which
    /// version to keep (`file.resolveConflict`).
    pub conflict: Option<PathBuf>,
}

impl Disk {
    /// What the file of `note` was when the index read it.
    pub(crate) fn stamp_of(&self, note: &VaultPath) -> Option<FileStamp> {
        self.notes.get(note).copied()
    }

    /// The vault's notes, with when each was last written (Unix time), as the index saw them.
    pub(crate) fn notes_written(&self) -> impl Iterator<Item = (&VaultPath, i64)> {
        self.notes.iter().filter_map(|(note, stamp)| {
            let since = stamp.modified?.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some((note, i64::try_from(since.as_secs()).ok()?))
        })
    }
}

/// Pyrite just read or wrote `path` for a tab: remember its stamp.
pub(crate) fn seen(s: &mut Session, path: &Path) {
    match io::stamp(&s.access, path) {
        Some(st) => s.disk.open.insert(path.to_path_buf(), st),
        None => s.disk.open.remove(path),
    };
    if s.disk.conflict.as_deref() == Some(path) {
        s.disk.conflict = None;
    }
}

/// The index read or wrote the note `note` (file `path`).
pub(crate) fn indexed(s: &mut Session, note: &VaultPath, path: &Path) {
    match io::stamp(&s.access, path) {
        Some(st) => s.disk.notes.insert(note.clone(), st),
        None => s.disk.notes.remove(note),
    };
    s.happened(pyrite_extend::Event::NoteSaved { note: note.to_string() });
}

/// The note left the index.
pub(crate) fn unindexed(s: &mut Session, note: &VaultPath) {
    s.disk.notes.remove(note);
}

/// Index stamps taken while indexing a whole vault.
pub(crate) fn set_indexed(s: &mut Session, notes: HashMap<VaultPath, FileStamp>) {
    s.disk.notes = notes;
}

/// Whether `path` changed on disk since Pyrite read or wrote it for a tab. A file Pyrite never
/// read, or one that is gone, has no change to lose.
fn changed(s: &Session, path: &Path) -> bool {
    match (s.disk.open.get(path), io::stamp(&s.access, path)) {
        (Some(known), Some(now)) => *known != now,
        _ => false,
    }
}

/// Refuse to write over a change made outside Pyrite (the active note is then in conflict).
pub(crate) fn check_write(s: &mut Session, path: &Path) -> Result<(), CmdError> {
    if !changed(s, path) {
        return Ok(());
    }
    if s.tab.path.as_deref() == Some(path) {
        s.disk.conflict = Some(path.to_path_buf());
    }
    Err(CmdError::Conflict(format!(
        "{} was changed by another program since Pyrite opened it; run file.resolveConflict with \"keep\": \"mine\", \"disk\" or \"both\"",
        path.display()
    )))
}

/// Load the active note's file again (its text replaces the document: no undo step).
fn reload_active(s: &mut Session, path: &Path) -> Result<(), CmdError> {
    let (doc, resolved) = io::open_path(&s.access, path)?;
    s.tab.doc = doc;
    s.clamp_selection();
    s.tab.dirty = false;
    s.loaded = true;
    seen(s, &resolved);
    Ok(())
}

/// `file.resolveConflict`: keep `mine` (written over the disk's), the `disk`'s (the edits are
/// dropped), or `both` (mine goes to a new note next to it, the disk's is loaded).
pub fn resolve(s: &mut Session, keep: &str) -> CmdResult {
    let path = s.tab.path.clone().ok_or_else(|| CmdError::Disabled("the note has no file".into()))?;
    match keep {
        "mine" => {
            // The other program's version is kept as a snapshot.
            if let Ok(theirs) = io::read_text(&s.access, &path, pyrite_model::MAX_DOC_BYTES) {
                crate::recovery::take(s, &path, &theirs, true);
            }
            s.disk.open.remove(&path);
            let r = s.run("file.save", &json!({}))?;
            Ok(json!({"kept": "mine", "path": r.get("path")}))
        }
        "disk" => {
            // The dropped edits are kept as a snapshot.
            if let Some(mine) = crate::recovery::text_of(&s.tab.doc) {
                crate::recovery::take(s, &path, &mine, true);
            }
            reload_active(s, &path)?;
            Ok(json!({"kept": "disk", "path": path}))
        }
        "both" => {
            let copy = save_copy(s, &path)?;
            reload_active(s, &path)?;
            Ok(json!({"kept": "both", "path": path, "copy": copy}))
        }
        other => Err(CmdError::Params(format!("`keep` is \"mine\", \"disk\" or \"both\", not {other:?}"))),
    }
}

/// Save the active note's text next to `path` as `<name> (conflict <date time>).md`.
fn save_copy(s: &mut Session, path: &Path) -> Result<PathBuf, CmdError> {
    let dir = path.parent().ok_or_else(|| CmdError::Failed(format!("no folder: {}", path.display())))?;
    let stem = path.file_stem().and_then(|n| n.to_str()).unwrap_or("Untitled");
    let ext = path.extension().and_then(|n| n.to_str()).unwrap_or("md");
    let when = crate::clock::format("YYYY-MM-DD HHmm", &crate::clock::now());
    let copy = io::free_name(dir, &format!("{stem} (conflict {when})"), ext);
    let (_, written) = io::save_path(&s.access, &copy, &s.tab.doc)?;
    if let Some(note) = crate::vault::note_path(s, &written) {
        let text = pyrite_formats::write(pyrite_formats::Format::Markdown, &s.tab.doc)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        s.graph.index_note(&note, &text);
        indexed(s, &note, &written);
    }
    s.files_version = s.files_version.wrapping_add(1);
    Ok(written)
}

/// `vault.refresh`: catch up with what other programs did to the open notes and the vault.
pub fn refresh(s: &mut Session) -> CmdResult {
    let mut reloaded: Vec<PathBuf> = Vec::new();
    // The active note.
    if let Some(path) = s.tab.path.clone()
        && s.tab.canvas.is_none()
        && changed(s, &path)
    {
        if s.tab.dirty {
            s.disk.conflict = Some(path);
        } else if reload_active(s, &path).is_ok() {
            reloaded.push(path);
        }
    }
    // The other tabs: a parked note with a file is never dirty, so it simply reloads.
    for path in s.parked_files() {
        if changed(s, &path)
            && let Ok((doc, resolved)) = io::open_path(&s.access, &path)
        {
            s.reload_parked(&resolved, doc);
            seen(s, &resolved);
            reloaded.push(resolved);
        }
    }
    let index = reindex_changed(s);
    if index.changed() {
        s.files_version = s.files_version.wrapping_add(1);
    }
    Ok(json!({
        "reloaded": reloaded,
        "conflict": s.disk.conflict,
        "indexed": {"added": index.added, "changed": index.changed, "removed": index.removed},
    }))
}

#[derive(Default)]
struct IndexChanges {
    added: usize,
    changed: usize,
    removed: usize,
}

impl IndexChanges {
    fn changed(&self) -> bool {
        self.added > 0 || self.changed > 0 || self.removed > 0
    }
}

/// Index again the notes whose stamp changed, add the new ones, drop the deleted ones.
fn reindex_changed(s: &mut Session) -> IndexChanges {
    let mut out = IndexChanges::default();
    let Some(root) = s.vault_root.clone() else { return out };
    let Ok((tree, stamps)) = io::scan_vault_stamped(&s.access, &root) else { return out };
    let notes: Vec<VaultPath> =
        tree.notes().filter(|n| n.is_markdown()).take(crate::vault::MAX_NOTES).cloned().collect();
    // The changed notes read on every core (a refresh runs each time the window gets the
    // focus back); their stamps came with the folders' listing.
    let access = &s.access;
    let known = &s.disk.notes;
    let read = crate::parallel::map(&notes, &|note: &VaultPath| {
        let now = stamps.get(note).copied();
        if now.is_none() || now == known.get(note).copied() {
            return None;
        }
        let file = root.join(note.as_str());
        // A note that can't be read is still listed by the explorer: it is known by its name.
        // What it holds is read once it can be (its stamp isn't recorded until then).
        Some((now, io::read_text(access, &file, pyrite_model::MAX_DOC_BYTES).ok().map(|t| crate::graph::read_note(&t))))
    });
    for (note, read) in notes.iter().zip(read) {
        let Some((now, read)) = read else { continue };
        let is_known = s.graph.contains(note);
        match read {
            Some(read) => {
                s.graph.index_read(note, read);
                if let Some(st) = now {
                    s.disk.notes.insert(note.clone(), st);
                }
            }
            // Known: it keeps the links it had. New: its name, no links yet.
            None if is_known => continue,
            None => s.graph.index_read(note, crate::graph::read_note("")),
        }
        if is_known {
            out.changed = out.changed.saturating_add(1);
        } else {
            out.added = out.added.saturating_add(1);
        }
    }
    let present: HashSet<&VaultPath> = notes.iter().collect();
    let gone: Vec<VaultPath> = s.graph.notes().filter(|n| !present.contains(*n)).cloned().collect();
    for note in gone {
        s.graph.remove_note(&note);
        s.disk.notes.remove(&note);
        out.removed = out.removed.saturating_add(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;
    use crate::model::Document;

    fn vault(name: &str) -> (std::path::PathBuf, Session) {
        let dir = std::env::temp_dir().join(format!("pyrite-disk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("A.md"), "first\n").unwrap();
        std::fs::write(dir.join("B.md"), "[[A]]\n").unwrap();
        let mut s = Session::new(Document::new());
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        (dir, s)
    }

    /// Make sure the next write gets another modification time, even on coarse clocks.
    fn outside_write(path: &std::path::Path, text: &str) {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(path, text).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(later).unwrap();
    }

    /// Owner's bug « A note changed outside Pyrite is overwritten without warning »: a save never
    /// writes over a change made outside; each way out keeps what it says.
    #[test]
    fn a_save_never_overwrites_an_outside_change() {
        let (dir, mut s) = vault("conflict");
        let a = dir.join("A.md");
        s.run("text.insert", &json!({"text": "mine "})).unwrap();
        outside_write(&a, "theirs\n");
        let e = s.run("file.save", &json!({})).unwrap_err();
        assert!(matches!(e, crate::CmdError::Conflict(_)), "{e}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "theirs\n");
        assert!(s.tab.dirty);
        assert!(s.disk.conflict.is_some());

        // Both: mine goes to a copy, the disk's is shown.
        let r = s.run("file.resolveConflict", &json!({"keep": "both"})).unwrap();
        let copy = std::path::PathBuf::from(r["copy"].as_str().unwrap());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "mine first\n");
        assert_eq!(s.tab.doc.plain_text(), "theirs");
        assert!(!s.tab.dirty && s.disk.conflict.is_none());

        // Mine: written over the disk's.
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "again "})).unwrap();
        outside_write(&a, "theirs 2\n");
        assert!(s.run("file.save", &json!({})).is_err());
        s.run("file.resolveConflict", &json!({"keep": "mine"})).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "again theirs\n");

        // Disk: the edits go.
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "lost "})).unwrap();
        outside_write(&a, "theirs 3\n");
        assert!(s.run("file.save", &json!({})).is_err());
        s.run("file.resolveConflict", &json!({"keep": "disk"})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), "theirs 3");
        assert!(!s.tab.dirty);
        // Saving after it is fine again.
        s.run("text.insert", &json!({"text": "ok "})).unwrap();
        s.run("file.save", &json!({})).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `vault.refresh` reloads clean open notes (any tab), flags a dirty one, and indexes the
    /// vault's outside changes again.
    #[test]
    fn refresh_follows_outside_changes() {
        let (dir, mut s) = vault("refresh");
        s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
        outside_write(&dir.join("A.md"), "changed [[C]]\n");
        outside_write(&dir.join("C.md"), "new note #fresh\n");
        std::fs::remove_file(dir.join("B.md")).unwrap();
        let r = s.run("vault.refresh", &json!({})).unwrap();
        assert_eq!(r["indexed"], json!({"added": 1, "changed": 1, "removed": 1}), "{r}");
        assert_eq!(r["reloaded"].as_array().map(Vec::len), Some(1), "{r}");
        let back = s.run("link.showBacklinks", &json!({"path": "C.md"})).unwrap();
        assert_eq!(back["backlinks"], json!(["A.md"]));
        s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
        assert_eq!(s.tab.doc.plain_text(), "changed [[C]]");
        assert!(!s.tab.dirty && !s.can_undo());

        // An edited note is not reloaded: it is in conflict.
        s.run("text.insert", &json!({"text": "mine "})).unwrap();
        outside_write(&dir.join("A.md"), "theirs\n");
        let r = s.run("vault.refresh", &json!({})).unwrap();
        assert!(r["conflict"].is_string(), "{r}");
        assert!(s.tab.doc.plain_text().starts_with("mine "));
        assert!(s.tab.dirty);
        // Nothing changed since: a second refresh finds nothing to index.
        let r = s.run("vault.refresh", &json!({})).unwrap();
        assert_eq!(r["indexed"], json!({"added": 0, "changed": 0, "removed": 0}), "{r}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The names the Quick Switcher lists for `query`.
    fn switcher_finds(s: &mut Session, query: &str) -> Vec<String> {
        let r = s.run("nav.quickSwitcher", &json!({"query": query})).unwrap();
        r["notes"]
            .as_array()
            .map_or_else(Vec::new, |notes| notes.iter().filter_map(|n| n.as_str().map(str::to_string)).collect())
    }

    /// Owner's bug (found on the phone, 2026-12-15): a note another program adds while Pyrite is
    /// in front is missing from the Quick Switcher, which opens with the index as it was. Opening
    /// it catches the index up with the vault, as the explorer already lists the vault.
    #[test]
    fn the_switcher_finds_a_note_added_outside_when_opened() {
        let (dir, mut s) = vault("opened");
        std::fs::write(dir.join("Long.md"), "added outside\n").unwrap();
        let opened = s.run("nav.quickSwitcher", &json!({})).unwrap();
        assert!(opened["notes"].as_array().unwrap().iter().any(|n| n == "Long.md"), "{opened}");
        assert_eq!(switcher_finds(&mut s, "Long"), ["Long.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A note whose text can't be read (another app's file, say) is still a note of the vault: the
    /// explorer lists it, so the Quick Switcher and the links find it by its name. Its content is
    /// read once it can be.
    #[cfg(unix)]
    #[test]
    fn a_note_that_cannot_be_read_is_found_by_name() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, mut s) = vault("unreadable");
        let long = dir.join("Long.md");
        std::fs::write(&long, "# secret\n[[A]]\n").unwrap();
        std::fs::set_permissions(&long, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&long).is_ok() {
            // Run as root: nothing is refused.
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        // Found by a refresh (a note added while Pyrite was open)...
        s.run("vault.refresh", &json!({})).unwrap();
        assert_eq!(switcher_finds(&mut s, "Long"), ["Long.md"]);
        // ...and by a full index (opening the vault).
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        assert_eq!(switcher_finds(&mut s, "Long"), ["Long.md"]);
        assert!(s.graph.contains(&pyrite_model::VaultPath::new("Long.md").unwrap()));
        // Readable again: a refresh reads its links (its stamp wasn't kept while unread).
        std::fs::set_permissions(&long, std::fs::Permissions::from_mode(0o644)).unwrap();
        s.run("vault.refresh", &json!({})).unwrap();
        let long_path = pyrite_model::VaultPath::new("Long.md").unwrap();
        assert!(s.graph.outgoing_links(&long_path).iter().any(|l| l.target == "A"), "its link to A");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
