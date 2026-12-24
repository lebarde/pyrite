//! Enter and Shift+Enter: the line split, and what the new one starts with. Both follow what
//! Obsidian 1.15.1 was observed to do (2026-12-22; `docs/behavior-parity.md`).
//!
//! Enter goes on with the Markdown of the line it leaves: the next item of a list, the quote,
//! the same indent. On an item or a quote with nothing in it, it steps out instead: one level
//! up for a nested item, out of the list or the quote else. Shift+Enter goes on with the same
//! item: a new line of its text, under the text above.

use pyrite_model::{BlockKind, Pos, line};
use serde_json::json;

use crate::cmd::smart_lists::{self, renumber};
use crate::cmd::text::delete_selection;
use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session};

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("text.enter", "New Paragraph", "Keyboard", enter).at_each_cursor().key("Enter"),
        CommandSpec::new("text.lineBreak", "Line Break", "Keyboard", line_break)
            .at_each_cursor()
            .key("Shift+Enter")
            .note("a new line of the same list item or quote, without a new marker")
            .when(outside_a_table),
    ]
}

fn outside_a_table(s: &Session) -> Option<&'static str> {
    let row = pyrite_render::table::table_at(&s.tab.doc, s.tab.sel.focus.block).is_some();
    row.then_some("a table's cell holds one line")
}

/// The line the caret is on: its text, and whether it is code (whose Markdown means nothing).
fn caret_line(s: &Session) -> (String, bool) {
    s.tab
        .doc
        .block(s.tab.sel.focus.block)
        .map_or_else(Default::default, |b| (b.text.clone(), b.kind == BlockKind::CodeBlock))
}

fn enter(s: &mut Session, _: NoParams) -> CmdResult {
    delete_selection(s)?;
    let at = s.tab.sel.focus;
    let (text, code) = caret_line(s);
    let smart = s.options.smart_lists && !code;
    if smart && step_out(s, at, &text)? {
        return Ok(json!({"caret": s.tab.sel.focus, "ended": true}));
    }
    if let Some(caret) = starts_table(s, at, &text)? {
        s.tab.sel = Selection::caret(caret);
        return Ok(json!({"caret": caret, "table": true}));
    }
    let prefix = if code { indent_before(&text, at.off).to_string() } else { next_prefix(s, at, &text, smart) };
    let end = split(s, at, &prefix)?;
    renumber(s, end.block, None)?;
    Ok(json!({"caret": s.tab.sel.focus}))
}

fn line_break(s: &mut Session, _: NoParams) -> CmdResult {
    delete_selection(s)?;
    let at = s.tab.sel.focus;
    let (text, code) = caret_line(s);
    let prefix = if code { indent_before(&text, at.off).to_string() } else { under_the_text(&text, at.off) };
    split(s, at, &prefix)?;
    Ok(json!({"caret": s.tab.sel.focus}))
}

/// Break the line at `at`, the new one starting with `prefix`, the caret after it.
fn split(s: &mut Session, at: Pos, prefix: &str) -> Result<Pos, CmdError> {
    let end = s.tab.doc.insert_text(at, &format!("\n{prefix}"))?;
    s.tab.sel = Selection::caret(end);
    // The selection is gone into `at`'s line, which was split down to `end`'s.
    s.tab.doc.reclassify_range(at.block..end.block.saturating_add(1));
    Ok(end)
}

/// The white space `text` starts with, as far as `off`.
fn indent_before(text: &str, off: usize) -> &str {
    text.get(..line::indent_len(text).min(off)).unwrap_or("")
}

/// What the line after the caret's starts with, to go on with it.
fn next_prefix(s: &Session, at: Pos, text: &str, smart: bool) -> String {
    let (quotes, inner) = line::split_quotes(text);
    let info = line::classify(inner);
    let past_the_marks = at.off >= quotes.len().saturating_add(info.prefix_len);
    if info.kind.heading_level().is_some() && quotes.is_empty() {
        // Split in its middle, a heading makes two.
        let splits = past_the_marks && at.off < text.len();
        return if splits { inner.get(..info.prefix_len).unwrap_or("").to_string() } else { String::new() };
    }
    if !smart || at.off < quotes.len() {
        return if quotes.is_empty() { indent_before(text, at.off).to_string() } else { String::new() };
    }
    if info.kind.is_list_item() {
        if !past_the_marks {
            return quotes.to_string();
        }
        // At the end of an item that has some of its own, the new one is the first of them.
        let child = if at.off == text.len() { smart_lists::first_child(&s.tab.doc, at.block) } else { None };
        return match child {
            Some(child) => line::same_marker(child).unwrap_or_default(),
            None => line::continuation(text).unwrap_or_default(),
        };
    }
    if !quotes.is_empty() {
        return quotes.to_string();
    }
    // Under an item's text, its next line: Enter goes on with the list.
    let item = smart_lists::item_continued(&s.tab.doc, at.block).filter(|_| at.off >= line::indent_len(text));
    match item.and_then(|i| s.tab.doc.block(i)).and_then(|b| line::continuation(&b.text)) {
        Some(next) => next,
        None => indent_before(text, at.off).to_string(),
    }
}

