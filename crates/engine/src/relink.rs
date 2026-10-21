//! Renaming or moving a note (or a folder of notes) rewrites the wikilinks to it in the other
//! notes, like Obsidian's "Automatically update internal links". Only the link's target, as
//! written, changes: its `#heading`, `|alias`, the `!` of an embed and every other byte of the
//! note stay as they were.
//!
//! The new target is the shortest that resolves to the note (its name, else its path), or its
//! path when the old link spelled a path. Notes open in a tab are reloaded from their file.

use std::collections::BTreeMap;
use std::path::Path;

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::{Session, io};

/// What a move will rewrite, found before the files move (the index still knows the old
/// paths).
pub struct Before {
    /// The moved note's (or folder's) vault path.
    from: String,
    /// Each note that links to a moved note: its links' targets, with the moved note each one
    /// names.
    sources: BTreeMap<VaultPath, Vec<(String, VaultPath)>>,
}

/// Note what moving `from` will rewrite. `None`: nothing links to it (or no vault).
pub fn before(s: &mut Session, from: &Path) -> Option<Before> {
    let root = s.vault_root.clone()?;
    let rel = io::vault_relative(&root, from)?;
    let inside =
        |n: &VaultPath| n.as_str() == rel || n.as_str().strip_prefix(rel.as_str()).is_some_and(|r| r.starts_with('/'));
    let mut sources: BTreeMap<VaultPath, Vec<(String, VaultPath)>> = BTreeMap::new();
    for (source, links) in &s.graph.outgoing {
        for link in links {
            if let Some(target) = s.graph.resolve(&link.target).filter(|t| inside(t)) {
                sources.entry(source.clone()).or_default().push((link.target.clone(), target.clone()));
            }
        }
    }
    if sources.is_empty() {
        return None;
    }
    // The files are rewritten on disk: the open note's unsaved changes go there first.
    let _ = crate::cmd::workspace::leave(s);
    Some(Before { from: rel, sources })
}

/// Where a note is after `from` moved to `to` (vault paths).
fn moved(n: &VaultPath, from: &str, to: &str) -> VaultPath {
    if n.as_str() == from {
        return VaultPath::new(to).unwrap_or_else(|_| n.clone());
    }
    match n.as_str().strip_prefix(from).filter(|r| r.starts_with('/')) {
        Some(rest) => VaultPath::new(&format!("{to}{rest}")).unwrap_or_else(|_| n.clone()),
        None => n.clone(),
    }
}

/// The target a link to `note` is written with now.
fn target_for(s: &Session, note: &VaultPath, as_path: bool) -> String {
    let path = note.as_str().strip_suffix(".md").unwrap_or(note.as_str()).to_string();
    if !as_path && s.graph.resolve(note.note_name()) == Some(note) { note.note_name().to_string() } else { path }
}

/// `text` with the targets of `links` rewritten; `None` if nothing changed.
pub fn rewrite(text: &str, new_target: impl Fn(&str) -> Option<String>) -> (Option<String>, usize) {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    let mut count = 0usize;
    for (range, _) in pyrite_formats::wikilink_spans(text) {
        let Some(old) = text.get(range.clone()) else { continue };
        let Some(new) = new_target(old).filter(|n| n != old) else { continue };
        let Some(before) = text.get(at..range.start) else { continue };
        out.push_str(before);
        out.push_str(&new);
        at = range.end;
        count = count.saturating_add(1);
    }
    if count == 0 {
        return (None, 0);
    }
    out.push_str(text.get(at..).unwrap_or(""));
    (Some(out), count)
}

/// Rewrite the links once `from` moved to `to` (the index already knows the new paths).
pub fn after(s: &mut Session, b: Before, to: &Path) -> Value {
    let Some(root) = s.vault_root.clone() else { return json!({"notes": 0, "links": 0}) };
    let Some(to_rel) = io::vault_relative(&root, to) else { return json!({"notes": 0, "links": 0}) };
    let (mut notes, mut links) = (0usize, 0usize);
    let mut failed: Vec<String> = Vec::new();
    for (source, targets) in b.sources {
        let source = moved(&source, &b.from, &to_rel);
        let map: BTreeMap<String, String> = targets
            .into_iter()
            .map(|(written, old)| {
                let new = moved(&old, &b.from, &to_rel);
                let t = target_for(s, &new, written.contains('/'));
                (written, t)
            })
            .collect();
        let file = root.join(source.as_str());
        let result = io::read_text(&s.access, &file, pyrite_model::MAX_DOC_BYTES).and_then(|text| {
            let (new, n) = rewrite(&text, |old| map.get(old).cloned());
            match new {
                Some(new) => io::write_text(&s.access, &file, &new).map(|_| Some((new, n))),
                None => Ok(None),
            }
        });
        match result {
            Ok(Some((text, n))) => {
                notes = notes.saturating_add(1);
                links = links.saturating_add(n);
                s.graph.index_note(&source, &text);
                crate::disk::indexed(s, &source, &file);
                reload(s, &file);
            }
            Ok(None) => {}
            Err(e) => failed.push(format!("{}: {e}", source.as_str())),
        }
    }
    json!({"notes": notes, "links": links, "failed": failed})
}

/// A note whose file was rewritten shows its new text, in whichever tab has it.
fn reload(s: &mut Session, file: &Path) {
    let Ok((doc, resolved)) = io::open_path(&s.access, file) else { return };
    if s.tab.path.as_deref() == Some(resolved.as_path()) {
        s.tab.doc = doc;
        s.clamp_selection();
    } else {
        s.reload_parked(&resolved, doc);
    }
    crate::disk::seen(s, &resolved);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_target_changes() {
        let text = "a [[Old]] b ![[ Old |alias]] [[Old#Sec]] [[Other]] [[old]]\r\n";
        let (new, n) = rewrite(text, |t| (t == "Old").then(|| "dir/New".to_string()));
        assert_eq!(new.as_deref(), Some("a [[dir/New]] b ![[ dir/New |alias]] [[dir/New#Sec]] [[Other]] [[old]]\r\n"));
        assert_eq!(n, 3);
        assert_eq!(rewrite(text, |_| None), (None, 0));
    }
}
