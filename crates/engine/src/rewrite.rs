//! Changing notes across the vault (Replace in Vault, a property deleted everywhere): the note
//! open in the active tab on a copy, the others from their files as they are now. Each note
//! changed leaves its former text in its File Recovery history first.

use pyrite_model::{Document, VaultPath};
use serde_json::{Value, json};

use crate::{CmdError, Session, io};

/// What a change across the vault did.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// The notes changed.
    pub notes: usize,
    /// The changes made, as `change` counts them.
    pub changes: usize,
    /// The notes that couldn't be changed, with why.
    pub failed: Vec<String>,
}

impl Outcome {
    /// The answer's fields: `notes`, `failed`, and the changes under `changes_key`.
    pub fn json(&self, changes_key: &str) -> Value {
        let mut v = json!({"notes": self.notes, "failed": self.failed});
        if let Some(o) = v.as_object_mut() {
            o.insert(changes_key.into(), json!(self.changes));
        }
        v
    }
}

/// Run `change` on each of `notes`; it answers how many changes it made (0: the note stays as
/// it was, untouched on disk).
pub(crate) fn each_note(
    s: &mut Session,
    notes: impl IntoIterator<Item = VaultPath>,
    mut change: impl FnMut(&mut Document) -> Result<usize, CmdError>,
) -> Result<Outcome, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    let mut out = Outcome::default();
    for note in notes {
        let done = if active.as_ref() == Some(&note) {
            in_the_tab(s, &mut change)
        } else {
            in_its_file(s, &root.join(note.as_str()), &note, &mut change)
        };
        match done {
            Ok(0) => {}
            Ok(n) => {
                out.notes = out.notes.saturating_add(1);
                out.changes = out.changes.saturating_add(n);
            }
            Err(e) => out.failed.push(format!("{}: {e}", note.as_str())),
        }
    }
    s.files_version = s.files_version.wrapping_add(1);
    Ok(out)
}

/// The note in the active tab, on a copy: a failure leaves the editor as it was.
fn in_the_tab(
    s: &mut Session,
    change: &mut impl FnMut(&mut Document) -> Result<usize, CmdError>,
) -> Result<usize, CmdError> {
    let mut doc = s.tab.doc.clone();
    let done = change(&mut doc)?;
    if done > 0 {
        if let (Some(file), Some(before)) = (s.tab.path.clone(), crate::recovery::text_of(&s.tab.doc)) {
            crate::recovery::take(s, &file, &before, true);
        }
        s.tab.doc = doc;
        s.tab.dirty = true;
        s.clamp_selection();
    }
    Ok(done)
}

/// A note that isn't in the active tab: from its file, written back, indexed again, and shown
/// anew in whichever tab has it.
fn in_its_file(
    s: &mut Session,
    file: &std::path::Path,
    note: &VaultPath,
    change: &mut impl FnMut(&mut Document) -> Result<usize, CmdError>,
) -> Result<usize, CmdError> {
    let (mut doc, _) = io::open_path(&s.access, file)?;
    let before = crate::recovery::text_of(&doc);
    let done = change(&mut doc)?;
    if done == 0 {
        return Ok(0);
    }
    if let Some(before) = before {
        crate::recovery::take(s, file, &before, true);
    }
    let (_, written) = io::save_path(&s.access, file, &doc)?;
    if let Some(text) = crate::recovery::text_of(&doc) {
        s.graph.index_note(note, &text);
    }
    crate::disk::indexed(s, note, &written);
    crate::relink::reload(s, &written);
    Ok(done)
}