/// What a new line of the same item starts with: its quotes, then room up to its text.
pub(crate) fn under_the_text(text: &str, off: usize) -> String {
    let (quotes, inner) = line::split_quotes(text);
    if off < quotes.len() {
        return String::new();
    }
    let info = line::classify(inner);
    let within = off.saturating_sub(quotes.len());
    if info.kind.is_list_item() && within >= info.prefix_len {
        let marker = info.prefix_len.saturating_sub(info.indent);
        return format!("{quotes}{}{}", inner.get(..info.indent).unwrap_or(""), " ".repeat(marker));
    }
    format!("{quotes}{}", indent_before(inner, within))
}

/// Enter where there is nothing left to go on with: an empty item goes up a level, or leaves
/// its list; an empty quote ends, a line under it; an item's empty line is emptied. Whether it
/// was one of those.
fn step_out(s: &mut Session, at: Pos, text: &str) -> Result<bool, CmdError> {
    let (quotes, inner) = line::split_quotes(text);
    let info = line::classify(inner);
    if info.kind.is_list_item() {
        let marks = quotes.len().saturating_add(line::marks_len(inner));
        let empty = text.get(marks..).is_some_and(|rest| rest.trim().is_empty());
        if !empty || at.off < quotes.len().saturating_add(info.prefix_len) {
            return Ok(false);
        }
        if smart_lists::is_nested(&s.tab.doc, at.block) {
            crate::cmd::lines::unindent_lines(s, at.block..at.block.saturating_add(1))?;
            return Ok(true);
        }
        let number = smart_lists::number_of(&s.tab.doc, at.block);
        empty_after(s, at.block, quotes.len(), text.len())?;
        // The list goes on after the gap, from the number the item leaves.
        if let Some(number) = number {
            renumber(s, at.block.saturating_add(1), Some(number))?;
        }
        return Ok(true);
    }
    if !inner.trim().is_empty() {
        return Ok(false);
    }
    if let Some(outer) = line::outer_quotes(quotes) {
        if at.off < quotes.len() {
            return Ok(false);
        }
        empty_after(s, at.block, outer.len(), text.len())?;
        split(s, Pos::new(at.block, outer.len()), outer)?;
        return Ok(true);
    }
    if text.is_empty() || smart_lists::item_continued(&s.tab.doc, at.block).is_none() {
        return Ok(false);
    }
    empty_after(s, at.block, 0, text.len())?;
    Ok(true)
}

/// Take the line `block` away after its byte `keep`, the caret left there.
fn empty_after(s: &mut Session, block: usize, keep: usize, len: usize) -> Result<(), CmdError> {
    s.tab.doc.delete_range(Pos::new(block, keep), Pos::new(block, len))?;
    s.tab.sel = Selection::caret(Pos::new(block, keep));
    s.tab.doc.reclassify_range(block..block.saturating_add(1));
    Ok(())
}

/// A header row typed alone (`| a | b |`, the caret at its end, no table there yet): Enter
/// makes it a table, as Obsidian does, its delimiter row and an empty row after it, the caret
/// in that row's first cell. Where the caret lands, if it did.
fn starts_table(s: &mut Session, at: Pos, text: &str) -> Result<Option<Pos>, CmdError> {
    let row = text.trim();
    let alone =
        |b: Option<usize>| b.and_then(|b| s.tab.doc.block(b)).is_none_or(|b| !b.text.trim_start().starts_with('|'));
    let is_row = row.len() >= 2 && row.starts_with('|') && row.ends_with('|') && !row.ends_with("\\|");
    let header = is_row
        && at.off == text.len()
        && s.tab.doc.block(at.block).is_some_and(|b| b.kind == BlockKind::Normal)
        && alone(at.block.checked_sub(1))
        && alone(at.block.checked_add(1));
    if !header {
        return Ok(None);
    }
    let columns = pyrite_render::table::cells(text).len().clamp(1, pyrite_render::table::MAX_COLUMNS);
    let delimiter = format!("|{}", " --- |".repeat(columns));
    let empty = format!("|{}", "  |".repeat(columns));
    let end = s.tab.doc.insert_text(at, &format!("\n{delimiter}\n{empty}"))?;
    s.tab.doc.reclassify_range(at.block..end.block.saturating_add(1));
    Ok(Some(Pos::new(end.block, 2)))
}
