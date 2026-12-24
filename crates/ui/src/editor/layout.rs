//! A note's lines laid out for the screen: each block's render runs styled by the theme (fonts,
//! colours, boxes), tables in columns, embeds measured, folded headings hidden; and the map from
//! the characters shown to the source's bytes (Live Preview hides syntax), so that positions go
//! both ways.

use std::ops::Range;
use std::sync::Arc;

use egui::{Galley, Pos2, Rect, Vec2};
use pyrite_engine::Session;
use pyrite_engine::model::line::Direction;
use pyrite_engine::model::{Block, Document};
use pyrite_engine::render::footnote::Footnotes;
use pyrite_engine::render::inline::LinkSpan;
use pyrite_engine::render::{Mode, callout, code, table};
use pyrite_engine::style::{ComputedStyle, Node};

use super::pieces::{IconRole, Showing, cell_widths, word_widths};
use super::run::{Room, layout_block};
use super::{EDITOR, Editor};
use crate::look::Look;

/// A piece of the shown text and the source it comes from.
#[derive(Clone, Debug)]
pub(super) struct Seg {
    /// Shown characters (galley char indices).
    pub(super) shown: Range<usize>,
    /// Source bytes in the block.
    pub(super) source: Range<usize>,
    /// Shown characters are the source characters, one for one (not a replacement).
    pub(super) verbatim: bool,
}

/// A checkbox to draw in code over its placeholder.
#[derive(Clone, Debug)]
pub(super) struct Checkbox {
    pub(super) shown: Range<usize>,
    pub(super) checked: bool,
    pub(super) style: Arc<ComputedStyle>,
}

/// A list item's bullet, drawn in code in the room of a task's box (character `at`), in its
/// style's colour.
#[derive(Clone, Debug)]
pub(super) struct Bullet {
    pub(super) at: usize,
    pub(super) style: Arc<ComputedStyle>,
}

/// An icon drawn in code over its room in the text (`render::ICON_SLOT`): a callout's type,
/// its fold chevron, a footnote's way back.
#[derive(Clone, Debug)]
pub(super) struct Icon {
    /// The em space it sits on (a galley char index).
    pub(super) at: usize,
    /// Its name in `pyrite_engine::icons`.
    pub(super) name: &'static str,
    pub(super) role: IconRole,
    pub(super) style: Arc<ComputedStyle>,
}

/// A block's layout, independent of where it is placed: cached between frames.
#[derive(Clone)]
pub(super) struct Layout {
    pub(super) galley: Arc<Galley>,
    pub(super) segs: Vec<Seg>,
    pub(super) boxes: Vec<Checkbox>,
    pub(super) bullets: Vec<Bullet>,
    pub(super) icons: Vec<Icon>,
    pub(super) links: Vec<LinkSpan>,
    pub(super) style: Arc<ComputedStyle>,
    /// The line's `::selection`.
    pub(super) selection: Arc<ComputedStyle>,
    /// Its rendered formulas.
    pub(super) maths: Vec<Painted>,
    /// A `$$` block's formula previewed under its source while it is edited (Live Preview).
    pub(super) preview: Option<Preview>,
    /// Where its first row starts (strict line breaks: a line that goes on with the paragraph
    /// starts after the previous line's text, on its last row).
    pub(super) lead: f32,
    /// How far its rows were moved down: half its leading (see [`super::run`]).
    pub(super) above: f32,
    /// Inline boxes (code, highlights): each one's rectangle on a row, from the galley's
    /// origin, around its glyphs and its padding; painted under the text with their style
    /// (its radius, its border), rather than egui's background over the whole row height.
    pub(super) backs: Vec<(Rect, Arc<ComputedStyle>)>,
    /// A rendered table row's cells: each one's x from the galley's left, its width, and its
    /// `th` / `td` style (the borders between columns). Empty for other lines.
    pub(super) cells: Vec<(f32, f32, Arc<ComputedStyle>)>,
    /// How its right-to-left text shows, when it has some (its galley is then laid out by
    /// [`crate::bidi`]): its caret, clicks and selection follow.
    pub(super) bidi: Option<Arc<crate::bidi::Bidi>>,
}

/// A formula shown under the line's text: painted from its `origin` (relative to the line's
/// galley, like the line's own formulas), and the height it adds to the line.
#[derive(Clone)]
pub(super) struct Preview {
    pub(super) formula: Painted,
    pub(super) height: f32,
}

