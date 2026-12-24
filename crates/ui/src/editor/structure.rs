//! What each line of a note is, before it is laid out: a row of a table, a line of a code
//! block, a callout, a `$$` block or a Mermaid fence, hidden under a folded heading; and in
//! Reading view the order the lines show in (footnote definitions gathered at the end).
//!
//! Finding this needs the whole note (a fence opened at the top changes every line below), so
//! it is computed once per version of the note and kept: [`Structure::current`] tells whether
//! the note is still the one it was made from by comparing the blocks' addresses, a fast pass
//! over one pointer per line. The structure holds the blocks it was made from, so an address
//! can't be reused by a new block while it is kept.
//!
//! What depends on the selection (a callout, a table, a formula or a diagram shows as source
//! while the selection touches it) is not kept: [`Structure::line`] works it out for one line
//! when that line is placed.

use std::ops::Range;
use std::sync::Arc;

use pyrite_engine::Selection;
use pyrite_engine::model::{Block, BlockKind, Document};
use pyrite_engine::render::footnote::{self, Footnotes};
use pyrite_engine::render::{Mode, callout, code, math, mermaid, table};

use super::layout::{Kind, folded_blocks};

/// One shown place of the note, in the order lines show: a block, and whether it is a
/// footnote definition gathered at the end (Reading view).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) block: usize,
    pub(super) at_end: bool,
}

/// The note's structure, for one version of it and one view mode.
pub(super) struct Structure {
    mode: Mode,
    /// Which modules draw which blocks (by [`pyrite_engine::Session::plugins`]'s version): turned on or off, a block
    /// is drawn or is code again.
    drawn_by: u64,
    /// The blocks it was made from (kept alive: their addresses identify them).
    blocks: Vec<Arc<Block>>,
    /// The lines in the order they show.
    pub(super) entries: Vec<Entry>,
    /// Each block's place in `entries`.
    entry_of: Vec<usize>,
    /// The entry the footnotes' rule goes above (Reading view, when some are gathered).
    pub(super) rule_at: Option<usize>,
    /// Hidden under a folded heading.
    folded: Vec<bool>,
    /// Some line is folded (changes then always make the structure again).
    any_folded: bool,
    tables: Vec<table::Table>,
    row_of: Vec<Option<(u32, table::Role)>>,
    code: Vec<Option<code::CodeLine>>,
    callouts: Vec<callout::Callout>,
    callout_of: Vec<Option<u32>>,
    /// The `$$` blocks and a hash of each one's TeX.
    maths: Vec<(math::MathBlock, u64)>,
    math_of: Vec<Option<u32>>,
    /// The code blocks (Reading view, Live Preview): their ``` fences are hidden, in Live
    /// Preview while the selection is outside the block; and each line's block.
    code_blocks: Vec<pyrite_engine::model::line::Fence>,
    code_block_of: Vec<Option<u32>>,
    fences: Vec<mermaid::Fence>,
    fence_of: Vec<Option<u32>>,
    /// Reading view: the footnotes, numbered.
    pub(super) notes: Option<Footnotes>,
}

/// What one line is, with the selection taken into account.
pub(super) struct LineInfo {
    /// Not shown (folded heading, folded callout's body, a rendered formula's or diagram's
    /// other lines, a code fence in Reading view).
    pub(super) hidden: bool,
    pub(super) kind: Kind,
    /// Shown as source (the selection is in it).
    pub(super) active: bool,
    /// A table's row: the table's index.
    pub(super) table: Option<usize>,
    /// The first line of a Mermaid fence shown as its diagram: the fence's index.
    pub(super) diagram: Option<usize>,
    /// The last line of a Mermaid fence being edited (Live Preview): the fence's index; its
    /// diagram shows under the line, as a `$$` block's formula does.
    pub(super) diagram_under: Option<usize>,
    /// A `$$` block's line: the block's index.
    pub(super) math: Option<usize>,
    /// A code block's first line shown without its fences: the language its fence names.
    pub(super) code_label: Option<String>,
}

