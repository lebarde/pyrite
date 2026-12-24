//! Links to a place in a note: block ids (`line ^a1b2c3`, reached by `[[Note#^a1b2c3]]`) and
//! headings (`[[Note#Heading]]`). Copying such a link, suggesting those places while a link is
//! typed, and putting the caret on the place a followed link names.

use crate::shows::Shows;
use std::ops::Range;

use pyrite_model::{Block, BlockKind, Document, Pos, VaultPath};
use serde_json::{Value, json};

use crate::cmd::document::heading_anchor;
use crate::cmd::links::{MAX_SUGGESTIONS, link_text};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

/// Characters of a line a block suggestion shows.
const MAX_SNIPPET_CHARS: usize = 80;
/// Tries at a short id before settling for a long one.
const ID_ATTEMPTS: u64 = 64;

params! {
    pub struct CopyAnchor {
        /// A line of the note, from 0 (default: the caret's).
        block: Option<usize>,
    }
}

params! {
    pub struct SuggestBlocks {
        /// The note (default: the open one).
        target: Option<String>,
        /// Words of the line.
        query: Option<String>,
        /// At most 200.
        limit: Option<usize> = 20,
    }
}

params! {
    pub struct SuggestVaultHeadings {
        /// Words of the heading.
        query: Option<String>,
        /// At most 200.
        limit: Option<usize> = 20,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.copyBlockLink", "Copy Link to Block", "Links › Creation", copy_block_link)
            .shows(Shows::Clipboard)
            .note("on a heading, the heading's link; else the line gains a `^id` if it has none")
            .example(r#"{"block": 0}"#)
            .when(in_vault),
        CommandSpec::new("link.copyHeadingLink", "Copy Link to Heading", "Links › Creation", copy_heading_link)
            .shows(Shows::Clipboard)
            .note("the heading at or above the line")
            .example(r#"{"block": 0}"#)
            .keeps_document()
            .when(in_vault),
        CommandSpec::new("link.suggestBlocks", "Suggest Blocks", "Links › Creation", suggest_blocks)
            .note("what `[[Note#^` lists; `block` is the line an id goes on when one is chosen")
            .example(r#"{"query": "word"}"#)
            .keeps_document(),
        CommandSpec::new(
            "link.suggestVaultHeadings",
            "Suggest Headings of the Vault",
            "Links › Creation",
            vault_headings,
        )
        .note("what `[[##` lists")
        .example(r#"{"query": "word"}"#)
        .keeps_document(),
    ]
}

/// The open note's path in the vault.
fn open_note(s: &Session) -> Option<VaultPath> {
    s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p))
}

fn in_vault(s: &Session) -> Option<&'static str> {
    if open_note(s).is_some() { None } else { Some("the note is not in a vault") }
}

/// The id at the end of `line` (` ^id`), if it has one.
pub(crate) fn block_id(line: &str) -> Option<&str> {
    let (before, id) = line.trim_end().rsplit_once('^')?;
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (valid && (before.is_empty() || before.ends_with(char::is_whitespace))).then_some(id)
}

/// A short id no line of `doc` has (from `seed`, the time: nothing depends on its value).
fn new_block_id(doc: &Document, seed: u64) -> String {
    let free = |id: &str| !doc.blocks.iter().any(|b| block_id(&b.text) == Some(id));
    let mut x = seed;
    for _ in 0..ID_ATTEMPTS {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15).wrapping_mul(0xBF58_476D_1CE4_E5B9).rotate_left(23);
        let id = format!("{:06x}", x & 0xFF_FFFF);
        if free(&id) {
            return id;
        }
    }
    format!("{x:016x}")
}

fn now_seed() -> u64 {
    crate::clock::system_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos().into())
}

/// Lines a block id can't go on: blank, in code, in the frontmatter.
fn takes_id(doc: &Document, line: usize) -> bool {
    let body = frontmatter_end(doc)..doc.blocks.len();
    body.contains(&line) && doc.block(line).is_some_and(|b| b.kind != BlockKind::CodeBlock && !b.text.trim().is_empty())
}

