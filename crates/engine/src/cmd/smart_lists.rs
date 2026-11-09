//! Numbered lists keep counting: after a line is added, removed or moved between levels, the
//! items of its list are numbered again from the list's first. Only what the setting's commands
//! do renumbers: a number typed by hand stays until then.

use pyrite_model::{BlockKind, Document, Pos, line};

use crate::{CmdError, Session};

fn list_indent(doc: &Document, i: usize) -> Option<usize> {
    let b = doc.block(i)?;
    matches!(b.kind, BlockKind::ListBullet | BlockKind::ListNumbered | BlockKind::ListTask { .. })
        .then(|| indent_columns(&b.text))
}

/// A line's indent, a tab counted as more than any run of spaces under it would be.
fn indent_columns(text: &str) -> usize {
    text.bytes().take_while(|b| *b == b' ' || *b == b'\t').map(|b| if b == b'\t' { 4 } else { 1 }).sum()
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

fn number_of(doc: &Document, i: usize) -> Option<u64> {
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

/// Number again the list `line` is in, at its level. `fresh`: the line just started that level,
/// which then counts from 1.
pub(crate) fn renumber(s: &mut Session, line: usize, fresh: bool) -> Result<(), CmdError> {
    if !s.options.smart_lists {
        return Ok(());
    }
    let Some(level) = list_indent(&s.tab.doc, line) else { return Ok(()) };
    let first = first_of_level(&s.tab.doc, line, level);
    let start = if fresh && first == line { 1 } else { number_of(&s.tab.doc, first).unwrap_or(1) };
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