/// A formula ready to paint: its glyphs' galleys, rules and strokes, from `origin` (the left
/// end of its baseline, relative to the line's galley).
#[derive(Clone)]
pub(super) struct Painted {
    pub(super) origin: Vec2,
    pub(super) glyphs: Vec<(Vec2, Arc<Galley>)>,
    pub(super) rules: Vec<Rect>,
    pub(super) paths: Vec<(Vec<Pos2>, f32)>,
    pub(super) color: egui::Color32,
}

/// What a layout was made from: the same block (kept alive, so its address can't be reused),
/// view, width, theme and fonts give the same layout.
pub(super) struct Cached {
    pub(super) block: Arc<Block>,
    key: LayoutKey,
    pub(super) layout: Arc<Layout>,
    pub(super) used: bool,
}

/// Everything a block's layout depends on besides its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutKey {
    pub(super) active: bool,
    /// The selection's part in an active line (Live Preview shows the syntax it touches).
    pub(super) reveal: Option<(usize, usize)>,
    pub(super) lead: u32,
    pub(super) mode: Mode,
    pub(super) wrap: u32,
    pub(super) theme: u64,
    pub(super) fonts: u64,
    pub(super) kind: Kind,
    /// The table's column grid ([`Columns::key`]), `0` outside rendered tables.
    pub(super) cols: u64,
    /// The footnotes' numbering ([`Footnotes::key`]) in Reading view, else `0`.
    pub(super) notes: u64,
    /// The line goes right to left ([`super::ways`]).
    pub(super) rtl: bool,
    /// What the modules that dress lines go by: they, their settings, the day (`None`: none does).
    dressed: Option<(u64, u64, i64)>,
}

/// Measured cell widths of a table row, by block (same rules as [`Cached`]).
pub(super) struct Measured {
    pub(super) block: Arc<Block>,
    pub(super) key: (Mode, u64, u64, Kind),
    pub(super) widths: Arc<Widths>,
    pub(super) used: bool,
}

/// The widths of a table row's cells: of each one's text, and of its longest word; and what
/// the row's box takes of the room (its padding and borders, left and right).
#[derive(Default)]
pub(super) struct Widths {
    pub(super) text: Vec<f32>,
    pub(super) word: Vec<f32>,
    pub(super) inset: f32,
}

/// One placed block, from the last frame.
#[derive(Clone)]
pub struct Line {
    pub block: usize,
    /// Its place among the note's shown lines (`Structure::entries`).
    pub(super) seq: usize,
    /// The run of lines placed together it belongs to: the view's, or the caret's when the
    /// caret is out of view (two lines follow each other only within a run).
    pub(super) run: usize,
    /// Shared with the cache: placing a line costs no copy.
    pub(super) layout: Arc<Layout>,
    /// Where the galley's top-left is on screen.
    pub(crate) origin: Pos2,
    /// The line's box (background, border), on screen.
    pub(super) frame: Rect,
    /// The part of its source whose syntax shows: all of it in Source mode, what the caret or
    /// the selection is in while it is edited; `None` when it is rendered whole.
    pub(super) open: Option<std::ops::Range<usize>>,
    /// Its embeds (pictures, notes), placed on screen.
    pub(super) embeds: Vec<(Rect, crate::embeds::Shown)>,
    /// Only embeds, caret elsewhere: the embeds show in place of the text.
    pub(super) hide_text: bool,
    /// A code block's first line shown without its fences: the language, at its top right.
    pub(super) code_label: Option<Arc<Galley>>,
    /// Its misspelled words.
    pub(super) misspelled: super::spelling::Words,
}

/// The galley character index of a source offset.
pub(super) fn cursor_of(segs: &[Seg], text: &str, off: usize) -> usize {
    for s in segs {
        if s.source.start <= off && off <= s.source.end {
            return if s.verbatim {
                s.shown.start.saturating_add(text.get(s.source.start..off).map_or(0, |t| t.chars().count()))
            } else if off == s.source.start {
                s.shown.start
            } else {
                s.shown.end
            };
        }
    }
    segs.last().map_or(0, |s| s.shown.end)
}

