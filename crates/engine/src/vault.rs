//! The open vault's index: every note's links and tags in [`LinkGraph`], kept current as
//! notes are saved, renamed, moved and deleted. Files are read through [`crate::io`].

use std::path::Path;

use pyrite_extend::Event;
use pyrite_formats::Format;
use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::graph::LinkGraph;
use crate::{Session, io};

/// Most notes indexed in one vault (the rest are listed but not indexed).
pub const MAX_NOTES: usize = 100_000;

/// The vault path of a file, if it is a note inside the open vault.
pub fn note_path(s: &Session, p: &Path) -> Option<VaultPath> {
    let root = s.vault_root.as_ref()?;
    let rel = io::vault_relative(root, p)?;
    VaultPath::new(&rel).ok().filter(VaultPath::is_markdown)
}

/// Read every note of the vault and index it (on `vault.open`). A note that can't be read is
/// still a note: the explorer lists it, so the Quick Switcher and the links find it by name.
pub fn reindex(s: &mut Session) -> Value {
    let Some(root) = s.vault_root.clone() else { return json!({"notes": 0}) };
    let (tree, scanned) = io::scan_vault_stamped(&s.access, &root).ok().unzip();
    let scanned = scanned.unwrap_or_default();
    let notes: Vec<VaultPath> = tree.iter().flat_map(|t| t.notes().cloned()).collect();
    let notes: Vec<&VaultPath> = notes.iter().filter(|n| n.is_markdown()).take(MAX_NOTES).collect();
    // Every note known first: indexing is then linear in the vault's links.
    let mut graph = LinkGraph::with_notes(notes.iter().copied());
    // Reading the files and their text is shared out between the cores; indexing what was
    // read is done in the vault's order (the same index on one core and on sixteen).
    let access = &s.access;
    let read = crate::parallel::map(&notes, &|note: &&VaultPath| {
        let file = root.join(note.as_str());
        let stamp = scanned.get(*note).copied();
        let text = io::read_text(access, &file, pyrite_model::MAX_DOC_BYTES).ok();
        (stamp, text.map(|t| crate::graph::read_note(&t)))
    });
    let mut skipped = 0usize;
    let mut stamps = std::collections::HashMap::new();
    for (note, (stamp, read)) in notes.into_iter().zip(read) {
        if let Some(st) = stamp.filter(|_| read.is_some()) {
            stamps.insert(note.clone(), st);
        }
        if read.is_none() {
            skipped = skipped.saturating_add(1);
        }
        graph.index_read(note, read.unwrap_or_else(|| crate::graph::read_note("")));
    }
    let indexed = graph.notes().count();
    graph.succeed(&s.graph);
    s.graph = graph;
    crate::disk::set_indexed(s, stamps);
    json!({"notes": indexed, "skipped": skipped})
}

/// The note at `p` was saved with the session's document: index its text.
pub fn saved(s: &mut Session, p: &Path) {
    let Some(note) = note_path(s, p) else { return };
    let text = pyrite_formats::write(Format::Markdown, &s.tab.doc).map(|b| String::from_utf8_lossy(&b).into_owned());
    if let Ok(text) = text {
        s.graph.index_note(&note, &text);
        crate::disk::indexed(s, &note, p);
    }
}

/// The note at `p` is gone (deleted, or moved out of the vault).
pub fn removed(s: &mut Session, p: &Path) {
    if let Some(note) = note_path(s, p) {
        s.graph.remove_note(&note);
        crate::disk::unindexed(s, &note);
        s.happened(Event::NoteDeleted { note: note.to_string() });
    }
}

/// A note moved from `from` (already gone) to `to`: index it at its new place. A folder that
/// moved takes its notes along: the vault is indexed again.
pub fn moved(s: &mut Session, from: &Path, to: &Path) {
    if let Some(root) = s.vault_root.clone()
        && let (Some(a), Some(b)) = (io::vault_relative(&root, from), io::vault_relative(&root, to))
    {
        crate::bookmarks::moved(s, &a, &b);
        s.happened(Event::NoteRenamed { from: a, to: b });
    }
    if io::is_folder(&s.access, to) {
        reindex(s);
        return;
    }
    let old = s.vault_root.as_ref().and_then(|root| {
        // `from` no longer exists: its folder still does.
        let rel = io::vault_relative(root, from)?;
        VaultPath::new(&rel).ok()
    });
    if let Some(old) = old {
        s.graph.remove_note(&old);
        crate::disk::unindexed(s, &old);
    }
    added(s, to);
}

/// A file has come to `p` (copied, moved, back from the trash): index it if it is a note.
pub fn added(s: &mut Session, p: &Path) {
    if let Some(note) = note_path(s, p)
        && let Ok(text) = io::read_text(&s.access, p, pyrite_model::MAX_DOC_BYTES)
    {
        s.graph.index_note(&note, &text);
        crate::disk::indexed(s, &note, p);
    }
}
