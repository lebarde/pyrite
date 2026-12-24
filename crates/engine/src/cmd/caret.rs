//! The caret moved, and text selected, by characters, words, lines, paragraphs. They never change
//! the note.
//!
//! Up and Down go by the note's lines here. On the screen a long line is several rows, which only
//! the window knows: it finds the place itself and says it with `select.set`. In a line that goes
//! right to left, Left and Right move the other way in the text, as they do on the screen
//! (`the_arrows_move_the_other_way_in_a_right_to_left_line`).

use serde_json::json;

use pyrite_model::line::{self, Direction};
use pyrite_model::{BlockKind, Document, Pos};

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct Extend {
        /// Move the selection's end only (Shift).
        extend: Option<bool>,
    }
}

params! {
    pub struct LineEdge {
        /// Move the selection's end only (Shift).
        extend: Option<bool>,
        /// Where the caret's row on screen starts in its line, in bytes, when the line wraps
        /// (the window knows it, from its layout). Default: the line's start.
        row_start: Option<usize>,
        /// Where that row ends: where the next one starts. Default: the line's end.
        row_end: Option<usize>,
    }
}

params! {
    pub struct Set {
        /// Where the selection starts.
        anchor: Pos,
        /// Where it ends, with the caret (default: the anchor).
        focus: Option<Pos>,
    }
}