/// `Some(i)` as the `u32` the structure stores (a note has at most a million blocks).
fn small(i: usize) -> Option<u32> {
    u32::try_from(i).ok()
}

fn mark<T: Copy>(slots: &mut [Option<T>], range: Range<usize>, value: T) {
    for b in range {
        if let Some(s) = slots.get_mut(b) {
            *s = Some(value);
        }
    }
}

impl Structure {
    #[cfg(test)]
    pub(super) fn new(doc: &Document, mode: Mode) -> Structure {
        Structure::with_modules(doc, mode, 0, |_| false)
    }

    /// The structure of `doc`, where `extends` says which blocks a module draws, as the modules
    /// were at the version `drawn_by`.
    pub(super) fn with_modules(doc: &Document, mode: Mode, drawn_by: u64, extends: impl Fn(&str) -> bool) -> Structure {
        let n = doc.blocks.len();
        let tables = table::tables(doc);
        let mut row_of = vec![None; n];
        for (ti, t) in tables.iter().enumerate() {
            for b in t.blocks.clone() {
                if let (Some(slot), Some(role), Some(ti)) = (row_of.get_mut(b), t.role(b), small(ti)) {
                    *slot = Some((ti, role));
                }
            }
        }
        let callouts = callout::callouts(doc);
        let mut callout_of = vec![None; n];
        for (k, c) in callouts.iter().enumerate() {
            if let Some(k) = small(k) {
                mark(&mut callout_of, c.blocks.clone(), k);
            }
        }
        let maths: Vec<(math::MathBlock, u64)> = math::blocks(doc)
            .into_iter()
            .map(|m| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                m.tex.hash(&mut h);
                let hash = h.finish();
                (m, hash)
            })
            .collect();
        let mut math_of = vec![None; n];
        for (k, (m, _)) in maths.iter().enumerate() {
            if let Some(k) = small(k) {
                mark(&mut math_of, m.blocks.clone(), k);
            }
        }
        let fences = if mode == Mode::Source { Vec::new() } else { mermaid::drawn_fences(doc, extends) };
        let mut fence_of = vec![None; n];
        for (k, f) in fences.iter().enumerate() {
            if let Some(k) = small(k) {
                mark(&mut fence_of, f.blocks.clone(), k);
            }
        }
        let code_blocks = if mode == Mode::Source { Vec::new() } else { doc.fences() };
        let mut code_block_of = vec![None; n];
        for (k, f) in code_blocks.iter().enumerate() {
            if let Some(k) = small(k) {
                mark(&mut code_block_of, f.lines.clone(), k);
            }
        }
        // Reading view: footnotes numbered, their definitions gathered at the end of the note
        // under a rule, in the order of their first reference.
        let notes = (mode == Mode::Reading).then(|| footnote::footnotes(doc)).filter(|n| !n.def_lines.is_empty());
        let mut entries: Vec<Entry> = (0..n)
            .filter(|i| !notes.as_ref().is_some_and(|f| f.is_def(*i)))
            .map(|block| Entry { block, at_end: false })
            .collect();
        let gathered: Vec<Entry> = notes
            .as_ref()
            .map_or(Vec::new(), |f| f.notes.iter().map(|x| Entry { block: x.def, at_end: true }).collect());
        let rule_at = (!gathered.is_empty()).then_some(entries.len());
        entries.extend(gathered);
        let mut entry_of = vec![usize::MAX; n];
        for (k, e) in entries.iter().enumerate() {
            if let Some(slot) = entry_of.get_mut(e.block) {
                *slot = k;
            }
        }
        Structure {
            mode,
            drawn_by,
            blocks: doc.blocks.clone(),
            entries,
            entry_of,
            rule_at,
            any_folded: doc.blocks.iter().any(|b| b.folded),
            folded: folded_blocks(doc),
            tables,
            row_of,
            code: code::lines(doc),
            callouts,
            callout_of,
            maths,
            math_of,
            code_blocks,
            code_block_of,
            fences,
            fence_of,
            notes,
        }
    }

    /// Made from this very note (the same blocks, unchanged) for this mode.
    pub(super) fn current(&self, doc: &Document, mode: Mode) -> bool {
        self.mode == mode
            && self.blocks.len() == doc.blocks.len()
            && self.blocks.iter().zip(&doc.blocks).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Follow a change that can't change the structure: plain lines edited, added or removed
    /// among plain lines (typing in a paragraph, Enter, Backspace at a line's start: the usual
    /// edits cost no new structure; the structures after the change only move). Returns
    /// whether the structure is now the note's.
    pub(super) fn follow(&mut self, doc: &Document, mode: Mode) -> bool {
        // Gathered footnotes reorder the lines; a folded heading hides the lines after it.
        if self.mode != mode || self.notes.is_some() || self.any_folded {
            return false;
        }
        let (old, new) = (&self.blocks, &doc.blocks);
        let start = old.iter().zip(new).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let room = old.len().min(new.len()) - start;
        let end = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let (gone, came) = (start..old.len() - end, start..new.len() - end);
        if gone.is_empty() && came.is_empty() {
            return true;
        }
        let inert = |i: usize| {
            self.code.get(i).copied().flatten().is_none()
                && self.callout_of.get(i).copied().flatten().is_none()
                && self.math_of.get(i).copied().flatten().is_none()
                && self.row_of.get(i).copied().flatten().is_none()
                && self.fence_of.get(i).copied().flatten().is_none()
                && self.code_block_of.get(i).copied().flatten().is_none()
        };
        let still = |b: &Arc<Block>| plain(b) && !b.folded;
        let Some(added) = new.get(came.clone()) else { return false };
        if !(gone.clone().all(|i| inert(i) && old.get(i).is_some_and(still)) && added.iter().all(still)) {
            return false;
        }
        // Lines only added could cut a structure in two, lines only removed join two: then the
        // lines around must take no part in one either.
        let around = (start == 0 || inert(start - 1)) && (gone.end >= old.len() || inert(gone.end));
        if (gone.is_empty() || came.is_empty()) && !around {
            return false;
        }
        // The lines change places: the structures after them move by the difference.
        let added: Vec<Arc<Block>> = added.to_vec();
        let (n_gone, n_came) = (gone.len(), added.len());
        let shift = |r: &mut Range<usize>| {
            if r.start >= gone.end {
                *r = r.start - n_gone + n_came..r.end - n_gone + n_came;
            }
        };
        self.tables.iter_mut().for_each(|t| shift(&mut t.blocks));
        self.callouts.iter_mut().for_each(|c| shift(&mut c.blocks));
        self.maths.iter_mut().for_each(|(m, _)| shift(&mut m.blocks));
        for f in &mut self.fences {
            shift(&mut f.blocks);
            shift(&mut f.body);
        }
        self.blocks.splice(gone.clone(), added);
        self.folded.splice(gone.clone(), std::iter::repeat_n(false, n_came));
        self.row_of.splice(gone.clone(), std::iter::repeat_n(None, n_came));
        self.code.splice(gone.clone(), std::iter::repeat_n(None, n_came));
        self.callout_of.splice(gone.clone(), std::iter::repeat_n(None, n_came));
        self.math_of.splice(gone.clone(), std::iter::repeat_n(None, n_came));
        self.fence_of.splice(gone.clone(), std::iter::repeat_n(None, n_came));
        self.code_blocks.iter_mut().for_each(|f| shift(&mut f.lines));
        if !self.code_block_of.is_empty() {
            self.code_block_of.splice(gone, std::iter::repeat_n(None, n_came));
        }
        // Without gathered footnotes, the lines show in their order.
        let n = self.blocks.len();
        self.entries = (0..n).map(|block| Entry { block, at_end: false }).collect();
        self.entry_of = (0..n).collect();
        true
    }

    /// The blocks it was made from, by address (what tells two versions of a note apart).
    pub(super) fn ids(&self) -> impl Iterator<Item = usize> + '_ {
        self.entries.iter().map(|e| {
            let addr = self.blocks.get(e.block).map_or(0, |b| Arc::as_ptr(b) as usize);
            // Blocks are aligned: the low bit is free to tell a gathered definition apart.
            addr | usize::from(e.at_end)
        })
    }

    /// The entry showing block `b` (`None` when it isn't shown on its own).
    pub(super) fn entry_of(&self, b: usize) -> Option<usize> {
        self.entry_of.get(b).copied().filter(|k| *k != usize::MAX)
    }

    pub(super) fn table(&self, t: usize) -> Option<&table::Table> {
        self.tables.get(t)
    }

    /// Whether the selection touches `blocks` (they show as source then).
    fn touched(blocks: &Range<usize>, sel: Selection) -> bool {
        let (a, b) = sel.ordered();
        blocks.start <= b.block && a.block < blocks.end
    }

    /// Whether table `t` shows as source (the selection is in it, outside Reading view).
    pub(super) fn table_active(&self, t: usize, sel: Selection, live: bool) -> bool {
        live && self.mode != Mode::Reading && self.tables.get(t).is_some_and(|t| Self::touched(&t.blocks, sel))
    }

    /// A `$$` block's TeX.
    pub(super) fn tex(&self, k: usize) -> &str {
        self.maths.get(k).map_or("", |(m, _)| m.tex.as_str())
    }

    /// A drawn fence's source, and what it holds.
    pub(super) fn drawn_source(&self, k: usize, doc: &Document) -> Option<(mermaid::FenceKind, String)> {
        self.fences.get(k).map(|f| (f.kind, f.source(doc)))
    }

    /// What a drawn fence's first line says: its language, and what follows.
    pub(super) fn drawn_info(&self, k: usize, doc: &Document) -> String {
        let open = self.fences.get(k).and_then(|f| doc.block(f.blocks.start));
        open.map_or(String::new(), |b| mermaid::fence_info(&b.text).to_string())
    }

    /// The modules that were on when it was made.
    pub(super) fn drawn_by(&self) -> u64 {
        self.drawn_by
    }

    /// What entry `e` is, with selection `sel` (`live`: the active pane, whose selection
    /// shows lines as source).
    pub(super) fn line(&self, doc: &Document, e: Entry, sel: Selection, live: bool) -> LineInfo {
        let (i, mode) = (e.block, self.mode);
        let (sel_a, sel_b) = sel.ordered();
        let mut kind = Kind::Line;
        let mut body_hidden = false;
        let mut code_label = None;
        // A code block shows its code, not its ``` fences: in Reading view, and in Live Preview
        // while the selection is outside it. Its first line shown then names its language.
        if let Some(f) = self.code_block_of.get(i).copied().flatten().and_then(|k| self.code_blocks.get(k as usize)) {
            let touched = live && mode == Mode::LivePreview && Self::touched(&f.lines, sel);
            if i == f.open() || f.close() == Some(i) {
                body_hidden = !touched;
            } else {
                let last_code = f.close().unwrap_or(f.lines.end).saturating_sub(1);
                let (first, last) = (!touched && i == f.open().saturating_add(1), !touched && i == last_code);
                kind = Kind::Code { line: self.code.get(i).copied().flatten(), first, last };
                if first {
                    code_label = doc.block(f.open()).and_then(|b| fence_language(&b.text));
                }
            }
        } else if let Some(c) = self.code.get(i).copied().flatten() {
            kind = Kind::Code { line: Some(c), first: false, last: false };
        }
        let mut math_active = None;
        let mut math = None;
        let mut in_callout = None;
        // A callout knows its type and whether a line is its first. A folded one (`[!type]-`,
        // or one the reader folded: `format.toggleCalloutFold`) shows only its title while the
        // selection is outside it.
        if let Some(c) = self.callout_of.get(i).copied().flatten().and_then(|k| self.callouts.get(k as usize)) {
            let touched = live && Self::touched(&c.blocks, sel);
            let flipped = doc.block(c.blocks.start).is_some_and(|b| b.folded);
            let shows_folded = c.fold.is_some() && (c.fold == Some('-')) != flipped;
            let fold = shows_folded && mode != Mode::Source && !touched;
            let first = i == c.blocks.start;
            // The last line shown: the title of a folded one.
            let last = if fold { first } else { i.saturating_add(1) == c.blocks.end };
            kind = Kind::Callout { kind: c.kind, title: first, last, folded: first && fold };
            in_callout = Some(c.kind);
            body_hidden = fold && !first;
        }
        // A `$$` block shows as source while the selection touches it; rendered, its first
        // line shows the formula and the others are hidden.
        if let Some(k) = self.math_of.get(i).copied().flatten() {
            let k = k as usize;
            if let Some((m, hash)) = self.maths.get(k) {
                let touched = live && mode != Mode::Reading && Self::touched(&m.blocks, sel);
                let first = i == m.blocks.start;
                let preview = touched && mode == Mode::LivePreview && i.saturating_add(1) == m.blocks.end;
                kind = Kind::Math { first, active: touched, hash: *hash, callout: in_callout, preview };
                // (A folded callout keeps its formula hidden.)
                body_hidden |= mode != Mode::Source && !touched && !first;
                math_active = Some(touched);
                math = Some(k);
            }
        }
        // A Mermaid fence shows as its diagram (on its first line) unless the selection touches
        // it in Live Preview: its source shows then, the diagram under its last line.
        let mut diagram = None;
        let mut diagram_under = None;
        if let Some(k) = self.fence_of.get(i).copied().flatten() {
            let k = k as usize;
            if let Some(f) = self.fences.get(k) {
                let touched = live && mode != Mode::Reading && Self::touched(&f.blocks, sel);
                if !touched {
                    body_hidden = i != f.blocks.start;
                    diagram = (i == f.blocks.start && !e.at_end).then_some(k);
                } else if i.saturating_add(1) == f.blocks.end && !e.at_end {
                    diagram_under = Some(k);
                }
            }
        }
        let hidden = !e.at_end && (self.folded.get(i).copied().unwrap_or(false) || body_hidden);
        let table = self.row_of.get(i).copied().flatten().filter(|_| !e.at_end);
        let in_sel = live && mode != Mode::Reading && i >= sel_a.block && i <= sel_b.block;
        let (kind, active) = match table {
            // Live Preview keeps a table rendered while it is edited, as a table.
            Some((t, role)) => (Kind::Row(role), mode != Mode::LivePreview && self.table_active(t as usize, sel, live)),
            None if e.at_end => (Kind::Footnote, false),
            None if diagram.is_some() => (Kind::Diagram(false), false),
            None => (kind, math_active.unwrap_or(in_sel)),
        };
        LineInfo {
            hidden,
            kind,
            active,
            table: table.map(|(t, _)| t as usize),
            diagram,
            diagram_under,
            math: math.filter(|_| !e.at_end),
            code_label: code_label.filter(|_| !hidden),
        }
    }
}

