//! The way each line of the note goes ([`Document::direction`]): a line without a strong
//! character goes the way of the line before it, so a line's way can depend on every line
//! above it. Worked out for the whole note and kept; an edit works out again only the lines
//! it changed (the way each one has of its own), then carries the ways down again, which is a
//! pass over one flag per line.

use std::sync::Arc;

use pyrite_engine::model::line::{self, Direction};
use pyrite_engine::model::{Block, BlockKind, Document};

#[derive(Default)]
pub(super) struct Ways {
    /// The lines they were worked out from (kept alive: their addresses identify them).
    blocks: Vec<Arc<Block>>,
    /// Each line's own way (its first strong character's).
    own: Vec<Option<Direction>>,
    /// Each line's way, carried from the lines above it.
    carried: Vec<Direction>,
}

impl Ways {
    /// Follow the note to `doc`.
    pub(super) fn follow(&mut self, doc: &Document) {
        let (old, new) = (&self.blocks, &doc.blocks);
        let start = old.iter().zip(new).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        if start == old.len() && start == new.len() {
            return;
        }
        let room = old.len().min(new.len()).saturating_sub(start);
        let end = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let gone = start..old.len().saturating_sub(end);
        let came = new.get(start..new.len().saturating_sub(end)).unwrap_or_default();
        self.own.splice(gone.clone(), came.iter().map(|b| line::direction(&b.text)));
        self.blocks.splice(gone, came.iter().cloned());
        let mut way = Direction::Ltr;
        self.carried = self
            .own
            .iter()
            .map(|d| {
                way = d.unwrap_or(way);
                way
            })
            .collect();
    }

    /// The way line `i` of `doc` shows (the note [`Self::follow`]ed): a code block's lines left
    /// to right.
    pub(super) fn of(&self, doc: &Document, i: usize) -> Direction {
        if doc.blocks.get(i).is_none_or(|b| b.kind == BlockKind::CodeBlock) {
            return Direction::Ltr;
        }
        self.carried.get(i).copied().unwrap_or(Direction::Ltr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn following_edits_gives_the_ways_of_the_whole_note() {
        let mut doc = Document::from_text("abc\n123\nשלום\n456\n```\n789\n```\n").unwrap_or_default();
        let mut w = Ways::default();
        w.follow(&doc);
        let all = |w: &Ways, doc: &Document| {
            let carried: Vec<Direction> = (0..doc.blocks.len()).map(|i| w.of(doc, i)).collect();
            let fresh: Vec<Direction> = (0..doc.blocks.len()).map(|i| doc.direction(i)).collect();
            assert_eq!(carried, fresh);
            carried
        };
        assert_eq!(all(&w, &doc).get(3), Some(&Direction::Rtl));
        // The Hebrew line made Latin: the digits under it turn.
        let _ = doc.insert_text(pyrite_engine::model::Pos::new(2, 0), "x");
        w.follow(&doc);
        assert_eq!(all(&w, &doc).get(3), Some(&Direction::Ltr));
        let _ = doc.insert_text(pyrite_engine::model::Pos::new(0, 0), "שלום\n");
        w.follow(&doc);
        all(&w, &doc);
        let _ = doc.delete_range(pyrite_engine::model::Pos::new(0, 0), pyrite_engine::model::Pos::new(3, 0));
        w.follow(&doc);
        all(&w, &doc);
    }
}
