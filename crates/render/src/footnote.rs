//! Footnotes as Reading view shows them (#18): each label (`[^note]`) gets a number in the
//! order of its first reference (1, 2, 3…), and the definitions (`[^note]: …`) are gathered at
//! the end of the note, under a rule, in that order, each with a way back to its reference.
//! Definitions nothing refers to are left out, as Obsidian's Reading view does. Live Preview
//! and Source mode keep the labels and the lines where they are.
//!
//! This module says what goes where; the painter places the gathered lines (rendered by
//! [`render_footnote`]) after the note's last line.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use pyrite_model::{BlockKind, Document};

use crate::{Display, Elem, FOOTNOTE, ICON_SLOT_AFTER, MARKER, RenderLine, Run, footnote_def, inline};

/// Most footnotes numbered (the others keep their labels).
pub const MAX_FOOTNOTES: usize = 999;
/// Lines longer than this are not searched for references.
const MAX_LINE: usize = inline::MAX_INLINE_BYTES;

/// The back-reference after a gathered definition (`span.footnote-backref`), painted as an
/// icon in the room this text keeps.
pub const BACKREF: Elem = Elem::new("span", &["footnote-backref"]);

/// A footnote of the note, numbered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// What the note calls it (`note` in `[^note]`).
    pub label: String,
    /// The number shown, from 1.
    pub number: usize,
    /// Its definition's line.
    pub def: usize,
    /// Its first reference: the line and the reference's source range (`[^label]`).
    pub first_ref: (usize, Range<usize>),
}

/// The note's footnotes: those referred to and defined, in the order of their first reference.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Footnotes {
    /// In the order they are shown.
    pub notes: Vec<Note>,
    by_label: HashMap<String, usize>,
    /// Every definition line (gathered ones and those left out): hidden where they are.
    pub def_lines: Vec<usize>,
}

/// The text of the numbers, made once (a run's replacement text lives for the program).
fn numbers() -> &'static [String] {
    static NUMBERS: OnceLock<Vec<String>> = OnceLock::new();
    NUMBERS.get_or_init(|| (0..=MAX_FOOTNOTES).map(|n| n.to_string()).collect())
}

/// The text of number `n` (`None` past [`MAX_FOOTNOTES`]).
pub fn number_text(n: usize) -> Option<&'static str> {
    numbers().get(n).map(String::as_str)
}

impl Footnotes {
    /// Footnote `label`'s number, if it is referred to and defined.
    pub fn number(&self, label: &str) -> Option<usize> {
        self.by_label.get(label).and_then(|i| self.notes.get(*i)).map(|n| n.number)
    }

    /// The footnote defined on line `block`, if it is gathered.
    pub fn defined_at(&self, block: usize) -> Option<&Note> {
        self.notes.iter().find(|n| n.def == block)
    }

    /// Whether line `block` is a definition (hidden in its place in Reading view).
    pub fn is_def(&self, block: usize) -> bool {
        self.def_lines.binary_search(&block).is_ok()
    }

    /// The footnote referred to at `off` of line `text`, if any: its gathered definition's line.
    pub fn ref_at(&self, text: &str, off: usize) -> Option<usize> {
        refs(text).into_iter().find(|(r, _)| r.start <= off && off < r.end).and_then(|(_, label)| {
            let i = self.by_label.get(&label)?;
            self.notes.get(*i).map(|n| n.def)
        })
    }

    /// A hash of the numbering, for a painter's cache: lines laid out with another numbering
    /// are stale.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for n in &self.notes {
            (&n.label, n.number, n.def).hash(&mut h);
        }
        self.def_lines.hash(&mut h);
        h.finish()
    }
}

/// The references of a line: each `[^label]`'s source range and its label.
fn refs(text: &str) -> Vec<(Range<usize>, String)> {
    if !text.contains("[^") || text.len() > MAX_LINE {
        return Vec::new();
    }
    // A definition's label is not a reference; its text may hold some.
    let from = footnote_def(text).map_or(0, |(_, end)| end);
    inline::parse(text, from..text.len())
        .marks
        .into_iter()
        .filter(|m| m.kind == inline::Kind::Footnote)
        .filter_map(|m| {
            let label = text.get(m.range.start.saturating_add(2)..m.range.end.saturating_sub(1))?;
            Some((m.range.clone(), label.to_string()))
        })
        .collect()
}

