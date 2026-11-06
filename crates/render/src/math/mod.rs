//! LaTeX math: `$…$` inline and `$$…$$` display (one line, or a block of lines like a code
//! fence). A subset of TeX is parsed (`parse`) and laid out in boxes (`layout`): glyphs
//! placed in em units, rules (fraction bars, overlines) and stroked paths (radical signs, tall
//! delimiters, wide accents), with simplified TeX metrics. The desktop UI and the PDF export
//! paint the same `MathLayout`; `linear` is a one-line Unicode form for agents and plain
//! text (`x² + 1`, `(a+b)/c`, `√x`).
//!
//! Glyphs come from STIX Two Math ([`FONT`], SIL OFL 1.1): the bundled Liberation fonts lack
//! most math symbols (∈ ⇒ ∀ ∪ ℝ…). Letters are written as Unicode math alphanumerics (𝑥, 𝐱,
//! ℝ, 𝒜), so one font draws every style.
//!
//! The source is hostile: it is capped ([`MAX_SOURCE`]), nesting is bounded ([`MAX_DEPTH`]),
//! the output too ([`MAX_ITEMS`]); an unknown command is laid out as its source, flagged as an
//! error (the painter colours it), and nothing panics.

#![warn(missing_docs)]

mod layout;
mod linear;
mod node;
mod parse;
mod symbols;
#[cfg(test)]
mod tests;

pub use layout::layout;
pub use linear::linear;

use std::ops::Range;

use pyrite_model::{BlockKind, Document, line};
use serde::Serialize;

/// STIX Two Math 2.13 (SIL OFL 1.1, see ATTRIBUTION.md): the glyphs of rendered math.
pub static FONT: &[u8] = include_bytes!("../../../../assets/fonts/STIXTwoMath-Regular.otf");

/// The longest formula laid out, in bytes (a longer one shows as source, as an error).
pub const MAX_SOURCE: usize = 4000;
/// The deepest nesting of groups and commands.
pub const MAX_DEPTH: usize = 24;
/// The most items (glyphs, rules, paths) of one layout.
pub const MAX_ITEMS: usize = 6000;
/// The most lines of a `$$` block.
pub const MAX_BLOCK_LINES: usize = 200;
/// The most cells of an environment (`matrix`, `aligned`…).
pub const MAX_CELLS: usize = 1000;

/// One painted piece of a formula. Coordinates are in em of the formula's font size, from its
/// origin: the left end of its baseline, `y` growing downwards.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Item {
    /// Text of the math font: its baseline starts at `(x, y)`; `size` is its font size in em.
    /// `error`: source Pyrite can't lay out (an unknown command), to colour as an error.
    Glyph {
        /// Where it starts.
        x: f32,
        /// Where its baseline is.
        y: f32,
        /// Its font size.
        size: f32,
        /// What it shows.
        text: String,
        /// It is source that could not be laid out.
        error: bool,
    },
    /// A filled rectangle (fraction bar, overline): top-left corner and size.
    Rule {
        /// Its left.
        x: f32,
        /// Its top.
        y: f32,
        /// Its width.
        w: f32,
        /// Its height.
        h: f32,
    },
    /// A stroked polyline (radical sign, tall delimiter, wide accent) of `width`.
    Path {
        /// Its points, in order.
        points: Vec<(f32, f32)>,
        /// The stroke's width.
        width: f32,
    },
}

impl Item {
    fn shift(&mut self, dx: f32, dy: f32) {
        match self {
            Item::Glyph { x, y, .. } | Item::Rule { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Item::Path { points, .. } => {
                for p in points {
                    p.0 += dx;
                    p.1 += dy;
                }
            }
        }
    }
}

/// A laid-out formula, in em: its width, how far it rises above its baseline and falls below.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MathLayout {
    /// Its width.
    pub width: f32,
    /// How far it rises above its baseline.
    pub ascent: f32,
    /// How far it falls below.
    pub descent: f32,
    /// What to paint, the origin on the baseline at the left end.
    pub items: Vec<Item>,
    /// Some of it couldn't be laid out (shown as source, in error glyphs).
    pub error: bool,
}

