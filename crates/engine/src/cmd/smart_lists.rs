//! Numbered lists keep counting: after a line is added, removed or moved between levels, the
//! items of its list are numbered again from the list's first. Only a change of its lines
//! renumbers: a number typed by hand stays until then.
//!
//! And how the lines of a list hang together, quoted or not: which item a line goes on with,
//! what is under an item and goes along with it, whether it can go a level deeper.

use pyrite_model::{BlockKind, Document, Pos, line};

use crate::{CmdError, Session};

fn list_indent(doc: &Document, i: usize) -> Option<usize> {
    let b = doc.block(i)?;
    b.kind.is_list_item().then(|| line::indent_columns(&b.text))
}

/// The list's first item at the level of `line`.
fn first_of_level(doc: &Document, line: usize, level: usize) -> usize {
    let mut first = line;
    let mut at = line;
    while let Some(up) = at.checked_sub(1) {
        match list_indent(doc, up) {
            Some(i) if i == level => first = up,
            Some(i) if i > level => {}
            _ => break,
        }
        at = up;
    }
    first
}

/// Digits at the start of a numbered item's marker: their range in the line.
fn number_range(text: &str) -> Option<std::ops::Range<usize>> {
    let start = line::indent_len(text);
    let digits = text.get(start..)?.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| start..start.saturating_add(digits))
}

pub(crate) fn number_of(doc: &Document, i: usize) -> Option<u64> {
    let b = doc.block(i).filter(|b| b.kind == BlockKind::ListNumbered)?;
    b.text.get(number_range(&b.text)?)?.parse().ok()
}

fn write_number(s: &mut Session, i: usize, n: u64) -> Result<(), CmdError> {
    let Some(range) = s.tab.doc.block(i).and_then(|b| number_range(&b.text)) else { return Ok(()) };
    let new = n.to_string();
    s.tab.doc.delete_range(Pos::new(i, range.start), Pos::new(i, range.end))?;
    s.tab.doc.insert_text(Pos::new(i, range.start), &new)?;
    let old_len = range.len();
    for p in [&mut s.tab.sel.anchor, &mut s.tab.sel.focus] {
        if p.block == i && p.off >= range.end {
            p.off = p.off.saturating_sub(old_len).saturating_add(new.len());
        }
    }
    Ok(())
}

/// Number again the list `line` is in, at its level. `start`: the number of the list's first
/// item, if `line` just became that one; it keeps its own else.
pub(crate) fn renumber(s: &mut Session, line: usize, start: Option<u64>) -> Result<(), CmdError> {
    if !s.options.smart_lists {
        return Ok(());
    }
    let Some(level) = list_indent(&s.tab.doc, line) else { return Ok(()) };
    let first = first_of_level(&s.tab.doc, line, level);
    let start = start.filter(|_| first == line).or_else(|| number_of(&s.tab.doc, first)).unwrap_or(1);
    let mut next = start;
    let mut at = first;
    while let Some(indent) = list_indent(&s.tab.doc, at) {
        if indent < level {
            break;
        }
        if indent == level {
            if number_of(&s.tab.doc, at).is_none() {
                break;
            }
            if number_of(&s.tab.doc, at) != Some(next) {
                write_number(s, at, next)?;
            }
            next = next.saturating_add(1);
        }
        at = at.saturating_add(1);
    }
    Ok(())
}

/// A line outside code, cut after its quote marks, and how far what follows them is indented.
fn unquoted(doc: &Document, i: usize) -> Option<(&str, &str, usize)> {
    let b = doc.block(i).filter(|b| b.kind != BlockKind::CodeBlock)?;
    let (quotes, inner) = line::split_quotes(&b.text);
    Some((quotes, inner, line::indent_columns(inner)))
}

/// The level of the item at `i`, in a quote too; `None` when it isn't one.
pub(crate) fn item_level(doc: &Document, i: usize) -> Option<usize> {
    let (_, inner, columns) = unquoted(doc, i)?;
    line::classify(inner).kind.is_list_item().then_some(columns)
}

/// The item above `line` that `line` would be next to or under, going up over what is deeper:
/// its level. `None` at the start of a list.
fn level_above(doc: &Document, line: usize, level: usize) -> Option<usize> {
    // Text not indented still goes on with the item over it, until a blank line.
    let mut lazy = false;
    for i in (0..line).rev() {
        let (_, inner, columns) = unquoted(doc, i)?;
        if inner.trim().is_empty() {
            if lazy {
                return None;
            }
            continue;
        }
        let kind = line::classify(inner).kind;
        if !kind.is_list_item() {
            if kind.heading_level().is_some() {
                return None;
            }
            lazy |= columns == 0;
        } else if columns <= level {
            return Some(columns);
        }
    }
    None
}

/// Whether the item at `line` is under another.
pub(crate) fn is_nested(doc: &Document, line: usize) -> bool {
    item_level(doc, line).is_some_and(|level| level > 0 && level_above(doc, line, level.saturating_sub(1)).is_some())
}

/// Whether the item at `line` can go a level deeper: under the item before it, at its level.
/// The first one of a list, or of an item's own, has none to go under.
pub(crate) fn can_deepen(doc: &Document, line: usize) -> bool {
    item_level(doc, line).is_some_and(|level| level_above(doc, line, level) == Some(level))
}

/// The end of what goes along with the item at `line`: its other lines and the items under it,
/// all indented deeper, over blank lines.
pub(crate) fn end_of_item(doc: &Document, line: usize) -> usize {
    let after = line.saturating_add(1);
    let Some((quotes, _, level)) = unquoted(doc, line).filter(|_| item_level(doc, line).is_some()) else {
        return after;
    };
    let mut end = after;
    for (i, b) in doc.blocks.iter().enumerate().skip(after) {
        let (q, inner) = if quotes.is_empty() { ("", b.text.as_str()) } else { line::split_quotes(&b.text) };
        if inner.trim().is_empty() {
            continue;
        }
        if q.trim_end() != quotes.trim_end() || line::indent_columns(inner) <= level {
            break;
        }
        end = i.saturating_add(1);
    }
    end
}

/// The first item under the one at `line`, when it comes right after its text.
pub(crate) fn first_child(doc: &Document, line: usize) -> Option<&str> {
    let level = item_level(doc, line)?;
    let next = (line.saturating_add(1)..doc.blocks.len())
        .find(|i| doc.block(*i).is_some_and(|b| !b.text.trim().is_empty()))?;
    item_level(doc, next).filter(|l| *l > level)?;
    doc.block(next).map(|b| b.text.as_str())
}

/// The item whose text the line at `line` goes on with: indented up to that text at least.
pub(crate) fn item_continued(doc: &Document, line: usize) -> Option<usize> {
    let (quotes, _, own) = unquoted(doc, line)?;
    if own == 0 || !quotes.is_empty() || item_level(doc, line).is_some() {
        return None;
    }
    for i in (0..line).rev() {
        let (_, inner, columns) = unquoted(doc, i)?;
        if inner.trim().is_empty() || columns == 0 && item_level(doc, i).is_none() {
            return None;
        }
        if item_level(doc, i).is_some() {
            let digits = inner.trim_start().bytes().take_while(u8::is_ascii_digit).count();
            // The marker (`-` or `12.`) and the space after it.
            let text = columns.saturating_add(digits).saturating_add(2);
            if own >= text {
                return Some(i);
            }
        }
    }
    None
}
