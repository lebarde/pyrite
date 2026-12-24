//! Renaming a heading, and the links that name it. A link names a heading by its text
//! (`[[Note#Heading]]`), so changing that text by hand leaves the links leading nowhere, and says
//! nothing: that is what this command is for.
//!
//! In the open note, the heading and its links are one undo step. The other notes are rewritten in
//! their files, as when a note is renamed ([`crate::relink`]).

use pyrite_formats::{markdown_link_spans, percent_encode_path, wikilink_spans};
use pyrite_model::{Pos, VaultPath, line};
use serde_json::json;

use crate::cmd::document::{heading_anchor, heading_text};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Longer than this, a heading is not a heading anyone means to type.
const MAX_HEADING_BYTES: usize = 1024;

params! {
    pub struct RenameHeading {
        /// The heading's new text.
        to: String,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.renameHeading", "Rename Heading", "Links › Refactor", rename)
            .note("the caret's heading; links to it in the vault follow, if the setting to update links is on")
            .example(r#"{"to": "New name"}"#)
            .when(on_a_heading),
    ]
}

fn on_a_heading(s: &Session) -> Option<&'static str> {
    let heading = s.tab.doc.block(s.tab.sel.focus.block).is_some_and(|b| b.kind.heading_level().is_some());
    if heading { None } else { Some("the caret is not on a heading") }
}

/// Whether `part`, what a link has after `#`, names the heading `old`. Of nested headings
/// (`#A#B`), the last.
fn names(part: &str, old: &str) -> bool {
    let last = part.rsplit('#').next().unwrap_or(part);
    !last.starts_with('^') && heading_anchor(last).eq_ignore_ascii_case(old)
}

/// A replacement in a text.
struct Change {
    at: std::ops::Range<usize>,
    with: String,
}

/// The `#heading` parts of the wikilinks of `text` to the note that `is_target` recognizes.
fn wikilink_changes(text: &str, is_target: &impl Fn(&str) -> bool, old: &str, new: &str) -> Vec<Change> {
    let mut changes = Vec::new();
    for (range, _) in wikilink_spans(text) {
        let Some(after) = text.get(range.end..) else { continue };
        let written = text.get(range.clone()).unwrap_or("");
        let Some(end) = after.find(['|', ']']) else { continue };
        let part = after.get(..end).unwrap_or("").trim_end();
        let Some(heading) = part.strip_prefix('#') else { continue };
        if is_target(written) && names(heading, old) {
            let start = range.end.saturating_add(part.len()).saturating_sub(last_part_len(heading));
            changes.push(Change { at: start..range.end.saturating_add(part.len()), with: new.to_string() });
        }
    }
    changes
}

fn last_part_len(heading: &str) -> usize {
    heading.rsplit('#').next().map_or(0, str::len)
}

/// The `#heading` of the Markdown links of `text` to that note.
fn markdown_changes(text: &str, is_target: &impl Fn(&str) -> bool, old: &str, new: &str) -> Vec<Change> {
    let mut changes = Vec::new();
    for link in markdown_link_spans(text) {
        if !link.heading.as_deref().is_some_and(|h| names(h, old)) || !is_target(&link.path) {
            continue;
        }
        let Some(after) = text.get(link.range.end..) else { continue };
        let Some(anchor) = after.strip_prefix('#') else { continue };
        let len = anchor.find([')', '>', '\n']).unwrap_or(anchor.len());
        let start = link.range.end.saturating_add(1);
        let with = if link.angle { new.to_string() } else { percent_encode_path(new) };
        changes.push(Change { at: start..start.saturating_add(len), with });
    }
    changes
}