/// The first line after the `---` frontmatter opening the note (0 without one).
pub(crate) fn frontmatter_end(doc: &Document) -> usize {
    let is_rule = |b: &std::sync::Arc<Block>| b.text.trim_end() == "---";
    if !doc.blocks.first().is_some_and(is_rule) {
        return 0;
    }
    let close = doc.blocks.iter().skip(1).position(is_rule);
    close.map_or(0, |i| i.saturating_add(2))
}

/// `line`'s id, written at its end first if it has none.
pub(crate) fn ensure_id(doc: &mut Document, line: usize) -> Result<String, CmdError> {
    if !takes_id(doc, line) {
        return Err(CmdError::Disabled("this line can't take a block id".into()));
    }
    let text = doc.block(line).map_or("", |b| b.text.as_str());
    if let Some(id) = block_id(text) {
        return Ok(id.to_string());
    }
    let id = new_block_id(doc, now_seed());
    let at = Pos::new(line, text.trim_end().len());
    doc.insert_text(at, &format!(" ^{id}"))?;
    Ok(id)
}

fn wanted_line(s: &Session, block: Option<usize>) -> Result<usize, CmdError> {
    let line = block.unwrap_or(s.tab.sel.focus.block);
    if line < s.tab.doc.blocks.len() { Ok(line) } else { Err(CmdError::Params(format!("no line {line}"))) }
}

/// `[[Note#anchor]]` on the clipboard, and answered.
fn copy_link(s: &mut Session, anchor: &str) -> CmdResult {
    let note = open_note(s).ok_or_else(|| CmdError::Disabled("the note is not in a vault".into()))?;
    let text = crate::cmd::links::written_link(s, &format!("{}#{anchor}", link_text(s, &note)));
    s.clipboard.clone_from(&text);
    Ok(json!({"text": text}))
}

fn copy_block_link(s: &mut Session, v: CopyAnchor) -> CmdResult {
    let line = wanted_line(s, v.block)?;
    if let Some(title) = heading_of(s, line) {
        return copy_link(s, &title);
    }
    let id = ensure_id(&mut s.tab.doc, line)?;
    copy_link(s, &format!("^{id}"))
}

pub(crate) fn heading_of(s: &Session, line: usize) -> Option<String> {
    let block = s.tab.doc.block(line).filter(|b| b.kind.heading_level().is_some())?;
    Some(heading_anchor(&crate::cmd::document::heading_text(block)))
}

fn copy_heading_link(s: &mut Session, v: CopyAnchor) -> CmdResult {
    let line = wanted_line(s, v.block)?;
    let title = (0..=line)
        .rev()
        .find_map(|l| heading_of(s, l))
        .ok_or_else(|| CmdError::Disabled("no heading at or above this line".into()))?;
    copy_link(s, &title)
}

/// The line `part` of a link names (`^id` or a heading's text).
pub(crate) fn anchor_line(doc: &Document, part: &str) -> Option<usize> {
    let part = part.trim();
    if let Some(id) = part.strip_prefix('^') {
        return doc.blocks.iter().position(|b| block_id(&b.text) == Some(id));
    }
    let wanted = heading_anchor(part);
    doc.blocks.iter().position(|b| {
        b.kind.heading_level().is_some()
            && heading_anchor(&crate::cmd::document::heading_text(b)).eq_ignore_ascii_case(&wanted)
    })
}

/// A heading and what is under it, to the next heading as high.
pub(crate) fn heading_section(doc: &Document, start: usize) -> Range<usize> {
    let level = doc.block(start).and_then(|b| b.kind.heading_level());
    let later = doc.blocks.iter().enumerate().skip(start.saturating_add(1));
    let end = later.into_iter().find(|(_, b)| b.kind.heading_level().is_some_and(|l| Some(l) <= level)).map(|(i, _)| i);
    start..end.unwrap_or(doc.blocks.len())
}

/// Put the caret on the place `rest` of a link names (`#Heading`, `#^id`; nested headings:
/// the last one).
pub(crate) fn go_to_anchor(s: &mut Session, rest: &str) {
    let part = rest.rsplit('#').next().unwrap_or("");
    if let Some(line) = Some(part).filter(|p| !p.trim().is_empty()).and_then(|p| anchor_line(&s.tab.doc, p)) {
        s.tab.sel = Selection::caret(Pos::new(line, 0));
    }
}