params! {
    pub struct Find {
        /// Text to select, on one line.
        text: String,
        /// Which match, from 1.
        occurrence: Option<usize> = 1,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("caret.left", "Move Left", "Keyboard", left)
            .caret()
            .at_each_cursor_when_extending()
            .key("Left")
            .keeps_document(),
        CommandSpec::new("caret.right", "Move Right", "Keyboard", right)
            .caret()
            .at_each_cursor_when_extending()
            .key("Right")
            .keeps_document(),
        CommandSpec::new("caret.up", "Move Up", "Keyboard", up)
            .caret()
            .at_each_cursor_when_extending()
            .key("Up")
            .keeps_document(),
        CommandSpec::new("caret.down", "Move Down", "Keyboard", down)
            .caret()
            .at_each_cursor_when_extending()
            .key("Down")
            .keeps_document(),
        CommandSpec::new("caret.wordLeft", "Previous Word", "Keyboard", word_left)
            .caret()
            .at_each_cursor_when_extending()
            .key("Mod+Left")
            .keeps_document(),
        CommandSpec::new("caret.wordRight", "Next Word", "Keyboard", word_right)
            .caret()
            .at_each_cursor_when_extending()
            .key("Mod+Right")
            .keeps_document(),
        CommandSpec::new("caret.paragraphUp", "Previous Paragraph", "Keyboard", paragraph_up)
            .caret()
            .at_each_cursor_when_extending()
            .key("Mod+Up")
            .keeps_document(),
        CommandSpec::new("caret.paragraphDown", "Next Paragraph", "Keyboard", paragraph_down)
            .caret()
            .at_each_cursor_when_extending()
            .key("Mod+Down")
            .keeps_document(),
        CommandSpec::new("caret.lineStart", "Start of Paragraph", "Keyboard", home)
            .caret()
            .at_each_cursor_when_extending()
            .key("Home")
            .keeps_document(),
        CommandSpec::new("caret.lineEnd", "End of Paragraph", "Keyboard", end)
            .caret()
            .at_each_cursor_when_extending()
            .key("End")
            .keeps_document(),
        CommandSpec::new("caret.docStart", "Start of Document", "Keyboard", doc_start)
            .caret()
            .at_each_cursor_when_extending()
            .key("Mod+Home")
            .keeps_document(),
        CommandSpec::new("caret.docEnd", "End of Document", "Keyboard", doc_end)
            .caret()
            .at_each_cursor_when_extending()
            .key("Mod+End")
            .keeps_document(),
        CommandSpec::new("select.all", "Select All", "Edit › Selection", all).caret().key("Mod+A").keeps_document(),
        CommandSpec::new("select.set", "Set Selection", "Agents", set)
            .not_in_palette()
            .caret()
            .example(r#"{"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 4}}"#)
            .keeps_document(),
        CommandSpec::new("select.text", "Select Text", "Agents", select_text)
            .not_in_palette()
            .caret()
            .example(r#"{"text": "command"}"#)
            .keeps_document(),
    ]
}

fn place(s: &mut Session, v: &Extend, to: pyrite_model::Pos) -> CmdResult {
    let extend = v.extend.unwrap_or(false);
    s.tab.sel = if extend { Selection { anchor: s.tab.sel.anchor, focus: to } } else { Selection::caret(to) };
    Ok(json!({"selection": s.tab.sel}))
}

/// Whether the caret's line goes right to left ([`Document::direction`]): Left and Right move
/// the other way in the text there, as they do on screen.
fn rtl_line(s: &Session) -> bool {
    s.tab.doc.direction(s.tab.sel.focus.block) == Direction::Rtl
}

fn left(s: &mut Session, v: Extend) -> CmdResult {
    if rtl_line(s) { forward(s, &v) } else { backward(s, &v) }
}

fn right(s: &mut Session, v: Extend) -> CmdResult {
    if rtl_line(s) { backward(s, &v) } else { forward(s, &v) }
}

/// One character back in the text (a selection: to its start).
fn backward(s: &mut Session, v: &Extend) -> CmdResult {
    let to = if !s.tab.sel.is_collapsed() && !v.extend.unwrap_or(false) {
        s.tab.sel.ordered().0
    } else {
        s.tab.doc.prev(s.tab.sel.focus).unwrap_or(s.tab.sel.focus)
    };
    place(s, v, to)
}

/// One character on in the text (a selection: to its end).
fn forward(s: &mut Session, v: &Extend) -> CmdResult {
    let to = if !s.tab.sel.is_collapsed() && !v.extend.unwrap_or(false) {
        s.tab.sel.ordered().1
    } else {
        s.tab.doc.next(s.tab.sel.focus).unwrap_or(s.tab.sel.focus)
    };
    place(s, v, to)
}

/// The same character column one paragraph up or down (clamped to its length). The desktop
/// editor moves by *visual* rows instead, from its layout, through `select.set`.
fn vertical(s: &mut Session, v: &Extend, down: bool) -> CmdResult {
    let f = s.tab.sel.focus;
    let target =
        if down { f.block.checked_add(1).filter(|b| *b < s.tab.doc.blocks.len()) } else { f.block.checked_sub(1) };
    let to = match target {
        None if down => s.tab.doc.end(),
        None => s.tab.doc.start(),
        Some(b) => super::cursors::same_column(&s.tab.doc, f, b),
    };
    place(s, v, to)
}

fn up(s: &mut Session, v: Extend) -> CmdResult {
    vertical(s, &v, false)
}

fn down(s: &mut Session, v: Extend) -> CmdResult {
    vertical(s, &v, true)
}

/// What a word move skips over as one group: spaces, word characters, or punctuation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Space,
    Word,
    Other,
}

fn group(c: char) -> Group {
    if c.is_whitespace() {
        Group::Space
    } else if c.is_alphanumeric() || c == '_' {
        Group::Word
    } else {
        Group::Other
    }
}

/// The end of the next word after `from`: spaces are skipped, then one group (a word, or a
/// run of punctuation). At the end of a paragraph, the start of the next one.
pub fn word_end(doc: &Document, from: Pos) -> Pos {
    let Some(text) = doc.block(from.block).map(|b| b.text.as_str()) else { return from };
    let Some(rest) = text.get(from.off..) else { return from };
    if rest.is_empty() {
        return doc.next(from).unwrap_or(from);
    }
    let mut off = from.off;
    let mut current = None;
    for c in rest.chars() {
        let g = group(c);
        match current {
            None if g == Group::Space => {}
            None => current = Some(g),
            Some(cur) if cur != g => break,
            Some(_) => {}
        }
        off = off.saturating_add(c.len_utf8());
    }
    Pos::new(from.block, off)
}

/// The start of the word before `from` (the mirror of [`word_end`]).
pub fn word_start(doc: &Document, from: Pos) -> Pos {
    let Some(text) = doc.block(from.block).map(|b| b.text.as_str()) else { return from };
    let Some(before) = text.get(..from.off) else { return from };
    if before.is_empty() {
        return doc.prev(from).unwrap_or(from);
    }
    let mut off = from.off;
    let mut current = None;
    for c in before.chars().rev() {
        let g = group(c);
        match current {
            None if g == Group::Space => {}
            None => current = Some(g),
            Some(cur) if cur != g => break,
            Some(_) => {}
        }
        off = off.saturating_sub(c.len_utf8());
    }
    Pos::new(from.block, off)
}

fn word_left(s: &mut Session, v: Extend) -> CmdResult {
    let f = s.tab.sel.focus;
    let to = if rtl_line(s) { word_end(&s.tab.doc, f) } else { word_start(&s.tab.doc, f) };
    place(s, &v, to)
}

fn word_right(s: &mut Session, v: Extend) -> CmdResult {
    let f = s.tab.sel.focus;
    let to = if rtl_line(s) { word_start(&s.tab.doc, f) } else { word_end(&s.tab.doc, f) };
    place(s, &v, to)
}

fn blank(doc: &Document, b: usize) -> bool {
    doc.block(b).is_none_or(|x| x.text.trim().is_empty())
}

/// The start of the paragraph, or of the previous one when already there (blank lines are
/// skipped); the document start at the top.
fn paragraph_up(s: &mut Session, v: Extend) -> CmdResult {
    let f = s.tab.sel.focus;
    let to = if f.off > 0 {
        Pos::new(f.block, 0)
    } else {
        (0..f.block).rev().find(|b| !blank(&s.tab.doc, *b)).map_or_else(|| s.tab.doc.start(), |b| Pos::new(b, 0))
    };
    place(s, &v, to)
}

/// The start of the next paragraph (blank lines are skipped); the document end at the bottom.
fn paragraph_down(s: &mut Session, v: Extend) -> CmdResult {
    let f = s.tab.sel.focus;
    let next = f.block.saturating_add(1);
    let to = (next..s.tab.doc.blocks.len())
        .find(|b| !blank(&s.tab.doc, *b))
        .map_or_else(|| s.tab.doc.end(), |b| Pos::new(b, 0));
    place(s, &v, to)
}

/// Home: the start of the caret's row on screen. On a line's first row, the start of its
/// first word, past its marks (heading, list, to-do, quote, callout: [`line::text_start`]),
/// or the line's real start when the caret is there or before; in a code block, past the
/// indent. In a table's cell, its text's start.
fn home(s: &mut Session, v: LineEdge) -> CmdResult {
    let focus = s.tab.sel.focus;
    let to = match crate::cmd::table::cell_edge(s, focus, false) {
        Some(cell) => cell,
        None => {
            let row = caret_row(&s.tab.doc, focus, &v);
            let first = if row.start > 0 { row.start } else { first_word(&s.tab.doc, focus.block) };
            Pos::new(focus.block, if focus.off > first { first } else { row.start })
        }
    };
    place(s, &v.into(), to)
}

/// End: the end of the caret's row on screen; a wrapped row's, before the character it
/// breaks after (the caret past it would show on the next row). In a table's cell, its
/// text's end.
fn end(s: &mut Session, v: LineEdge) -> CmdResult {
    let focus = s.tab.sel.focus;
    let to = match crate::cmd::table::cell_edge(s, focus, true) {
        Some(cell) => cell,
        None => {
            let row = caret_row(&s.tab.doc, focus, &v);
            let line_len = s.tab.doc.block(focus.block).map_or(0, |b| b.text.len());
            let end = Pos::new(focus.block, row.end);
            if row.end < line_len { s.tab.doc.prev(end).filter(|p| p.off >= row.start).unwrap_or(end) } else { end }
        }
    };
    place(s, &v.into(), to)
}

/// The caret's row in its line, in bytes: the one the window gives, if it holds the caret
/// (an agent's, or another cursor's, may not), else the whole line.
fn caret_row(doc: &Document, focus: Pos, v: &LineEdge) -> std::ops::Range<usize> {
    let line_len = doc.block(focus.block).map_or(0, |b| b.text.len());
    let start = doc.clamp(Pos::new(focus.block, v.row_start.unwrap_or(0))).off;
    let end = doc.clamp(Pos::new(focus.block, v.row_end.unwrap_or(line_len))).off;
    if start <= focus.off && focus.off <= end { start..end } else { 0..line_len }
}

/// Where the first word of block `b` starts: past its marks, or a code block's indent.
fn first_word(doc: &Document, b: usize) -> usize {
    doc.block(b).map_or(0, |x| {
        let blank = x.text.len().saturating_sub(x.text.trim_start().len());
        if x.kind == BlockKind::CodeBlock { blank } else { line::text_start(&x.text) }
    })
}

impl From<LineEdge> for Extend {
    fn from(v: LineEdge) -> Self {
        Extend { extend: v.extend }
    }
}

fn doc_start(s: &mut Session, v: Extend) -> CmdResult {
    let to = s.tab.doc.start();
    place(s, &v, to)
}

fn doc_end(s: &mut Session, v: Extend) -> CmdResult {
    let to = s.tab.doc.end();
    place(s, &v, to)
}

fn all(s: &mut Session, _: NoParams) -> CmdResult {
    s.tab.sel = Selection { anchor: s.tab.doc.start(), focus: s.tab.doc.end() };
    Ok(json!({"selection": s.tab.sel}))
}

fn set(s: &mut Session, v: Set) -> CmdResult {
    let anchor = s.tab.doc.check(v.anchor).map(|()| v.anchor)?;
    let focus = v.focus.unwrap_or(anchor);
    s.tab.doc.check(focus)?;
    s.tab.sel = Selection { anchor, focus };
    Ok(json!({"selection": s.tab.sel}))
}

fn select_text(s: &mut Session, v: Find) -> CmdResult {
    let needle = v.text.as_str();
    if needle.is_empty() || needle.contains('\n') {
        return Err(CmdError::Params("`text` must be non-empty and on one line".into()));
    }
    let wanted = v.occurrence.unwrap_or(1).max(1);
    let mut seen = 0usize;
    for (i, b) in s.tab.doc.blocks.iter().enumerate() {
        for (off, _) in b.text.match_indices(needle) {
            seen += 1;
            if seen == wanted {
                let a = pyrite_model::Pos::new(i, off);
                let f = pyrite_model::Pos::new(i, off + needle.len());
                s.tab.sel = Selection { anchor: a, focus: f };
                return Ok(json!({"selection": s.tab.sel}));
            }
        }
    }
    Err(CmdError::Failed(format!(
        "`{}` found {seen} time(s), not {wanted}",
        needle.chars().take(40).collect::<String>()
    )))
}
