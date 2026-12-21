//! Several cursors. The tab's [`crate::tabs::Tab::sel`] stays the main one, the one every
//! command and view knows; [`crate::tabs::Tab::others`] holds the rest, in no order.
//!
//! A command says what it does with them ([`Cursors`]). One that acts at each cursor is run
//! once per cursor by `run_each`, from the last in the note to the first: an edit never
//! disturbs what comes before it, and what comes after it, cursors already done, is unchanged
//! too, only moved. So each of those is kept by its distance from the end of the note
//! (`Mark`), which an edit before it can't change. This holds whatever the command does at
//! its own cursor, so commands need not know about any of this.

use pyrite_model::{Document, Pos};
use serde_json::Value;

use crate::options::KeptCursor;
use crate::{CmdResult, CommandSpec, Selection, Session};

/// Most cursors in a note: each costs a full run of the command at each keystroke.
pub const MAX_CURSORS: usize = 256;

/// What a command does with several cursors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursors {
    /// It acts at one place: if it changes the note or moves the caret, only the main cursor
    /// stays.
    #[default]
    One,
    /// It acts at each cursor, as one undo step.
    Each,
    /// It moves the caret: at each cursor while it extends their selections (its `extend`
    /// parameter, Shift) or when the setting says so ([`crate::options::Options::move_all_cursors`]),
    /// else the main cursor only, the others going (owner's request, 2026-11-13: moving the
    /// caret goes back to one cursor).
    EachWhenExtending,
    /// It manages them itself (adding a cursor).
    Keep,
}

/// A position by what follows it: lines after its own, then bytes after it in its line.
#[derive(Clone, Copy)]
pub(crate) struct Mark {
    lines_after: usize,
    bytes_after: usize,
}

impl Mark {
    pub(crate) fn of(doc: &Document, p: Pos) -> Mark {
        let len = doc.block(p.block).map_or(0, |b| b.text.len());
        Mark {
            lines_after: doc.blocks.len().saturating_sub(p.block.saturating_add(1)),
            bytes_after: len.saturating_sub(p.off),
        }
    }

    /// The position in `doc` after an edit that stayed before it.
    pub(crate) fn at(self, doc: &Document) -> Pos {
        let block = doc.blocks.len().saturating_sub(self.lines_after.saturating_add(1));
        let len = doc.block(block).map_or(0, |b| b.text.len());
        doc.clamp(Pos::new(block, len.saturating_sub(self.bytes_after)))
    }
}

/// A cursor while a command runs at each: whether it is the main one.
#[derive(Clone, Copy)]
struct Cursor {
    sel: Selection,
    main: bool,
}

/// Run `spec` at each cursor. A failure at one fails the whole command: [`Session::run`] puts
/// everything back.
pub(crate) fn run_each(s: &mut Session, spec: &CommandSpec, params: &Value) -> CmdResult {
    let mut todo: Vec<Cursor> = std::iter::once(Cursor { sel: s.tab.sel, main: true })
        .chain(s.tab.others.iter().map(|&sel| Cursor { sel, main: false }))
        .collect();
    todo.sort_by_key(|c| std::cmp::Reverse(c.sel.ordered().0));
    let mut done: Vec<Cursor> = Vec::with_capacity(todo.len());
    let mut answer = Value::Null;
    for cursor in todo {
        let marks: Vec<(Mark, Mark)> =
            done.iter().map(|c| (Mark::of(&s.tab.doc, c.sel.anchor), Mark::of(&s.tab.doc, c.sel.focus))).collect();
        s.tab.sel = cursor.sel;
        answer = (spec.run)(s, params)?;
        if spec.mutates {
            // The next cursor's line may be what this edit made it.
            s.tab.doc.ensure_nonempty();
            s.tab.doc.reclassify();
        }
        for (c, (anchor, focus)) in done.iter_mut().zip(marks) {
            c.sel = Selection { anchor: anchor.at(&s.tab.doc), focus: focus.at(&s.tab.doc) };
        }
        done.push(Cursor { sel: s.tab.sel, ..cursor });
    }
    settle(s, done);
    Ok(answer)
}