/// The source offset of a galley character index.
pub(super) fn offset_of(segs: &[Seg], text: &str, c: usize) -> usize {
    for s in segs.iter().filter(|s| !s.shown.is_empty()) {
        if s.shown.start <= c && c <= s.shown.end {
            if !s.verbatim {
                return if c == s.shown.start { s.source.start } else { s.source.end };
            }
            let k = c.saturating_sub(s.shown.start);
            let src = text.get(s.source.clone()).unwrap_or("");
            let bytes = src.char_indices().nth(k).map_or(src.len(), |(i, _)| i);
            return s.source.start.saturating_add(bytes);
        }
    }
    if c == 0 { segs.first().map_or(0, |s| s.source.start) } else { text.len() }
}

impl Line {
    /// The text it shows (tests).
    #[cfg(test)]
    pub(crate) fn shown_text(&self) -> &str {
        self.layout.galley.text()
    }

    /// Its line style (tests).
    #[cfg(test)]
    pub(crate) fn style(&self) -> &ComputedStyle {
        &self.layout.style
    }

    /// How many formulas it paints (tests).
    #[cfg(test)]
    pub(crate) fn formulas(&self) -> usize {
        self.layout.maths.len()
    }

    /// The line's box on screen (tests click in it).
    pub fn screen_rect(&self) -> Rect {
        self.frame
    }

    pub(super) fn galley(&self) -> &Arc<Galley> {
        &self.layout.galley
    }

    pub(super) fn cursor_of(&self, text: &str, off: usize) -> usize {
        cursor_of(&self.layout.segs, text, off)
    }

    pub(super) fn offset_of(&self, text: &str, c: usize) -> usize {
        offset_of(&self.layout.segs, text, c)
    }

    /// The caret rectangle (zero width) of a source offset, on screen.
    pub(super) fn caret_rect(&self, text: &str, off: usize) -> Rect {
        self.caret_rect_ahead(text, off, false)
    }

    /// The same, `ahead`: where a line wraps, at the start of the row after rather than the
    /// end of the row before (the same place in the text).
    pub(super) fn caret_rect_ahead(&self, text: &str, off: usize, ahead: bool) -> Rect {
        let c = self.cursor_of(text, off);
        crate::bidi::caret_rect(&self.layout.galley, self.layout.bidi.as_deref(), c, ahead)
            .translate(self.origin.to_vec2())
    }

    /// The galley character before which a click at screen point `p` puts the caret.
    pub(super) fn char_at(&self, p: Pos2) -> usize {
        crate::bidi::hit(&self.layout.galley, self.layout.bidi.as_deref(), (p - self.origin).to_pos2())
    }

    /// The link whose text is under a screen point, and the place in its source there.
    pub(super) fn link_under(&self, text: &str, p: Pos2) -> Option<(&LinkSpan, usize)> {
        let c = if self.hide_text {
            self.char_at(p)
        } else {
            crate::bidi::char_under(&self.layout.galley, (p - self.origin).to_pos2())?
        };
        let seg = self.layout.segs.iter().find(|s| s.shown.contains(&c))?;
        let off = if seg.verbatim { offset_of(std::slice::from_ref(seg), text, c) } else { seg.source.start };
        self.layout.links.iter().find(|l| l.range.contains(&off)).map(|l| (l, off))
    }

    /// Whether a link is being edited: the caret or the selection is inside it, not only beside
    /// it, or the whole line shows as its source. A plain click then places the caret.
    pub(super) fn edits(&self, link: &LinkSpan) -> bool {
        self.open.as_ref().is_some_and(|o| o.start < link.range.end && link.range.start < o.end)
    }

    pub(crate) fn rect(&self) -> Rect {
        Rect::from_min_size(self.origin, self.layout.galley.size())
    }

    /// The source offset nearest to a screen point. Where syntax is hidden between two
    /// characters, the side clicked counts: on the space after `[[link]]`, the caret goes past
    /// the `]]`, not before them, where what is typed would go into the link; so does it past
    /// the line's end. Not in a table's row, where what is hidden is the pipe between cells.
    pub(super) fn hit(&self, text: &str, p: Pos2) -> usize {
        let c = self.char_at(p);
        let Layout { galley, segs, cells, .. } = &*self.layout;
        if !cells.is_empty() {
            return self.offset_of(text, c);
        }
        match crate::bidi::char_under(galley, (p - self.origin).to_pos2()) {
            Some(under) if under == c => match segs.iter().find(|s| s.shown.contains(&c)) {
                Some(seg) => offset_of(std::slice::from_ref(seg), text, c),
                None => self.offset_of(text, c),
            },
            None if c > 0 && segs.last().is_some_and(|s| s.shown.end <= c) => text.len(),
            _ => self.offset_of(text, c),
        }
    }
}