/// `text` with the links to the heading `old` naming `new`; `None` if it has none.
fn rewritten(text: &str, is_target: impl Fn(&str) -> bool, old: &str, new: &str) -> Option<String> {
    let mut changes = wikilink_changes(text, &is_target, old, new);
    changes.extend(markdown_changes(text, &is_target, old, new));
    if changes.is_empty() {
        return None;
    }
    changes.sort_by_key(|c| c.at.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    for c in changes {
        out.push_str(text.get(at..c.at.start)?);
        out.push_str(&c.with);
        at = c.at.end;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}

/// The links in the open note, line by line: part of the rename's undo step.
fn rewrite_open_note(s: &mut Session, note: Option<&VaultPath>, old: &str, new: &str) -> Result<usize, CmdError> {
    let graph = &s.graph;
    let is_target = |t: &str| t.is_empty() || note.is_some_and(|n| names_note(graph, n, n, t));
    let lines: Vec<(usize, String)> = s
        .tab
        .doc
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.text.contains('#'))
        .filter_map(|(i, b)| rewritten(&b.text, is_target, old, new).map(|t| (i, t)))
        .collect();
    for (i, text) in &lines {
        let end = s.tab.doc.block(*i).map_or(0, |b| b.text.len());
        s.tab.doc.delete_range(Pos::new(*i, 0), Pos::new(*i, end))?;
        s.tab.doc.insert_text(Pos::new(*i, 0), text)?;
    }
    s.clamp_selection();
    Ok(lines.len())
}

fn names_note(graph: &crate::graph::LinkGraph, source: &VaultPath, note: &VaultPath, written: &str) -> bool {
    graph.resolve(&graph.wiki_target(source, written)) == Some(note)
}

/// The notes linking to `note`: their files are rewritten, and any tab showing them follows.
fn rewrite_backlinks(s: &mut Session, note: &VaultPath, old: &str, new: &str) -> (usize, Vec<String>) {
    let Some(root) = s.vault_root.clone() else { return (0, Vec::new()) };
    let (mut notes, mut failed) = (0usize, Vec::new());
    for source in s.graph.backlinks(note).into_iter().filter(|b| b != note) {
        let file = root.join(source.as_str());
        let result = crate::io::read_text(&s.access, &file, pyrite_model::MAX_DOC_BYTES).and_then(|text| {
            let is_target = |t: &str| names_note(&s.graph, &source, note, t);
            match rewritten(&text, is_target, old, new) {
                Some(new_text) => crate::io::write_text(&s.access, &file, &new_text).map(|_| Some(new_text)),
                None => Ok(None),
            }
        });
        match result {
            Ok(Some(text)) => {
                notes = notes.saturating_add(1);
                s.graph.index_note(&source, &text);
                crate::disk::indexed(s, &source, &file);
                crate::relink::reload(s, &file);
            }
            Ok(None) => {}
            Err(e) => failed.push(format!("{}: {e}", source.as_str())),
        }
    }
    (notes, failed)
}

fn rename(s: &mut Session, v: RenameHeading) -> CmdResult {
    let line = s.tab.sel.focus.block;
    let block = s.tab.doc.block(line).filter(|b| b.kind.heading_level().is_some());
    let block = block.ok_or_else(|| CmdError::Params(format!("line {line} is not a heading")))?.clone();
    let to = v.to.trim();
    if to.is_empty() || to.len() > MAX_HEADING_BYTES || to.contains(['\n', '\r']) {
        return Err(CmdError::Params(format!("`to` is one line of 1 to {MAX_HEADING_BYTES} bytes")));
    }
    let old = heading_anchor(&heading_text(&block));
    let new = heading_anchor(to);
    let prefix = line::classify(&block.text).prefix_len;
    s.tab.doc.delete_range(Pos::new(line, prefix), Pos::new(line, block.text.len()))?;
    s.tab.doc.insert_text(Pos::new(line, prefix), to)?;
    s.clamp_selection();
    // The links always follow, whatever "Automatically update internal links" says: a heading
    // renamed without them is an edit of its line, which needs no command.
    let note = s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p));
    let lines = rewrite_open_note(s, note.as_ref(), &old, &new)?;
    let (notes, failed) = note.map_or((0, Vec::new()), |n| rewrite_backlinks(s, &n, &old, &new));
    Ok(json!({"notes": notes, "linesInNote": lines, "failed": failed}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_all(text: &str) -> Option<String> {
        rewritten(text, |_| true, "Old one", "New")
    }

    #[test]
    fn only_the_links_to_the_heading_change() {
        assert_eq!(in_all("[[N#Old one]] [[N#Other]]").unwrap(), "[[N#New]] [[N#Other]]");
        assert_eq!(in_all("![[N#old ONE|shown]]").unwrap(), "![[N#New|shown]]");
        assert_eq!(in_all("[[N#Top#Old one]]").unwrap(), "[[N#Top#New]]", "the last of nested headings");
        assert_eq!(in_all("[[#Old one]]").unwrap(), "[[#New]]");
        assert_eq!(in_all("[[N]] [[N#^Old one]]"), None);
    }

    #[test]
    fn markdown_links_keep_their_spelling() {
        assert_eq!(in_all("[a](N.md#Old%20one) b").unwrap(), "[a](N.md#New) b");
        assert_eq!(in_all("[a](<N.md#Old one>)").unwrap(), "[a](<N.md#New>)");
    }
}
