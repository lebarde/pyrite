//! Commands on whole lines: indent, unindent, delete. They act on every line the selection
//! touches, wherever the caret is in it; a list's item takes along what is under it, and goes
//! no deeper than under the item before it (as Obsidian 1.15.1, observed on 2026-12-22).

use std::ops::Range;

use pyrite_model::{BlockKind, Pos, line};
use serde_json::json;

use crate::cmd::smart_lists::{self, renumber};
use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session};

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.indent", "Indent", "Edit › Lines", indent)
            .at_each_cursor()
            .key("Tab")
            .note("the caret's line, or the lines of the selection, and what is under a list's item"),
        CommandSpec::new("edit.unindent", "Unindent", "Edit › Lines", unindent)
            .at_each_cursor()
            .key("Shift+Tab")
            .note("the caret's line, or the lines of the selection"),
        CommandSpec::new("edit.deleteLine", "Delete Line", "Edit › Lines", delete_line)
            .key("Mod+Shift+K")
            .note("the caret's line, or the lines of the selection")
            .when(crate::cmd::text::deletes),
    ]
}

/// The lines the selection touches. A selection ending at a line's very start doesn't hold
/// that line.
pub(crate) fn selected_lines(s: &Session) -> Range<usize> {
    let (from, to) = s.tab.sel.ordered();
    let end = if to.off == 0 && to.block > from.block { to.block } else { to.block.saturating_add(1) };
    from.block..end
}

/// One level of indent, as the settings write it.
fn indent_unit(s: &Session) -> String {
    if s.options.indent_tabs { "\t".to_string() } else { " ".repeat(s.options.indent_width) }
}

/// Apply `f` to the offsets of the selection's ends that are on `line`.
fn move_selection_on(s: &mut Session, line: usize, f: impl Fn(usize) -> usize) {
    for p in [&mut s.tab.sel.anchor, &mut s.tab.sel.focus] {
        if p.block == line {
            p.off = f(p.off);
        }
    }
}

/// Where the indent of `line` is: after its quote marks.
fn indent_at(s: &Session, line: usize) -> usize {
    let block = s.tab.doc.block(line).filter(|b| b.kind != BlockKind::CodeBlock);
    block.map_or(0, |b| line::split_quotes(&b.text).0.len())
}

/// The lines asked for, and what goes along with the last one when it is a list's item (what is
/// under it stays under it).
fn with_their_own(s: &Session, lines: &Range<usize>) -> Range<usize> {
    let last = lines.end.saturating_sub(1).max(lines.start);
    let end = if s.options.smart_lists { smart_lists::end_of_item(&s.tab.doc, last) } else { lines.end };
    lines.start..end.max(lines.end)
}

fn indent(s: &mut Session, _: NoParams) -> CmdResult {
    let unit = indent_unit(s);
    let asked = selected_lines(s);
    let item = smart_lists::item_level(&s.tab.doc, asked.start).is_some();
    if item && s.options.smart_lists && !smart_lists::can_deepen(&s.tab.doc, asked.start) {
        return Ok(json!({"changed": false}));
    }
    let caret = s.tab.sel.is_collapsed();
    let lines = with_their_own(s, &asked);
    for line in lines.clone() {
        // A blank line stays empty: an indent there would only be trailing white space. The
        // caret's own takes it: it is about to be written on.
        let blank = s.tab.doc.block(line).is_none_or(|b| b.text.trim().is_empty());
        if !blank || caret && line == asked.start {
            let at = indent_at(s, line);
            s.tab.doc.insert_text(Pos::new(line, at), &unit)?;
            move_selection_on(s, line, |off| if off >= at { off.saturating_add(unit.len()) } else { off });
        }
    }
    renumber_after_indent(s, asked, lines.end, true)?;
    Ok(json!({"lines": [lines.start, lines.end]}))
}

/// The lists the lines `asked` left and joined count again: the levels they moved to, and what
/// follows where they were (from `after`).
fn renumber_after_indent(s: &mut Session, asked: Range<usize>, after: usize, deeper: bool) -> Result<(), CmdError> {
    s.tab.doc.reclassify();
    if let Some(above) = asked.start.checked_sub(1) {
        renumber(s, above, None)?;
    }
    for line in asked {
        renumber(s, line, deeper.then_some(1))?;
    }
    renumber(s, after, None)
}

/// Bytes of one level of indent at the start of `text`: a tab, or up to `width` spaces.
fn leading_indent(text: &str, width: usize) -> usize {
    if text.starts_with('\t') { 1 } else { text.bytes().take(width).take_while(|b| *b == b' ').count() }
}

fn unindent(s: &mut Session, _: NoParams) -> CmdResult {
    let asked = selected_lines(s);
    let first = s.tab.doc.block(asked.start).and_then(|b| b.text.get(indent_at(s, asked.start)..));
    let moves = first.is_some_and(|text| leading_indent(text, s.options.indent_width) > 0);
    // An item that has no level to lose keeps what is under it there.
    let lines = if moves { with_their_own(s, &asked) } else { asked };
    unindent_lines(s, lines)
}

/// Take a level of indent off `lines`.
pub(crate) fn unindent_lines(s: &mut Session, lines: Range<usize>) -> CmdResult {
    let width = s.options.indent_width;
    for line in lines.clone() {
        let at = indent_at(s, line);
        let removed = s.tab.doc.block(line).and_then(|b| b.text.get(at..)).map_or(0, |t| leading_indent(t, width));
        if removed > 0 {
            s.tab.doc.delete_range(Pos::new(line, at), Pos::new(line, at.saturating_add(removed)))?;
            move_selection_on(s, line, |off| if off > at { off.saturating_sub(removed).max(at) } else { off });
        }
    }
    renumber_after_indent(s, lines.clone(), lines.end, false)?;
    Ok(json!({"lines": [lines.start, lines.end]}))
}

/// The selection's lines go; the caret keeps its column on the line that takes their place, or
/// goes to the end of the one above when there is none.
fn delete_line(s: &mut Session, _: NoParams) -> CmdResult {
    let lines = selected_lines(s);
    let column = s.tab.sel.focus.off;
    let count = s.tab.doc.blocks.len();
    let line_end = |s: &Session, line: usize| Pos::new(line, s.tab.doc.block(line).map_or(0, |b| b.text.len()));
    let (from, to, landing) = if lines.end < count {
        (Pos::new(lines.start, 0), Pos::new(lines.end, 0), lines.start)
    } else if lines.start > 0 {
        let above = lines.start.saturating_sub(1);
        (line_end(s, above), line_end(s, count.saturating_sub(1)), above)
    } else {
        (Pos::new(0, 0), line_end(s, count.saturating_sub(1)), 0)
    };
    s.tab.doc.delete_range(from, to)?;
    let below = landing == lines.start;
    let off =
        s.tab.doc.block(landing).map_or(0, |b| if below { b.text.floor_char_boundary(column) } else { b.text.len() });
    s.tab.sel = Selection::caret(Pos::new(landing, off));
    s.tab.doc.ensure_nonempty();
    s.tab.doc.reclassify();
    renumber(s, landing, None)?;
    Ok(json!({"caret": s.tab.sel.focus}))
}