/// The language a code fence names (` ```rust `, `~~~ python {x}`): its info string's first
/// word, if any.
fn fence_language(fence: &str) -> Option<String> {
    let info = fence.trim_start().trim_start_matches(['`', '~']).trim();
    info.split_whitespace().next().filter(|w| !w.is_empty()).map(str::to_string)
}

/// A line that takes no part in the structure: a paragraph, a list item or a heading (while
/// no heading is folded: `follow` checks), not a quote (callouts), a table row, a fence, a `$$`
/// or a footnote. Editing it changes nothing for the lines around.
fn plain(b: &Block) -> bool {
    let t = b.text.trim_start();
    let kind = matches!(b.kind, BlockKind::Normal | BlockKind::ListBullet | BlockKind::ListNumbered)
        || matches!(b.kind, BlockKind::ListTask { .. })
        || b.kind.heading_level().is_some();
    kind && !t.starts_with(['>', '|', '`', '~', '$', '['])
        && !["|", "$$", "```", "~~~", "[^"].iter().any(|m| t.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_engine::model::Pos;

    const NOTE: &str = "# Title\nplain words\n> [!note]- Folded\n> inside\n| a | b |\n|---|---|\n| 1 | 2 |\n$$\nx^2\n$$\n```rust\nlet a = 1;\n```\nafter\n";

    fn same(a: &Structure, b: &Structure, doc: &Document) {
        assert_eq!(a.entries, b.entries);
        let ranges = |s: &Structure| {
            (
                s.tables.iter().map(|t| t.blocks.clone()).collect::<Vec<_>>(),
                s.callouts.iter().map(|c| c.blocks.clone()).collect::<Vec<_>>(),
                s.maths.iter().map(|(m, _)| m.blocks.clone()).collect::<Vec<_>>(),
                s.fences.iter().map(|f| (f.blocks.clone(), f.body.clone())).collect::<Vec<_>>(),
            )
        };
        assert_eq!(ranges(a), ranges(b));
        for e in &a.entries {
            let (x, y) = (a.line(doc, *e, Selection::default(), true), b.line(doc, *e, Selection::default(), true));
            assert_eq!(
                (x.hidden, x.kind, x.active, x.table, x.math),
                (y.hidden, y.kind, y.active, y.table, y.math),
                "{e:?}"
            );
        }
    }

    #[test]
    fn a_plain_edit_keeps_the_structure_others_make_it_again() {
        let mut doc = Document::from_text(NOTE).unwrap();
        let mut st = Structure::new(&doc, Mode::LivePreview);
        assert!(st.current(&doc, Mode::LivePreview));
        // Typing in a paragraph.
        doc.insert_text(Pos::new(1, 0), "more ").unwrap();
        doc.reclassify();
        assert!(!st.current(&doc, Mode::LivePreview));
        assert!(st.follow(&doc, Mode::LivePreview));
        assert!(st.current(&doc, Mode::LivePreview));
        same(&st, &Structure::new(&doc, Mode::LivePreview), &doc);
        // Typing in a code line, a table row, a callout, or making a fence: made again.
        for (block, text) in [(11, "x"), (6, "x"), (3, "x"), (13, "```")] {
            let mut d = doc.clone();
            d.insert_text(Pos::new(block, 0), text).unwrap();
            d.reclassify();
            let mut s2 = Structure::new(&doc, Mode::LivePreview);
            assert!(!s2.follow(&d, Mode::LivePreview), "line {block}");
        }
        // Enter in a paragraph, then the two lines joined again: followed, the same as made.
        doc.insert_text(Pos::new(13, 2), "\n").unwrap();
        doc.reclassify();
        assert!(st.follow(&doc, Mode::LivePreview));
        same(&st, &Structure::new(&doc, Mode::LivePreview), &doc);
        doc.delete_range(Pos::new(13, 2), Pos::new(14, 0)).unwrap();
        doc.reclassify();
        assert!(st.follow(&doc, Mode::LivePreview));
        same(&st, &Structure::new(&doc, Mode::LivePreview), &doc);
        // Lines added at the top: every structure below moves.
        let mut d = doc.clone();
        d.insert_text(Pos::new(1, 0), "one\ntwo\n").unwrap();
        d.reclassify();
        let mut s2 = Structure::new(&doc, Mode::LivePreview);
        assert!(s2.follow(&d, Mode::LivePreview));
        same(&s2, &Structure::new(&d, Mode::LivePreview), &d);
        // A line added between two rows of the table cuts it: made again.
        let mut d = doc.clone();
        d.insert_text(Pos::new(5, 7), "\nplain").unwrap();
        d.reclassify();
        let mut s2 = Structure::new(&doc, Mode::LivePreview);
        assert!(!s2.follow(&d, Mode::LivePreview));
        // Another mode: made again.
        assert!(!st.follow(&doc, Mode::Reading));
    }
}