/// A display formula written over lines: `$$` opens it on its line (text may follow), the line
/// ending with `$$` closes it; or one line `$$…$$` alone. In a quote or a callout too: its
/// lines then all start with the same number of `>`, which aren't part of the TeX.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MathBlock {
    /// Its lines, as block indices.
    pub blocks: Range<usize>,
    /// The TeX between the `$$`s, lines joined by `\n`.
    pub tex: String,
    /// How deep in quotes it is (`0`: not in one; `1`: `> $$`…).
    pub quote: usize,
    /// Columns before its first `$$` out of a quote (a list item's content, `  $$`: see
    /// [`indent_columns`]).
    pub indent: usize,
}

/// The columns a line's leading spaces and tabs take (a tab: four).
pub fn indent_columns(text: &str) -> usize {
    text.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .fold(0usize, |n, c| n.saturating_add(if c == '\t' { 4 } else { 1 }))
}

/// The most quotes a line is looked into.
const MAX_QUOTE_DEPTH: usize = 16;

/// A line's quote markers (`>`, each with an optional space after it, the first after up to
/// three spaces) and the text after them.
pub fn unquote(text: &str) -> (usize, &str) {
    let mut depth = 0usize;
    let mut rest = text;
    while depth < MAX_QUOTE_DEPTH {
        let lead = rest.len().saturating_sub(rest.trim_start_matches(' ').len());
        let Some(after) = rest.get(lead..).and_then(|r| r.strip_prefix('>')).filter(|_| lead <= 3) else { break };
        rest = after.strip_prefix(' ').unwrap_or(after);
        depth = depth.saturating_add(1);
    }
    (depth, rest)
}

/// The `$$` blocks of a document (never inside a code block; only plain lines, or plain lines
/// in a quote).
pub fn blocks(doc: &Document) -> Vec<MathBlock> {
    let mut out = Vec::new();
    // A line's quote depth and text, when it can hold a formula's line.
    let plain = |i: usize| -> Option<(usize, &str)> {
        let b = doc.blocks.get(i)?;
        let (depth, body) = unquote(&b.text);
        let fits = match depth {
            0 => b.kind == BlockKind::Normal,
            _ => b.kind == BlockKind::Quote,
        };
        (fits && line::classify(body).kind == BlockKind::Normal).then(|| (depth, body.trim()))
    };
    let indent = |i: usize, depth: usize| match depth {
        0 => doc.blocks.get(i).map_or(0, |b| indent_columns(&b.text)),
        _ => 0,
    };
    let mut i = 0usize;
    let n = doc.blocks.len();
    while i < n {
        let Some((depth, text)) = plain(i).filter(|(_, t)| t.starts_with("$$")) else {
            i = i.saturating_add(1);
            continue;
        };
        let after = text.get(2..).unwrap_or("");
        // One line: `$$x$$` (and nothing else of the kind on it).
        if let Some(inner) = after.strip_suffix("$$") {
            if !inner.contains("$$") {
                out.push(MathBlock {
                    blocks: i..i.saturating_add(1),
                    tex: inner.trim().to_string(),
                    quote: depth,
                    indent: indent(i, depth),
                });
            }
            i = i.saturating_add(1);
            continue;
        }
        if after.contains("$$") {
            i = i.saturating_add(1);
            continue;
        }
        // Lines up to the one ending with `$$`, at the same depth.
        let mut tex = after.to_string();
        let mut closed = None;
        let mut j = i.saturating_add(1);
        while j < n && j.saturating_sub(i) < MAX_BLOCK_LINES {
            let Some(t) = plain(j).filter(|(d, _)| *d == depth).map(|(_, t)| t) else { break };
            if let Some(before) = t.strip_suffix("$$") {
                if !before.contains("$$") {
                    tex.push('\n');
                    tex.push_str(before);
                    closed = Some(j);
                }
                break;
            }
            if t.contains("$$") {
                break;
            }
            tex.push('\n');
            tex.push_str(t);
            j = j.saturating_add(1);
        }
        match closed {
            Some(end) => {
                out.push(MathBlock {
                    blocks: i..end.saturating_add(1),
                    tex: tex.trim().to_string(),
                    quote: depth,
                    indent: indent(i, depth),
                });
                i = end.saturating_add(1);
            }
            None => i = i.saturating_add(1),
        }
    }
    out
}

/// Whether the inline math at `range` of `text` is written `$$…$$` (laid out in display style).
pub fn display_inline(text: &str, range: &Range<usize>) -> bool {
    text.get(..range.start).is_some_and(|t| t.ends_with("$$"))
}