/// The blocks hidden by folded headings and list items.
pub(super) fn folded_blocks(doc: &Document) -> Vec<bool> {
    let mut hidden = vec![false; doc.blocks.len()];
    let mut heading: Option<u8> = None;
    let mut list: Option<usize> = None;
    for (i, b) in doc.blocks.iter().enumerate() {
        let level = b.kind.heading_level();
        if heading.zip(level).is_some_and(|(f, l)| l <= f) {
            heading = None;
        }
        let indent = pyrite_engine::model::line::indent_columns(&b.text);
        if list.is_some_and(|f| b.text.trim().is_empty() || indent <= f) {
            list = None;
        }
        if heading.is_some() || list.is_some() {
            if let Some(h) = hidden.get_mut(i) {
                *h = true;
            }
            continue;
        }
        if b.folded && level.is_some() {
            heading = level;
        } else if b.folded && b.kind.is_list_item() {
            list = Some(indent);
        }
    }
    hidden
}

/// How a block renders: a plain line, a row of table `t` with its role, a line of a
/// callout of this type (`true`: its first line), or a line of highlighted code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Line,
    Row(table::Role),
    /// A callout's line: its type; whether it is its title (first) line, its last shown line
    /// (`.is-last`: the room under the callout), and whether it shows folded.
    Callout {
        kind: callout::CalloutType,
        title: bool,
        last: bool,
        folded: bool,
    },
    /// A line inside a fenced code block: its highlighting (a known language), and whether it
    /// is the first or the last line shown while the fences are hidden (`.is-first`,
    /// `.is-last`: the room above and below the code).
    Code {
        line: Option<code::CodeLine>,
        first: bool,
        last: bool,
    },
    /// A footnote's definition gathered at the end of the note (Reading view).
    Footnote,
    /// The first line of a Mermaid fence shown as its diagram (`true`: it can't be drawn).
    Diagram(bool),
    /// A line of a `$$` block: the first one?, the selection touches the block?, the hash of
    /// its TeX (passed beside: a kind is a cache key), the callout it is in, and whether its
    /// formula shows under it (the last line, edited in Live Preview).
    Math {
        first: bool,
        active: bool,
        hash: u64,
        callout: Option<callout::CalloutType>,
        preview: bool,
    },
}

/// The column grid of a rendered table, from the start of a row's text: each column's x and
/// width (cell padding included), and its alignment.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Columns {
    pub(super) x: Vec<f32>,
    pub(super) w: Vec<f32>,
    pub(super) pad: f32,
    pub(super) aligns: Vec<table::Align>,
    /// What a row's box adds across (its padding and borders).
    pub(super) inset: f32,
}

impl Columns {
    /// How wide the columns are together.
    pub(super) fn total(&self) -> f32 {
        self.x.last().zip(self.w.last()).map_or(0.0, |(x, w)| x + w)
    }

    /// Where column `k` starts in a right-to-left table: its first column at the right.
    pub(super) fn mirrored_x(&self, k: usize) -> Option<f32> {
        Some(self.total() - self.x.get(k)? - self.w.get(k)?)
    }

    /// A cache key: the same grid gives the same row layout.
    fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for v in self.x.iter().chain(&self.w) {
            v.to_bits().hash(&mut h);
        }
        self.aligns.hash(&mut h);
        h.finish()
    }
}

impl Editor {
    /// The layout of a line (`block` is its own, shared with the note), from the cache when
    /// nothing it depends on changed.
    pub(super) fn layout(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        block: &Arc<Block>,
        line: &Showing<'_>,
        at: &Room<'_>,
    ) -> Arc<Layout> {
        let key = LayoutKey {
            rtl: at.dir == Direction::Rtl,
            notes: line.notes.filter(|_| line.mode == Mode::Reading).map_or(0, Footnotes::key),
            active: line.active,
            reveal: line.reveal,
            lead: at.lead.to_bits(),
            mode: line.mode,
            wrap: at.wrap.to_bits(),
            theme: look.theme.version(),
            fonts: look.fonts_key(),
            kind: line.kind,
            cols: at.cols.map_or(0, Columns::key),
            // (The vault too: a line may ask something of it. It moves when a note is saved.)
            dressed: line.dressers.map(Session::drawn_from),
        };
        let addr = Arc::as_ptr(block) as usize;
        if let Some(c) = self.cache.get_mut(&addr)
            && Arc::ptr_eq(&c.block, block)
            && c.key == key
        {
            c.used = true;
            return Arc::clone(&c.layout);
        }
        self.laid_out = self.laid_out.saturating_add(1);
        let layout = Arc::new(layout_block(ui, look, line, at));
        self.cache.insert(addr, Cached { block: Arc::clone(block), key, layout: Arc::clone(&layout), used: true });
        layout
    }

