//! Commands that add and remove cursors ([`crate::cursors`]).

use pyrite_model::{Document, Pos};
use serde_json::json;

use crate::cursors;
use crate::params::NoParams;
use crate::{Binding, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct At {
        /// Where: a cursor already there goes away.
        at: Pos,
    }
}

/// Escape goes back to one cursor, the one the setting keeps, before anything else it does.
const ONE_CURSOR_KEYS: &[Binding] = &[Binding::only("Escape", "{}", several_cursors)];

fn several_cursors(s: &Session) -> Option<&'static str> {
    if s.tab.others.is_empty() { Some("there is one cursor") } else { None }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("select.addCursor", "Add Cursor", "Edit › Selection", add_cursor)
            .not_in_palette()
            .note("Alt+click in the window")
            .example(r#"{"at": {"block": 0, "off": 0}}"#)
            .keep_cursors()
            .caret()
            .keeps_document(),
        CommandSpec::new("select.addCursorAbove", "Add Cursor Above", "Edit › Selection", |s, _: NoParams| {
            add_beside(s, false)
        })
        .key("Mod+Alt+Up")
        .keep_cursors()
        .caret()
        .keeps_document(),
        CommandSpec::new("select.addCursorBelow", "Add Cursor Below", "Edit › Selection", |s, _: NoParams| {
            add_beside(s, true)
        })
        .key("Mod+Alt+Down")
        .keep_cursors()
        .caret()
        .keeps_document(),
        CommandSpec::new("select.addNextOccurrence", "Add Next Occurrence", "Edit › Selection", next_occurrence)
            .key("Mod+D")
            .note("no selection: selects the word at the caret; then each press adds the same text further on")
            .keep_cursors()
            .caret()
            .keeps_document(),
        CommandSpec::new("select.clearCursors", "Keep One Cursor", "Edit › Selection", clear)
            .bindings(ONE_CURSOR_KEYS)
            .keep_cursors()
            .caret()
            .keeps_document(),
    ]
}

/// Commands answer with every cursor, the main one first.
fn answer(s: &Session) -> CmdResult {
    Ok(json!({"cursors": cursors::all(s)}))
}

fn add_cursor(s: &mut Session, v: At) -> CmdResult {
    s.tab.doc.check(v.at)?;
    let here = Selection::caret(v.at);
    if let Some(i) = s.tab.others.iter().position(|c| *c == here) {
        s.tab.others.remove(i);
    } else if s.tab.sel == here && !s.tab.others.is_empty() {
        // The main cursor goes: the first in the note takes its place.
        let first = s.tab.others.iter().enumerate().min_by_key(|(_, c)| c.ordered().0).map(|(i, _)| i);
        s.tab.sel = first.map_or(here, |i| s.tab.others.remove(i));
    } else {
        cursors::add(s, here)?;
    }
    answer(s)
}

/// The place in line `block` under `from`: the same number of characters in, or its end.
pub(crate) fn same_column(doc: &Document, from: Pos, block: usize) -> Pos {
    let column = doc.block(from.block).and_then(|b| b.text.get(..from.off)).map_or(0, |t| t.chars().count());
    let text = doc.block(block).map_or("", |b| b.text.as_str());
    Pos::new(block, text.char_indices().nth(column).map_or(text.len(), |(i, _)| i))
}

fn add_beside(s: &mut Session, down: bool) -> CmdResult {
    let carets = cursors::all(s).into_iter().map(|c| c.focus);
    let edge = if down { carets.max() } else { carets.min() };
    let target = edge.and_then(|p| {
        let block = if down { p.block.saturating_add(1) } else { p.block.checked_sub(1)? };
        (block < s.tab.doc.blocks.len()).then(|| same_column(&s.tab.doc, p, block))
    });
    if let Some(at) = target {
        cursors::add(s, Selection::caret(at))?;
    }
    answer(s)
}

