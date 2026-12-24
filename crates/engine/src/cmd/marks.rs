//! Comments (`%%…%%`) put and taken off, and the marks of a selection cleared.
//!
//! What is a mark is asked of the renderer ([`pyrite_render::inline`]), not looked for in the
//! text: a star that is only a star stays (`clear_formatting_leaves_literal_stars_and_code_blocks`).

use std::ops::Range;

use pyrite_model::{BlockKind, Pos};
use pyrite_render::inline::{self, Kind};
use serde_json::json;

use crate::cmd::lines::selected_lines;
use crate::params::NoParams;
use crate::{CmdResult, CommandSpec, Selection, Session};

const COMMENT: &str = "%%";

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.toggleComment", "Toggle Comment", "Home › Font", toggle_comment)
            .at_each_cursor()
            .note("`%%` around the selection, or around the caret; the comment the caret is in goes"),
        CommandSpec::new("format.clear", "Clear Formatting", "Home › Font", clear)
            .note("bold, italic, strikethrough, highlight and inline code; links stay")
            .when(crate::cmd::text::deletes),
    ]
}

/// Where the `%%` pair the selection sits in starts, each marker's first byte: for a caret, the
/// pair around it on its line; for a selection, markers at its ends, inside or just outside.
fn comment_markers(s: &Session) -> Option<(Pos, Pos)> {
    let (a, b) = s.tab.sel.ordered();
    let line = |p: Pos| s.tab.doc.block(p.block).map(|l| l.text.as_str());
    if a == b {
        let text = line(a)?;
        let marks: Vec<usize> = text.match_indices(COMMENT).map(|(at, _)| at).collect();
        let (open, close) = marks
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[open, close]| (open, close))
            .find(|(open, close)| *open <= a.off && a.off <= close.saturating_add(COMMENT.len()))?;
        return Some((Pos::new(a.block, open), Pos::new(a.block, close)));
    }
    let open = if line(a)?.get(a.off..)?.starts_with(COMMENT) {
        a.off
    } else if line(a)?.get(..a.off)?.ends_with(COMMENT) {
        a.off.saturating_sub(COMMENT.len())
    } else {
        return None;
    };
    let close = if line(b)?.get(b.off..)?.starts_with(COMMENT) {
        b.off
    } else if line(b)?.get(..b.off)?.ends_with(COMMENT) {
        b.off.saturating_sub(COMMENT.len())
    } else {
        return None;
    };
    let (open, close) = (Pos::new(a.block, open), Pos::new(b.block, close));
    (open < close).then_some((open, close))
}

/// Where `p` lands once the `len` bytes at `gone` are removed from its line.
fn after_removal(p: Pos, gone: Pos, len: usize) -> Pos {
    if p.block != gone.block || p.off <= gone.off {
        return p;
    }
    Pos { off: p.off.saturating_sub(len.min(p.off.saturating_sub(gone.off))), ..p }
}

fn remove_comment(s: &mut Session, open: Pos, close: Pos) -> CmdResult {
    let width = COMMENT.len();
    s.tab.doc.delete_range(close, Pos { off: close.off.saturating_add(width), ..close })?;
    s.tab.doc.delete_range(open, Pos { off: open.off.saturating_add(width), ..open })?;
    for p in [&mut s.tab.sel.anchor, &mut s.tab.sel.focus] {
        *p = after_removal(after_removal(*p, close, width), open, width);
    }
    Ok(json!({"comment": false}))
}

fn toggle_comment(s: &mut Session, _: NoParams) -> CmdResult {
    if let Some((open, close)) = comment_markers(s) {
        return remove_comment(s, open, close);
    }
    let (a, b) = s.tab.sel.ordered();
    let width = COMMENT.len();
    s.tab.doc.insert_text(b, COMMENT)?;
    s.tab.doc.insert_text(a, COMMENT)?;
    let inner = |p: Pos| if p.block == a.block { Pos { off: p.off.saturating_add(width), ..p } } else { p };
    s.tab.sel = Selection { anchor: inner(s.tab.sel.anchor), focus: inner(s.tab.sel.focus) };
    Ok(json!({"comment": true}))
}

/// The syntax characters of the emphasis and code touching `selected` in `text`.
fn formatting_markers(text: &str, content: usize, selected: &Range<usize>) -> Vec<Range<usize>> {
    let marks = inline::parse(text, content..text.len()).marks;
    let touches = |r: &Range<usize>| r.start <= selected.end && selected.start <= r.end;
    let mut found: Vec<Range<usize>> = Vec::new();
    for w in marks.iter().filter(|m| touches(&m.range)) {
        let around = |m: &inline::Mark| match w.kind {
            Kind::Strong | Kind::Em | Kind::Del | Kind::Highlight => {
                m.range.start == w.range.start || m.range.end == w.range.end
            }
            Kind::Code => m.range.end == w.range.start || m.range.start == w.range.end,
            _ => false,
        };
        found.extend(marks.iter().filter(|m| m.kind == Kind::Marker && around(m)).map(|m| m.range.clone()));
    }
    found.sort_by_key(|r| r.start);
    found.dedup();
    found
}

/// Bytes of `markers` (sorted, disjoint) before `off`.
fn removed_before(markers: &[Range<usize>], off: usize) -> usize {
    markers.iter().map(|r| off.min(r.end).saturating_sub(r.start.min(off))).sum()
}

/// What of `line` the selection covers (all of it for a caret).
fn selected_part(s: &Session, line: usize, len: usize) -> Range<usize> {
    let (a, b) = s.tab.sel.ordered();
    if a == b {
        return 0..len;
    }
    let start = if line == a.block { a.off } else { 0 };
    let end = if line == b.block { b.off } else { len };
    start..end
}

fn clear(s: &mut Session, _: NoParams) -> CmdResult {
    let mut cleared = 0usize;
    for line in selected_lines(s) {
        let Some(block) = s.tab.doc.block(line).filter(|b| b.kind != BlockKind::CodeBlock) else { continue };
        let text = block.text.clone();
        let part = selected_part(s, line, text.len());
        let markers = formatting_markers(&text, block.content_start(), &part);
        for r in markers.iter().rev() {
            s.tab.doc.delete_range(Pos::new(line, r.start), Pos::new(line, r.end))?;
        }
        for p in [&mut s.tab.sel.anchor, &mut s.tab.sel.focus] {
            if p.block == line {
                p.off = p.off.saturating_sub(removed_before(&markers, p.off));
            }
        }
        cleared = cleared.saturating_add(markers.len());
    }
    Ok(json!({"markers": cleared}))
}
