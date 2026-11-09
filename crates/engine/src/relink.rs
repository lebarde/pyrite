//! Renaming or moving a note (or a folder of notes) rewrites the wikilinks to it in the other
//! notes, like Obsidian's "Automatically update internal links". Only the link's target, as
//! written, changes: its `#heading`, `|alias`, the `!` of an embed and every other byte of the
//! note stay as they were.
//!
//! The new target is the shortest that resolves to the note (its name, else its path), or its
//! path when the old link spelled a path. Notes open in a tab are reloaded from their file.
//!
//! Markdown links `[text](path.md)` are rewritten too, keeping how they were written: relative
//! to the note's folder, from the vault's root, or a bare file name; `.md` kept or not; `<…>`
//! or `%20`. A moved note's own relative links are rewritten so they still lead where they did.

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
    /// Each note with Markdown links to rewrite: each link's path as written, the note it
    /// leads to, and how it was written.
    markdown: BTreeMap<VaultPath, Vec<MdLink>>,
}

/// How a Markdown link spelled its path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// From the note's folder (`../x.md`, `sub/x.md`).
    Relative,
    /// From the vault's root (`dir/x.md`, `/dir/x.md` with `rooted`).
    Absolute { rooted: bool },
    /// The file name alone.
    Name,
}

struct MdLink {
    written: String,
    target: VaultPath,
    spelling: Spelling,
    md_ext: bool,
    angle: bool,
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
    // Markdown links: in the notes that link to a moved note, and in the moved notes themselves
    // (their relative links). Only these few files are read.
    let mut candidates: Vec<VaultPath> = sources.keys().cloned().collect();
    candidates.extend(
        s.graph
            .outgoing
            .iter()
            .filter(|(n, l)| !l.is_empty() && inside(n) && !sources.contains_key(*n))
            .map(|(n, _)| n.clone()),
    );
    if candidates.is_empty() {
        return None;
    }
    // The files are read and rewritten on disk: the open note's unsaved changes go there first.
    let _ = crate::cmd::workspace::leave(s);
    let mut markdown: BTreeMap<VaultPath, Vec<MdLink>> = BTreeMap::new();
    for source in candidates {
        let Ok(text) = io::read_text(&s.access, &root.join(source.as_str()), pyrite_model::MAX_DOC_BYTES) else {
            continue;
        };
        for l in pyrite_formats::markdown_link_spans(&text) {
            let (target, relative) = s.graph.markdown_target(&source, &l.path);
            let Some(target) = s.graph.resolve(&target).cloned() else { continue };
            if !(inside(&target) || (inside(&source) && relative)) {
                continue;
            }
            let spelling = if relative {
                Spelling::Relative
            } else if l.path.contains('/') {
                Spelling::Absolute { rooted: l.path.starts_with('/') }
            } else {
                Spelling::Name
            };
            let written = text.get(l.range.clone()).unwrap_or("").to_string();
            let md_ext = l.path.ends_with(".md");
            markdown.entry(source.clone()).or_default().push(MdLink {
                written,
                target,
                spelling,
                md_ext,
                angle: l.angle,
            });
        }
    }
    if sources.is_empty() && markdown.is_empty() {
        return None;
    }
    Some(Before { from: rel, sources, markdown })
}

/// The path from folder `from` (a vault path, `""` for the root) to `to`.
pub(crate) fn relative(from: &str, to: &str) -> String {
    let from: Vec<&str> = from.split('/').filter(|p| !p.is_empty()).collect();
    let to: Vec<&str> = to.split('/').collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out: Vec<&str> = vec![".."; from.len().saturating_sub(common)];
    out.extend(to.iter().skip(common));
    out.join("/")
}

/// How a Markdown link in `source` now writes its path to `target`.
fn markdown_path(s: &Session, source: &VaultPath, target: &VaultPath, l: &MdLink) -> String {
    let full = target.as_str();
    let mut path = match l.spelling {
        Spelling::Relative => relative(source.as_str().rsplit_once('/').map_or("", |(d, _)| d), full),
        Spelling::Absolute { rooted } => format!("{}{full}", if rooted { "/" } else { "" }),
        Spelling::Name => {
            let file = full.rsplit('/').next().unwrap_or(full);
            if s.graph.resolve(target.note_name()) == Some(target) { file.to_string() } else { full.to_string() }
        }
    };
    if !l.md_ext
        && let Some(p) = path.strip_suffix(".md")
    {
        path = p.to_string();
    }
    if l.angle { path } else { pyrite_formats::percent_encode_path(&path) }
}

/// `text` with its Markdown links' paths rewritten; `None` if nothing changed.
fn rewrite_markdown(text: &str, new_path: impl Fn(&str) -> Option<String>) -> (Option<String>, usize) {
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    let mut count = 0usize;
    for l in pyrite_formats::markdown_link_spans(text) {
        let Some(old) = text.get(l.range.clone()) else { continue };
        let Some(new) = new_path(old).filter(|n| n != old) else { continue };
        let Some(before) = text.get(at..l.range.start) else { continue };
        out.push_str(before);
        out.push_str(&new);
        at = l.range.end;
        count = count.saturating_add(1);
    }
    if count == 0 {
        return (None, 0);
    }
    out.push_str(text.get(at..).unwrap_or(""));
    (Some(out), count)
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
    let Before { from, mut sources, mut markdown } = b;
    let all: std::collections::BTreeSet<VaultPath> = sources.keys().chain(markdown.keys()).cloned().collect();
    for old_source in all {
        let targets = sources.remove(&old_source).unwrap_or_default();
        let md = markdown.remove(&old_source).unwrap_or_default();
        let source = moved(&old_source, &from, &to_rel);
        let map: BTreeMap<String, String> = targets
            .into_iter()
            .map(|(written, old)| {
                let new = moved(&old, &from, &to_rel);
                let t = target_for(s, &new, written.contains('/'));
                (written, t)
            })
            .collect();
        let md_map: BTreeMap<String, String> = md
            .iter()
            .map(|l| (l.written.clone(), markdown_path(s, &source, &moved(&l.target, &from, &to_rel), l)))
            .collect();
        let file = root.join(source.as_str());
        let result = io::read_text(&s.access, &file, pyrite_model::MAX_DOC_BYTES).and_then(|text| {
            let (wiki, n) = rewrite(&text, |old| map.get(&s.graph.wiki_target(&old_source, old)).cloned());
            let wiki_text = wiki.as_deref().unwrap_or(&text);
            let (mdt, m) = rewrite_markdown(wiki_text, |old| md_map.get(old).cloned());
            match mdt.or(wiki) {
                Some(new) => io::write_text(&s.access, &file, &new).map(|_| Some((new, n.saturating_add(m)))),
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
pub(crate) fn reload(s: &mut Session, file: &Path) {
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

    #[test]
    fn relative_paths() {
        assert_eq!(relative("", "a/b.md"), "a/b.md");
        assert_eq!(relative("a", "a/b.md"), "b.md");
        assert_eq!(relative("a/x", "a/b.md"), "../b.md");
        assert_eq!(relative("c/d", "a/b.md"), "../../a/b.md");
        let (new, n) =
            rewrite_markdown("[a](x.md) [b](<x.md>) [c](y.md)", |o| (o == "x.md").then(|| "z/x%20y.md".into()));
        assert_eq!((new.as_deref(), n), (Some("[a](z/x%20y.md) [b](<z/x%20y.md>) [c](y.md)"), 2));
    }
}