/// The word around `at`, if it touches one.
pub fn word_at(doc: &Document, at: Pos) -> Option<Selection> {
    let text = doc.block(at.block)?.text.as_str();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let start = text.get(..at.off)?.rfind(|c| !is_word(c)).map_or(0, |i| {
        let width = text.get(i..).and_then(|t| t.chars().next()).map_or(1, char::len_utf8);
        i.saturating_add(width)
    });
    let end = text.get(at.off..)?.find(|c| !is_word(c)).map_or(text.len(), |i| at.off.saturating_add(i));
    (start < end).then(|| Selection { anchor: Pos::new(at.block, start), focus: Pos::new(at.block, end) })
}

/// The next place holding `needle` after `from`, around the end of the note, that `taken`
/// doesn't hold already.
fn find_after(doc: &Document, needle: &str, from: Pos, taken: &[Selection]) -> Option<Selection> {
    let lines = doc.blocks.len();
    // The first line is seen twice: after `from`, then before it, after going round.
    for step in 0..=lines {
        let block = from.block.saturating_add(step) % lines.max(1);
        let text = doc.block(block)?.text.as_str();
        let mut at = if step == 0 { from.off } else { 0 };
        while let Some(found) = text.get(at..).and_then(|t| t.find(needle)) {
            let start = at.saturating_add(found);
            let end = start.saturating_add(needle.len());
            let sel = Selection { anchor: Pos::new(block, start), focus: Pos::new(block, end) };
            if !taken.iter().any(|t| t.ordered() == sel.ordered()) {
                return Some(sel);
            }
            at = end;
        }
    }
    None
}

fn next_occurrence(s: &mut Session, _: NoParams) -> CmdResult {
    if s.tab.sel.is_collapsed() {
        if let Some(word) = word_at(&s.tab.doc, s.tab.sel.focus) {
            s.tab.sel = word;
        }
        return answer(s);
    }
    let needle = s.selected_text();
    if !needle.contains('\n') {
        let found = find_after(&s.tab.doc, &needle, s.tab.sel.ordered().1, &cursors::all(s));
        if let Some(next) = found {
            cursors::add(s, next)?;
        }
    }
    answer(s)
}

fn clear(s: &mut Session, _: NoParams) -> CmdResult {
    s.tab.others.clear();
    answer(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_found_around_the_caret() {
        let doc = Document::from_text("été, deux_mots!").unwrap();
        let word = |off| word_at(&doc, Pos::new(0, off)).map(|w| (w.anchor.off, w.focus.off));
        assert_eq!(word(2), Some((0, 5)), "inside, past a two-byte letter");
        assert_eq!(word(5), Some((0, 5)), "against its end");
        assert_eq!(word(7), Some((7, 16)));
        assert_eq!(word(6), None, "between a comma and a space");
    }

    #[test]
    fn an_occurrence_is_looked_for_round_the_note() {
        let doc = Document::from_text("ab x ab\nab").unwrap();
        let sel = |b, a, f| Selection { anchor: Pos::new(b, a), focus: Pos::new(b, f) };
        let first = sel(0, 0, 2);
        assert_eq!(find_after(&doc, "ab", Pos::new(0, 2), &[first]), Some(sel(0, 5, 7)));
        assert_eq!(find_after(&doc, "ab", Pos::new(1, 2), &[sel(1, 0, 2), sel(0, 5, 7)]), Some(first), "goes round");
        assert_eq!(find_after(&doc, "ab", Pos::new(0, 7), &[first, sel(0, 5, 7), sel(1, 0, 2)]), None);
    }

    #[test]
    fn a_shorter_line_takes_a_cursor_at_its_end() {
        let doc = Document::from_text("été long\nab").unwrap();
        assert_eq!(same_column(&doc, Pos::new(0, 5), 1), Pos::new(1, 2));
        assert_eq!(same_column(&doc, Pos::new(1, 1), 0), Pos::new(0, 2), "by characters, not bytes");
    }
}