/// Whether the second, starting no earlier, runs into the first.
fn overlap(a: &Selection, b: &Selection) -> bool {
    let (end, start) = (a.ordered().1, b.ordered().0);
    start < end || (start == end && (a.is_collapsed() || b.is_collapsed()))
}

/// Keep the cursors, those that ran into each other made one.
fn settle(s: &mut Session, mut cursors: Vec<Cursor>) {
    cursors.sort_by_key(|c| c.sel.ordered().0);
    let mut merged: Vec<Cursor> = Vec::with_capacity(cursors.len());
    for c in cursors {
        match merged.last_mut() {
            Some(last) if overlap(&last.sel, &c.sel) => {
                let (start, end) = (last.sel.ordered().0, last.sel.ordered().1.max(c.sel.ordered().1));
                last.sel = Selection { anchor: start, focus: end };
                last.main |= c.main;
            }
            _ => merged.push(c),
        }
    }
    let main = merged.iter().position(|c| c.main).unwrap_or(0);
    let others = merged.iter().enumerate().filter(|(i, _)| *i != main).map(|(_, c)| c.sel);
    s.tab.others = others.collect();
    if let Some(c) = merged.get(main) {
        s.tab.sel = c.sel;
    }
}

/// Every cursor: the main one first.
pub fn all(s: &Session) -> Vec<Selection> {
    std::iter::once(s.tab.sel).chain(s.tab.others.iter().copied()).collect()
}

/// Whether a run of a [`Cursors::EachWhenExtending`] command acts at each cursor: it extends
/// the selections, or the caret keys move every cursor.
pub(crate) fn at_each_when_moving(s: &Session, params: &Value) -> bool {
    s.options.move_all_cursors || params.get("extend").and_then(Value::as_bool) == Some(true)
}

/// Add a cursor at `sel`. The main one, the one left when the others go, is the one the
/// setting keeps ([`KeptCursor`]): the new one (the last placed, by default: the owner's
/// request of 2026-12-14), or still the first placed.
pub(crate) fn add(s: &mut Session, sel: Selection) -> Result<(), crate::CmdError> {
    if s.tab.others.len().saturating_add(1) >= MAX_CURSORS {
        return Err(crate::CmdError::Failed(format!("at most {MAX_CURSORS} cursors")));
    }
    let last = s.options.kept_cursor == KeptCursor::Last;
    let cursors = std::iter::once(Cursor { sel: s.tab.sel, main: !last })
        .chain(s.tab.others.iter().map(|&sel| Cursor { sel, main: false }))
        .chain(std::iter::once(Cursor { sel, main: last }))
        .collect();
    settle(s, cursors);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        Document::from_text(text).unwrap()
    }

    #[test]
    fn a_mark_survives_any_edit_before_it() {
        let mut d = doc("one\ntwo three");
        let at = Pos::new(1, 4);
        let m = Mark::of(&d, at);
        d.insert_text(Pos::new(0, 3), "\nnew line\n!").unwrap();
        assert_eq!(m.at(&d), Pos::new(3, 4), "{}", d.plain_text());
        d.delete_range(Pos::new(0, 0), Pos::new(1, 0)).unwrap();
        let p = m.at(&d);
        assert_eq!(d.block(p.block).map(|b| b.text.get(p.off..).unwrap_or("").to_string()), Some("three".into()));
    }

    #[test]
    fn cursors_that_meet_become_one() {
        let caret = |b, o| Selection::caret(Pos::new(b, o));
        let span =
            |a: (usize, usize), f: (usize, usize)| Selection { anchor: Pos::new(a.0, a.1), focus: Pos::new(f.0, f.1) };
        assert!(overlap(&caret(0, 1), &caret(0, 1)));
        assert!(!overlap(&caret(0, 1), &caret(0, 2)));
        assert!(overlap(&span((0, 0), (0, 3)), &span((0, 2), (0, 5))));
        assert!(overlap(&span((0, 0), (0, 3)), &caret(0, 3)));
        assert!(!overlap(&span((0, 0), (0, 3)), &span((0, 3), (0, 5))), "side by side, they stay two");
    }
}