/// Number the footnotes of `doc` (outside code blocks), in the order of first reference.
pub fn footnotes(doc: &Document) -> Footnotes {
    let mut defs: HashMap<String, usize> = HashMap::new();
    let mut out = Footnotes::default();
    for (i, b) in doc.blocks.iter().enumerate() {
        if b.kind != BlockKind::Normal {
            continue;
        }
        if let Some((label, _)) = footnote_def(&b.text) {
            out.def_lines.push(i);
            if let Some(l) = b.text.get(label) {
                // The first definition of a label counts.
                defs.entry(l.to_string()).or_insert(i);
            }
        }
    }
    if defs.is_empty() {
        return out;
    }
    for (i, b) in doc.blocks.iter().enumerate() {
        if b.kind == BlockKind::CodeBlock {
            continue;
        }
        for (range, label) in refs(&b.text) {
            if out.notes.len() >= MAX_FOOTNOTES || out.by_label.contains_key(&label) {
                continue;
            }
            let Some(def) = defs.get(&label).copied() else { continue };
            out.by_label.insert(label.clone(), out.notes.len());
            let number = out.notes.len().saturating_add(1);
            out.notes.push(Note { label, number, def, first_ref: (i, range) });
        }
    }
    out
}

/// Show footnote numbers instead of labels in a rendered line (Reading view): every label run
/// (`span.footnote`, not its markers) of a numbered footnote shows its number.
pub fn renumber(rl: &mut RenderLine, text: &str, notes: &Footnotes) {
    for run in &mut rl.runs {
        let is_label = run.nodes.contains(&FOOTNOTE) && !run.nodes.contains(&MARKER);
        if !is_label || run.display != Display::Text {
            continue;
        }
        let Some(label) = text.get(run.range.clone()) else { continue };
        if let Some(n) = notes.number(label).and_then(number_text) {
            run.display = Display::Replace(n);
        }
    }
}

/// A gathered definition, as Reading view shows it at the end of the note: "1. text", then
/// the back-reference (an empty `span.footnote-backref` run at the line's end, shown as
/// [`ICON_SLOT_AFTER`]).
pub fn render_footnote(block: &pyrite_model::Block, notes: &Footnotes) -> RenderLine {
    let mut rl = crate::render_line(block, crate::Mode::Reading, false);
    renumber(&mut rl, &block.text, notes);
    let end = block.text.len();
    rl.runs.push(Run { range: end..end, nodes: vec![BACKREF], display: Display::Replace(ICON_SLOT_AFTER), cell: None });
    rl
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnotes_are_numbered_by_first_reference() {
        let doc = Document::from_text(
            "[^b]: Bee.\nOne[^a], two[^b], again[^a], none[^x].\n```\n[^c] in code\n```\n[^a]: Ay [^c].\n[^c]: See.\n[^z]: Unused.",
        )
        .unwrap();
        let f = footnotes(&doc);
        let got: Vec<_> = f.notes.iter().map(|n| (n.label.as_str(), n.number, n.def)).collect();
        assert_eq!(got, vec![("a", 1, 5), ("b", 2, 0), ("c", 3, 6)], "a definition's text refers too");
        assert_eq!(f.def_lines, vec![0, 5, 6, 7]);
        assert_eq!(f.number("x"), None, "no definition: not a footnote");
        assert_eq!(f.number("z"), None, "never referred to: left out");
        assert_eq!(f.notes.first().map(|n| n.first_ref.clone()), Some((1, 3..7)));
        assert_eq!(f.ref_at("One[^a]", 4), Some(5));
        assert!(f.is_def(7) && !f.is_def(1));
    }

    #[test]
    fn reading_view_shows_numbers() {
        let doc = Document::from_text("Fact[^src] and [^two].\n[^two]: Second.\n[^src]: The **source**.").unwrap();
        let f = footnotes(&doc);
        let b = doc.block(0).unwrap();
        let mut rl = crate::render_line(b, crate::Mode::Reading, false);
        renumber(&mut rl, &b.text, &f);
        assert_eq!(rl.shown(&b.text).0, "Fact1 and 2.");
        let d = doc.block(2).unwrap();
        let rl = render_footnote(d, &f);
        assert_eq!(rl.shown(&d.text).0, format!("1. The source.{ICON_SLOT_AFTER}"));
        assert_eq!(rl.runs.last().map(|r| r.nodes.clone()), Some(vec![BACKREF]));
        assert_eq!(number_text(MAX_FOOTNOTES + 1), None);
    }

    #[test]
    fn hostile_notes_stay_bounded() {
        let text: String = (0..1200).map(|i| format!("r[^{i}]\n[^{i}]: d\n")).collect();
        let doc = Document::from_text(&text).unwrap();
        let f = footnotes(&doc);
        assert_eq!(f.notes.len(), MAX_FOOTNOTES);
        assert_eq!(footnotes(&Document::new()), Footnotes::default());
    }
}