fn snippet(text: &str) -> String {
    let id = block_id(text).map_or(0, |id| id.len().saturating_add(1));
    let body = text.trim_end();
    let body = body.get(..body.len().saturating_sub(id)).unwrap_or(body).trim();
    crate::log::cut(body, MAX_SNIPPET_CHARS)
}

/// The lines of the note `target` that can be linked to, those matching `q`. An item without an
/// id says on which `block` to write one when it is chosen.
pub(crate) fn block_items(s: &Session, target: &str, q: &str, limit: usize) -> Vec<Value> {
    let Some((doc, link)) = crate::cmd::links::linked_doc(s, target) else { return Vec::new() };
    let lines = (0..doc.blocks.len()).filter(|l| takes_id(&doc, *l));
    let mut found: Vec<(i32, usize)> = lines
        .filter_map(|l| {
            let text = doc.block(l).map_or("", |b| b.content());
            crate::fuzzy::score(q, text).map(|m| (m.score, l))
        })
        .collect();
    found.sort_by_key(|(score, line)| (std::cmp::Reverse(*score), *line));
    let item = |line: usize| {
        let text = doc.block(line).map_or("", |b| b.text.as_str());
        match block_id(text) {
            Some(id) => json!({"name": snippet(text), "folder": format!("^{id}"), "link": format!("{link}#^{id}")}),
            None => json!({"name": snippet(text), "folder": "", "link": format!("{link}#^"), "block": line}),
        }
    };
    found.into_iter().take(limit).map(|(_, line)| item(line)).collect()
}

fn suggest_blocks(s: &mut Session, v: SuggestBlocks) -> CmdResult {
    let limit = v.limit.unwrap_or(20).min(MAX_SUGGESTIONS);
    let notes = block_items(s, v.target.as_deref().unwrap_or(""), v.query.as_deref().unwrap_or(""), limit);
    Ok(json!({"mode": "block", "notes": notes}))
}

/// Every heading of the vault matching `q`, best first (from the index: no note is read).
pub(crate) fn vault_heading_items(s: &Session, q: &str, limit: usize) -> Vec<Value> {
    let query = crate::fuzzy::Query::new(q);
    let mut found: Vec<(i32, &VaultPath, &str)> =
        s.graph.all_headings().filter_map(|(note, title)| query.score(title).map(|m| (m.score, note, title))).collect();
    found.sort_by_key(|(score, note, _)| (std::cmp::Reverse(*score), note.as_str().len()));
    found
        .into_iter()
        .take(limit)
        .map(|(_, note, title)| {
            let link = format!("{}#{}", link_text(s, note), heading_anchor(title));
            json!({"name": title, "folder": note.note_name(), "link": link})
        })
        .collect()
}

fn vault_headings(s: &mut Session, v: SuggestVaultHeadings) -> CmdResult {
    let limit = v.limit.unwrap_or(20).min(MAX_SUGGESTIONS);
    let notes = vault_heading_items(s, v.query.as_deref().unwrap_or(""), limit);
    Ok(json!({"mode": "heading", "notes": notes}))
}

/// `line` of the note `target` gets an id: in the open note an edit, else in its file (a note
/// open in another tab shows the new text). Its id.
pub(crate) fn write_block_id(s: &mut Session, target: &str, line: usize) -> Result<String, CmdError> {
    let active = open_note(s);
    let named = if target.trim().is_empty() { active.clone() } else { s.graph.resolve(target).cloned() };
    let note = named.ok_or_else(|| CmdError::Params(format!("no note `{target}`")))?;
    if active.as_ref() == Some(&note) || (target.trim().is_empty() && s.tab.path.is_none()) {
        return ensure_id(&mut s.tab.doc, line);
    }
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let file = root.join(note.as_str());
    let (mut doc, resolved) = crate::io::open_path(&s.access, &file)?;
    let before = doc.block(line).map(|b| b.text.clone());
    let id = ensure_id(&mut doc, line)?;
    if doc.block(line).map(|b| b.text.clone()) != before {
        crate::io::save_path(&s.access, &resolved, &doc)?;
        s.graph.index_note(&note, &doc.plain_text());
        crate::disk::indexed(s, &note, &file);
        crate::relink::reload(s, &resolved);
    }
    Ok(id)
}
