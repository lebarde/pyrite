//! Visual block mode (`<C-v>`): a rectangle of columns across lines. Its columns are
//! characters (a tab is one, where Vim counts the columns it fills). A line shorter than the
//! block's left column holds none of it; with `$` the block reaches each line's end.

use pyrite_model::{Document, Pos, Result};

use crate::Selection;
use crate::keymap::motion::{column_of, line, line_len};

/// A block: lines `first..=last`, columns `left..=right` (`None`: to each line's end).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Block {
    pub first: usize,
    pub last: usize,
    pub left: usize,
    pub right: Option<usize>,
}

/// The byte offset of character column `col` on `text` (its end for the column just past it).
pub(super) fn offset_at(text: &str, col: usize) -> Option<usize> {
    text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())).nth(col)
}

impl Block {
    /// The block between visual mode's two ends.
    pub fn between(doc: &Document, anchor: Pos, head: Pos, to_end: bool) -> Block {
        let (a, h) = (column_of(doc, anchor), column_of(doc, head));
        Block {
            first: anchor.block.min(head.block),
            last: anchor.block.max(head.block),
            left: a.min(h),
            right: if to_end { None } else { Some(a.max(h)) },
        }
    }

    /// The bytes of the block on line `b`, if the line reaches its left column.
    pub fn piece(&self, doc: &Document, b: usize) -> Option<(usize, usize)> {
        let text = line(doc, b);
        if text.chars().count() <= self.left {
            return None;
        }
        let start = offset_at(text, self.left)?;
        let end = match self.right {
            Some(r) => offset_at(text, r.saturating_add(1)).unwrap_or(text.len()),
            None => text.len(),
        };
        Some((start, end))
    }

    /// The block's text, a line of it per line (empty for a line that doesn't reach it).
    pub fn text(&self, doc: &Document) -> String {
        let pieces: Vec<&str> = (self.first..=self.last)
            .map(|b| self.piece(doc, b).and_then(|(s, e)| line(doc, b).get(s..e)).unwrap_or(""))
            .collect();
        pieces.join("\n")
    }

    /// The block shown: a selection on each of its lines, the one on `head`'s line first (the
    /// main one, with the caret), the others as the editor's other cursors.
    pub fn selections(&self, doc: &Document, head: Pos) -> (Selection, Vec<Selection>) {
        let mut main = Selection::caret(head);
        let mut others = Vec::new();
        for b in self.first..=self.last {
            let (s, e) = self.piece(doc, b).unwrap_or_else(|| {
                let end = line_len(doc, b);
                (end, end)
            });
            let sel = Selection { anchor: Pos::new(b, s), focus: Pos::new(b, e) };
            if b == head.block {
                main = sel;
            } else {
                others.push(sel);
            }
        }
        (main, others)
    }

    /// Change each line's piece with `f` (case, `r`), from the bottom up.
    pub fn map(&self, doc: &mut Document, f: impl Fn(&str) -> String) -> Result<()> {
        for b in (self.first..=self.last).rev() {
            let Some((s, e)) = self.piece(doc, b) else { continue };
            let old = line(doc, b).get(s..e).unwrap_or("").to_string();
            let new = f(&old);
            if new != old {
                doc.delete_range(Pos::new(b, s), Pos::new(b, e))?;
                doc.insert_text(Pos::new(b, s), &new)?;
            }
        }
        Ok(())
    }

    /// Delete the block; the caret on its top left corner.
    pub fn delete(&self, doc: &mut Document) -> Result<Pos> {
        self.map(doc, |_| String::new())?;
        let text = line(doc, self.first);
        let off = offset_at(text, self.left).unwrap_or(text.len());
        Ok(Pos::new(self.first, off))
    }
}

/// Type `text` at character column `col` of the lines `lines` (what `I`, `A` and `c` typed on
/// the block's first line goes on the others). A line too short: skipped, or filled with
/// spaces up to the column when `pad` (`A`, `$A`).
pub(super) fn insert_at_column(
    doc: &mut Document,
    lines: std::ops::RangeInclusive<usize>,
    col: Option<usize>,
    text: &str,
    pad: bool,
) -> Result<()> {
    for b in lines {
        let here = line(doc, b);
        let chars = here.chars().count();
        let at = match col {
            None => here.len(),
            Some(c) if c <= chars => offset_at(here, c).unwrap_or(here.len()),
            Some(c) if pad => {
                let fill = " ".repeat(c - chars);
                doc.insert_text(Pos::new(b, here.len()), &fill)?;
                line_len(doc, b)
            }
            Some(_) => continue,
        };
        doc.insert_text(Pos::new(b, at), text)?;
    }
    Ok(())
}

/// Put a block's lines (`text`, a line of it per line) at character column `col` of the lines
/// from `first` down, filling short lines with spaces and adding lines past the note's end.
/// The caret on the block's top left corner.
pub(super) fn put(doc: &mut Document, first: usize, col: usize, text: &str) -> Result<Pos> {
    for (i, piece) in text.split('\n').enumerate() {
        let b = first + i;
        if b >= doc.blocks.len() {
            let end = doc.end();
            doc.insert_text(end, "\n")?;
        }
        insert_at_column(doc, b..=b, Some(col), piece, true)?;
    }
    let off = offset_at(line(doc, first), col).unwrap_or_else(|| line_len(doc, first));
    Ok(Pos::new(first, off))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(t: &str) -> Document {
        Document::from_text(t).unwrap()
    }

    #[test]
    fn a_block_is_columns_across_lines() {
        let d = doc("abcdef\nab\nabcdef");
        let b = Block::between(&d, Pos::new(0, 1), Pos::new(2, 3), false);
        assert_eq!(b, Block { first: 0, last: 2, left: 1, right: Some(3) });
        assert_eq!(b.text(&d), "bcd\nb\nbcd");
        let to_end = Block::between(&d, Pos::new(0, 4), Pos::new(2, 4), true);
        assert_eq!(to_end.text(&d), "ef\n\nef", "the short line holds none of it");
        let mut d2 = d.clone();
        assert_eq!(b.delete(&mut d2).unwrap(), Pos::new(0, 1));
        assert_eq!(d2.plain_text(), "aef\na\naef");
        let (main, others) = b.selections(&d, Pos::new(2, 3));
        assert_eq!(main, Selection { anchor: Pos::new(2, 1), focus: Pos::new(2, 4) });
        assert_eq!(others.len(), 2);
    }

    #[test]
    fn typing_and_putting_at_a_column() {
        let mut d = doc("abc\na\nabc");
        insert_at_column(&mut d, 1..=2, Some(2), "X", false).unwrap();
        assert_eq!(d.plain_text(), "abc\na\nabXc", "a short line is skipped");
        insert_at_column(&mut d, 0..=1, Some(3), "|", true).unwrap();
        assert_eq!(d.plain_text(), "abc|\na  |\nabXc", "or filled up to the column");
        let mut d = doc("ab\nab");
        assert_eq!(put(&mut d, 0, 1, "X\nY\nZ").unwrap(), Pos::new(0, 1));
        assert_eq!(d.plain_text(), "aXb\naYb\n Z");
    }
}