    /// The widths of a rendered table row's cells, cached like layouts.
    pub(super) fn widths(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        block: &Arc<Block>,
        role: table::Role,
        mode: Mode,
    ) -> Arc<Widths> {
        let key = (mode, look.theme.version(), look.fonts_key(), Kind::Row(role));
        let addr = Arc::as_ptr(block) as usize;
        if let Some(m) = self.measured.get_mut(&addr)
            && Arc::ptr_eq(&m.block, block)
            && m.key == key
        {
            m.used = true;
            return Arc::clone(&m.widths);
        }
        let row = Showing::away(block, Kind::Row(role), mode).dressed(look);
        let (pad, border) = (row.style.padding, row.style.border_width);
        let inset = pad.left + pad.right + border.left + border.right;
        let widths = Arc::new(Widths { text: cell_widths(ui, &row.pieces), word: word_widths(ui, &row.pieces), inset });
        self.measured.insert(addr, Measured { block: Arc::clone(block), key, widths: Arc::clone(&widths), used: true });
        widths
    }

    /// The column grid of a rendered table: each column as wide as its widest cell, the
    /// widest narrowed for the table to fit `room` ([`super::cells::fit`]).
    pub(super) fn columns(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        doc: &Document,
        t: &table::Table,
        mode: Mode,
        room: f32,
    ) -> Columns {
        let cell = look.style(&[EDITOR, Node::with("tr", &[]), Node::new("td")]);
        let pad = cell.padding.left.max(cell.padding.right);
        let mut w: Vec<f32> = vec![0.0; t.aligns.len()];
        let mut words: Vec<f32> = vec![0.0; t.aligns.len()];
        let mut inset = 0.0f32;
        for i in t.blocks.clone() {
            let Some(role) = t.role(i).filter(|r| *r != table::Role::Delimiter) else { continue };
            let Some(block) = doc.blocks.get(i) else { continue };
            let measured = self.widths(ui, look, block, role, mode);
            inset = inset.max(measured.inset);
            for (col, cw) in w.iter_mut().zip(&measured.text) {
                *col = col.max(*cw + 2.0 * pad);
            }
            for (col, cw) in words.iter_mut().zip(&measured.word) {
                *col = col.max(*cw + 2.0 * pad);
            }
        }
        let w: Vec<f32> = w.into_iter().map(|cw| cw.max(2.0 * pad + 8.0)).collect();
        let w = super::cells::fit(&w, &words, room - inset);
        let mut x = Vec::with_capacity(w.len());
        let mut at = 0.0f32;
        for cw in &w {
            x.push(at);
            at += cw;
        }
        Columns { x, w, pad, aligns: t.aligns.clone(), inset }
    }
}

#[cfg(test)]
mod tests {
    use pyrite_engine::model::Pos;

    use super::*;

    #[test]
    fn folded_headings_hide_their_section() {
        let mut d = Document::from_text("# A\na\n## B\nb\n# C\nc").unwrap_or_default();
        let _ = d.update_blocks(Pos::new(0, 0), Pos::new(0, 0), |b| b.folded = true);
        assert_eq!(folded_blocks(&d), vec![false, true, true, true, false, false]);
    }

    #[test]
    fn shown_and_source_offsets_map_both_ways() {
        // "**b** x" in Live Preview, inactive: shown "b x".
        let segs = vec![
            Seg { shown: 0..0, source: 0..2, verbatim: false },
            Seg { shown: 0..1, source: 2..3, verbatim: true },
            Seg { shown: 1..1, source: 3..5, verbatim: false },
            Seg { shown: 1..3, source: 5..7, verbatim: true },
        ];
        let text = "**b** x";
        assert_eq!(cursor_of(&segs, text, 0), 0);
        assert_eq!(cursor_of(&segs, text, 3), 1);
        assert_eq!(cursor_of(&segs, text, 7), 3);
        assert_eq!(offset_of(&segs, text, 0), 2);
        assert_eq!(offset_of(&segs, text, 2), 6);
        assert_eq!(offset_of(&segs, text, 3), 7);
    }
}
