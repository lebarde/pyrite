//! Obsidian 1.14's coloured highlights (`format.highlightColor`), as observed in 1.14.5: an
//! emoji right after the opening `==` gives a highlight its colour (`==🔵words==`, the six of
//! [`HIGHLIGHT_COLORS`]). The command wraps the selection, or the word at the caret; inside a
//! highlight, it gives it that colour, or takes the highlight off when it already has it.

use pyrite_model::Pos;
use pyrite_render::inline::{HIGHLIGHT_COLORS, highlight_color};
use serde_json::json;

use super::format::{enclosing_pair, word_at, wrapped_exact};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

/// A highlight's markers.
const MARK: &str = "==";

crate::choice! {
    /// A highlight's colour.
    pub enum Color {
        Blue = "blue",
        Green = "green",
        Yellow = "yellow",
        Red = "red",
        Orange = "orange",
        Purple = "purple",
    }
}

params! {
    pub struct Colored {
        /// Without it, the colours to choose from.
        color: Option<Color>,
    }
}

/// The colours' names, as the window shows them (translated there), in the order of
/// [`HIGHLIGHT_COLORS`].
const NAMES: [&str; 6] = ["Blue", "Green", "Yellow", "Red", "Orange", "Purple"];

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.highlightColor", "Highlight in Colour", "Home › Font", highlight_in)
            .note("Obsidian 1.14's coloured highlight, `==🔵words==`: wraps the selection or the caret's word; inside a highlight, gives it the colour, or takes the highlight off when it has it already")
            .shows(crate::shows::Shows::Picks("color", crate::shows::List::Colors))
            .example(r#"{"color": "blue"}"#),
    ]
}

/// The emoji that names `color`.
fn emoji(color: Color) -> char {
    HIGHLIGHT_COLORS.iter().find(|(_, name)| *name == color.as_str()).map_or('🟡', |(e, _)| *e)
}

/// The highlight the selection `a..b` is in, or is: where its opening `==` and its closing
/// one start.
fn around(text: &str, a: usize, b: usize) -> Option<(usize, usize)> {
    if a < b && wrapped_exact(text, a, b, MARK) {
        return Some((a, b.saturating_sub(MARK.len())));
    }
    enclosing_pair(text, a, b, MARK).filter(|(open, close)| open.saturating_add(MARK.len()) <= a && b <= *close)
}

fn highlight_in(s: &mut Session, v: Colored) -> CmdResult {
    let Some(color) = v.color else {
        let ids: Vec<&str> = HIGHLIGHT_COLORS.iter().map(|(_, id)| *id).collect();
        return Ok(json!({"colors": ids, "labels": NAMES}));
    };
    let (a, b) = s.tab.sel.ordered();
    if a.block != b.block {
        return Err(CmdError::Params("a highlight stays inside one paragraph".into()));
    }
    let line = a.block;
    let text = s.tab.doc.block(line).map(|blk| blk.text.clone()).unwrap_or_default();
    if !text.is_char_boundary(a.off) || !text.is_char_boundary(b.off) {
        return Err(CmdError::Params("the selection is inside a character".into()));
    }
    let want = emoji(color);
    let wanted = want.to_string();
    let answer = |on: bool| json!({"color": color.as_str(), "value": on});
    let Some((open, close)) = around(&text, a.off, b.off) else {
        return wrap(s, line, &text, a.off, b.off, &wanted).map(|()| answer(true));
    };
    let content = open.saturating_add(MARK.len());
    let place = |s: &mut Session, shift: &dyn Fn(usize) -> usize| {
        let sel = s.tab.sel;
        s.tab.sel =
            Selection { anchor: Pos::new(line, shift(sel.anchor.off)), focus: Pos::new(line, shift(sel.focus.off)) };
    };
    match highlight_color(&text, content) {
        // The same colour: the highlight comes off, its colour with it.
        Some((i, len)) if HIGHLIGHT_COLORS.get(i).is_some_and(|(e, _)| *e == want) => {
            let opening = content.saturating_add(len);
            s.tab.doc.delete_range(Pos::new(line, close), Pos::new(line, close.saturating_add(MARK.len())))?;
            s.tab.doc.delete_range(Pos::new(line, open), Pos::new(line, opening))?;
            let gone = opening.saturating_sub(open);
            place(s, &|off| match off {
                o if o <= open => o,
                o if o <= opening => open,
                o if o <= close => o.saturating_sub(gone),
                o if o <= close.saturating_add(MARK.len()) => close.saturating_sub(gone),
                o => o.saturating_sub(gone.saturating_add(MARK.len())),
            });
            Ok(answer(false))
        }
        // Another colour: this one takes its place.
        Some((_, len)) => {
            s.tab.doc.delete_range(Pos::new(line, content), Pos::new(line, content.saturating_add(len)))?;
            s.tab.doc.insert_text(Pos::new(line, content), &wanted)?;
            place(s, &|off| if off > content { off.saturating_sub(len).saturating_add(wanted.len()) } else { off });
            Ok(answer(true))
        }
        // A plain highlight: it takes the colour.
        None => {
            s.tab.doc.insert_text(Pos::new(line, content), &wanted)?;
            place(s, &|off| if off >= content { off.saturating_add(wanted.len()) } else { off });
            Ok(answer(true))
        }
    }
}

/// Highlight `a..b` of line `line` in colour (`mark`, its emoji): the selection, else the
/// caret's word (the caret staying on its letter, or after the highlight at the word's end),
/// else an empty highlight with the caret in it.
fn wrap(s: &mut Session, line: usize, text: &str, a: usize, b: usize, mark: &str) -> Result<(), CmdError> {
    let opening = MARK.len().saturating_add(mark.len());
    let (start, end, caret) = match (a < b, word_at(text, a)) {
        (true, _) => (a, b, None),
        (false, Some((start, end))) => (start, end, Some(a)),
        (false, None) => (a, a, Some(a)),
    };
    s.tab.doc.insert_text(Pos::new(line, end), MARK)?;
    s.tab.doc.insert_text(Pos::new(line, start), &format!("{MARK}{mark}"))?;
    let after = end.saturating_add(opening).saturating_add(MARK.len());
    s.tab.sel = match caret {
        // The selection keeps the highlight, its marks included, as a style's wrap does.
        None => Selection { anchor: Pos::new(line, start), focus: Pos::new(line, after) },
        Some(c) if c == end && start < end => Selection::caret(Pos::new(line, after)),
        Some(c) => Selection::caret(Pos::new(line, c.saturating_add(opening))),
    };
    Ok(())
}
