//! A note's lines laid out for the screen: each block's render runs styled by the theme (fonts,
//! colours, boxes), tables in columns, embeds measured, folded headings hidden; and the map from
//! the characters shown to the source's bytes (Live Preview hides syntax), so that positions go
//! both ways.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Galley, Pos2, Rect, Vec2, vec2};
use pyrite_engine::model::line::Direction;
use pyrite_engine::model::{Block, BlockKind, Document};
use pyrite_engine::render::footnote::{self, Footnotes};
use pyrite_engine::render::inline::LinkSpan;
use pyrite_engine::render::math;
use pyrite_engine::render::{
    Display, Elem, Mode, RenderLine, callout, code, render_callout_line, render_code_line, render_line, render_line_at,
    render_math_line, render_table_row, table,
};
use pyrite_engine::style::{ComputedStyle, Node};

use super::paint::{MathLook, baseline_of, prepare_math};
use super::{EDITOR, Editor};
use crate::look::{Look, tint};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IconRole {
    /// A callout's type (`span.callout-icon`).
    Callout,
    /// A foldable callout's chevron (`span.callout-fold`).
    Fold,
    /// After a footnote gathered at the end: back to its reference (`span.footnote-backref`).
    Back,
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
    /// How far its rows were moved down: half its leading (see [`half_leading`]).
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

/// The room above and below a previewed formula.
const PREVIEW_GAP: f32 = 6.0;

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

fn line_node<'a>(elem: &Elem, classes: &'a [&'a str]) -> Node<'a> {
    Node::with(elem.tag, classes)
}

/// A `$$` block's formula, in the style of its line's element rendered (a preview under the
/// source looks as the formula will, not as the source).
fn block_math_look(look: &mut Look, elem: &Elem, tex: &str) -> MathLook {
    let node = line_node(elem, elem.classes);
    let style = look.style(&[EDITOR, node]);
    let err = look.style(&[EDITOR, node, Node::with("span", &["math-error"])]);
    MathLook {
        layout: Arc::new(math::layout(tex, true)),
        em: style.font_size,
        color: tint(style.color, &style),
        error: tint(err.color, &err),
    }
}

/// Where a `$$` block's formula `w` wide starts in a line `inner` wide: centred, and under a
/// list item (`  $$`) centred in the item, past its indent.
fn block_math_x(ui: &egui::Ui, look: &Look, block: &Block, line_style: &ComputedStyle, inner: f32, w: f32) -> f32 {
    let cols = if block.kind == BlockKind::Normal { math::indent_columns(&block.text) } else { 0 };
    let indent = if cols == 0 {
        0.0
    } else {
        let font = look.text_format(line_style).font_id;
        let spaces = " ".repeat(cols.min(MAX_MATH_INDENT));
        ui.ctx().fonts_mut(|f| f.layout_no_wrap(spaces, font, egui::Color32::WHITE).size().x)
    };
    let indent = indent.min((inner - w).max(0.0));
    indent + ((inner - indent - w) / 2.0).max(0.0)
}

/// A font's ascent (its baseline under the row's top) and its row height.
fn font_metrics(ui: &egui::Ui, format: &egui::TextFormat) -> (f32, f32) {
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(LayoutJob::single_section("x".into(), format.clone())));
    let ascent = galley.rows.first().and_then(|r| r.row.glyphs.first()).map_or(0.0, |g| g.pos.y);
    (ascent, galley.size().y)
}

/// The leading of a line in `format`: its line height less its font's own height.
fn line_leading(ui: &egui::Ui, format: &egui::TextFormat) -> f32 {
    let natural = egui::TextFormat { line_height: None, ..format.clone() };
    let (_, own) = font_metrics(ui, &natural);
    format.line_height.map_or(0.0, |h| (h - own).max(0.0))
}

/// The rows moved down by `half` (a whole number of points): egui puts a row's leading under its
/// text, CSS half above and half below, which centres the text in its line (in a table's
/// cell, a callout's box). The galley keeps its size: the last row's lower half of leading
/// is what goes past it.
fn half_leading(mut galley: Arc<Galley>, half: f32) -> Arc<Galley> {
    if half <= 0.0 {
        return galley;
    }
    let g = Arc::make_mut(&mut galley);
    for row in &mut g.rows {
        row.pos.y += half;
    }
    g.mesh_bounds = g.mesh_bounds.translate(vec2(0.0, half));
    galley
}

/// A piece drawn in a box of its own (code, a highlight: a background the line doesn't
/// have): its left and right padding.
fn boxed(p: &Piece) -> Option<(f32, f32)> {
    let visible = p.format.background != egui::Color32::TRANSPARENT && !p.text.is_empty();
    (visible && p.math.is_none() && !p.is_box).then(|| (p.style.padding.left.max(0.0), p.style.padding.right.max(0.0)))
}

/// The rectangles of inline boxes, row by row: around their glyphs (the font's ascent and
/// descent, not the row's leading), widened by their padding.
fn inline_boxes(
    galley: &Galley,
    wanted: &[(std::ops::Range<usize>, Arc<ComputedStyle>)],
) -> Vec<(Rect, Arc<ComputedStyle>)> {
    let mut out = Vec::new();
    for (range, style) in wanted {
        let pad = style.padding;
        for (at, row) in crate::rows::rows(galley) {
            // Its glyphs' extent on the row (right-to-left text has them in another order).
            let parts = crate::rows::covered(row, at, range.clone(), |_| false);
            if let (Some((x0, _)), Some((_, x1)), Some(a)) =
                (parts.first().copied(), parts.last().copied(), row.row.glyphs.get(range.start.saturating_sub(at)))
            {
                let top = a.pos.y - a.font_face_ascent;
                let r = Rect::from_min_max(
                    row.pos + vec2(x0 - pad.left, top - pad.top),
                    row.pos + vec2(x1 + pad.right, top + a.font_face_height + pad.bottom),
                );
                out.push((r, Arc::clone(style)));
            }
            if at.saturating_add(row.char_count_including_newline().0) >= range.end {
                break;
            }
        }
    }
    out
}

/// How much room the line's inline formulas need above and below its text (the same on both
/// sides), so that a tall one (a fraction, a sum) doesn't run into the lines around it.
fn math_room(ui: &egui::Ui, pieces: &[Piece]) -> f32 {
    let mut room = 0.0f32;
    for p in pieces {
        let Some(m) = &p.math else { continue };
        let (ascent, row) = font_metrics(ui, &p.format);
        let above = m.layout.ascent * m.em - ascent;
        let below = m.layout.descent * m.em - (row - ascent);
        // A little into the row's leading is fine (an exponent, a subscript).
        room = room.max(above.max(below) - MATH_SLACK * m.em);
    }
    if room.is_finite() && room > 0.5 { room.ceil().min(MAX_MATH_ROOM) } else { 0.0 }
}

/// How far (in ems) a formula may reach into the row's leading before the row grows.
const MATH_SLACK: f32 = 0.2;
/// The most room a line's formulas get above and below it.
const MAX_MATH_ROOM: f32 = 400.0;

/// The most columns a `$$` block is indented by (deeper lines are centred as at that depth).
const MAX_MATH_INDENT: usize = 64;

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

/// One styled piece of a line, before it is assembled into a galley.
pub(super) struct Piece {
    pub(super) text: String,
    pub(super) format: egui::TextFormat,
    pub(super) source: Range<usize>,
    pub(super) display: Display,
    pub(super) is_box: bool,
    /// A list item's bullet, drawn in code in a box's room.
    pub(super) is_bullet: bool,
    pub(super) icon: Option<IconRole>,
    pub(super) style: Arc<ComputedStyle>,
    pub(super) cell: Option<usize>,
    /// Rendered inline math: its look (the piece is a placeholder as wide as the formula).
    pub(super) math: Option<MathLook>,
}

/// The icon a run's nodes ask for, if any.
fn icon_role(nodes: &[Elem]) -> Option<IconRole> {
    nodes.iter().find_map(|e| match e.classes.first().copied() {
        Some("callout-icon") => Some(IconRole::Callout),
        Some("callout-fold") => Some(IconRole::Fold),
        Some("footnote-backref") => Some(IconRole::Back),
        _ => None,
    })
}

/// The line's render runs, styled: its pieces, the line's style, its `::selection` style and
/// its render line.
pub(super) fn pieces(
    look: &mut Look,
    block: &Block,
    kind: Kind,
    tex: &str,
    mode: Mode,
    active: bool,
    reveal: Option<(usize, usize)>,
    notes: Option<&Footnotes>,
) -> (Vec<Piece>, Arc<ComputedStyle>, Arc<ComputedStyle>, RenderLine) {
    let mut rl = match (kind, notes) {
        (Kind::Footnote, Some(n)) => footnote::render_footnote(block, n),
        // An active line shows the syntax of what the selection touches, not all of it.
        (Kind::Line, _) if active => {
            render_line_at(block, mode, Some(reveal.map_or(pyrite_engine::render::ALL, |(a, b)| a..b)))
        }
        (Kind::Line | Kind::Footnote, _) => render_line(block, mode, active),
        (Kind::Row(role), _) if mode == Mode::LivePreview => {
            pyrite_engine::render::render_table_row_at(block, role, mode, reveal.map(|(a, b)| a..b))
        }
        (Kind::Row(role), _) => render_table_row(block, role, mode, active),
        (Kind::Callout { kind, title, .. }, _) => render_callout_line(block, kind, title, mode, active),
        (Kind::Code { line: Some(c), .. }, _) => render_code_line(block, c),
        (Kind::Code { line: None, .. }, _) => render_line(block, mode, active),
        (Kind::Math { first, active, callout, .. }, _) => {
            let mut rl = render_math_line(block, first, tex, mode, active);
            // In a callout, the formula is in its box.
            if let Some(c) = callout {
                rl.elem = pyrite_engine::render::callout_elem(c, false);
            }
            rl
        }
        // The diagram is painted in place of the fence's text, in a `div.mermaid` box.
        (Kind::Diagram(error), _) => RenderLine {
            elem: Elem::new("div", if error { &["mermaid", "error"] } else { &["mermaid"] }),
            runs: vec![pyrite_engine::render::Run {
                range: 0..block.text.len(),
                nodes: Vec::new(),
                display: Display::Hidden,
                cell: None,
            }],
            links: Vec::new(),
            math: None,
        },
    };
    // Reading view numbers the footnotes.
    if let Some(n) = notes.filter(|_| mode == Mode::Reading && kind != Kind::Footnote) {
        footnote::renumber(&mut rl, &block.text, n);
    }
    let mut classes: Vec<&str> = rl.elem.classes.to_vec();
    if active {
        classes.push("is-active");
    }
    if active || mode == Mode::Source {
        classes.push("is-source");
    }
    // A folded heading; a callout's title while the callout shows folded.
    let heading_fold = block.folded && (block.kind.heading_level().is_some() || block.kind.is_list_item());
    if heading_fold || matches!(kind, Kind::Callout { title: true, folded: true, .. }) {
        classes.push("is-folded");
    }
    if matches!(kind, Kind::Callout { last: true, .. } | Kind::Code { last: true, .. }) {
        classes.push("is-last");
    }
    if matches!(kind, Kind::Code { first: true, .. }) {
        classes.push("is-first");
    }
    let lnode = line_node(&rl.elem, &classes);
    let line_style = look.style(&[EDITOR, lnode]);
    let selection = look.style(&[EDITOR, lnode, Node::new("::selection")]);
    let mut out = Vec::with_capacity(rl.runs.len().saturating_add(1));
    for run in &rl.runs {
        let class_lists: Vec<Vec<&str>> = run.nodes.iter().map(|e| e.classes.to_vec()).collect();
        let mut path = vec![EDITOR, lnode];
        path.extend(run.nodes.iter().zip(&class_lists).map(|(e, c)| Node::with(e.tag, c)));
        let style = look.style(&path);
        let display = if style.hidden { Display::Hidden } else { run.display };
        let replaced = matches!(display, Display::Replace(_));
        let is_box = replaced && run.nodes.iter().any(|e| e.classes.contains(&"checkbox"));
        let is_bullet = replaced && run.nodes.iter().any(|e| e.classes.contains(&"bullet"));
        let icon = icon_role(&run.nodes).filter(|_| matches!(display, Display::Replace(_)));
        let text = match display {
            Display::Hidden => String::new(),
            Display::Text => block.text.get(run.range.clone()).unwrap_or("").to_string(),
            // A placeholder the width of a box; the box (or the bullet, in the same column,
            // so that an item's text starts where a task's does) is drawn in code.
            Display::Replace(_) if is_box || is_bullet => "\u{2003} ".to_string(),
            Display::Replace(r) => r.to_string(),
            // A zero-width placeholder after the formula's width (see `layout_block`).
            Display::Math => "\u{200b}".to_string(),
        };
        let math = (display == Display::Math).then(|| {
            let source = block.text.get(run.range.clone()).unwrap_or("");
            let layout = Arc::new(math::layout(source, math::display_inline(&block.text, &run.range)));
            let mut err_path = path.clone();
            err_path.push(Node::with("span", &["math-error"]));
            let err = look.style(&err_path);
            MathLook { layout, em: style.font_size, color: tint(style.color, &style), error: tint(err.color, &err) }
        });
        let mut format = look.text_format(&style);
        if style.background == line_style.background {
            // The line's box paints its background; text over it would paint it twice.
            format.background = egui::Color32::TRANSPARENT;
        }
        out.push(Piece {
            text,
            format,
            source: run.range.clone(),
            display,
            is_box,
            is_bullet,
            icon,
            style,
            cell: run.cell,
            math,
        });
    }
    if heading_fold {
        let marker = look.style(&[EDITOR, lnode, Node::with("span", &["marker"])]);
        out.push(Piece {
            text: " …".into(),
            format: look.text_format(&marker),
            source: block.text.len()..block.text.len(),
            display: Display::Replace("…"),
            is_box: false,
            is_bullet: false,
            icon: None,
            style: marker,
            cell: None,
            math: None,
        });
    }
    (out, line_style, selection, rl)
}

/// The width of each cell's visible text (a table row's), for the column grid.
fn cell_widths(ui: &egui::Ui, pieces: &[Piece]) -> Vec<f32> {
    let n = pieces.iter().filter_map(|p| p.cell).max().map_or(0, |m| m.saturating_add(1));
    (0..n)
        .map(|k| {
            let mut job = LayoutJob { wrap: TextWrapping::no_max_width(), ..LayoutJob::default() };
            for p in pieces.iter().filter(|p| p.cell == Some(k) && p.display != Display::Hidden) {
                let pad = boxed(p).map_or(0.0, |(l, r)| l + r);
                job.append(&p.text, pad + p.math.as_ref().map_or(0.0, |m| m.layout.width * m.em), p.format.clone());
            }
            if job.text.is_empty() {
                return 0.0;
            }
            ui.ctx().fonts_mut(|f| f.layout_job(job)).size().x
        })
        .collect()
}

/// The width of each cell's longest word (a table row's): the narrowest its column can be
/// without cutting one. A word goes on across the pieces it is made of (`(`, code, `)`), each
/// part in its piece's style.
fn word_widths(ui: &egui::Ui, pieces: &[Piece]) -> Vec<f32> {
    let n = pieces.iter().filter_map(|p| p.cell).max().map_or(0, |m| m.saturating_add(1));
    let mut out = vec![0.0f32; n];
    let mut word = LayoutJob::default();
    let mut last: Option<usize> = None;
    let mut measure = |word: &mut LayoutJob, k: Option<usize>| {
        if let Some(slot) = k.and_then(|k| out.get_mut(k))
            && !word.text.is_empty()
        {
            let job = std::mem::take(word);
            *slot = slot.max(ui.ctx().fonts_mut(|f| f.layout_job(job)).size().x);
        }
        *word = LayoutJob::default();
    };
    for p in pieces.iter().filter(|p| p.display != Display::Hidden && p.cell.is_some()) {
        if p.cell != last {
            measure(&mut word, last);
            last = p.cell;
        }
        if let Some(m) = &p.math {
            word.append("", m.layout.width * m.em, p.format.clone());
        }
        let pad = boxed(p).map_or(0.0, |(l, r)| l + r);
        let mut lead = pad;
        for (i, part) in p.text.split(char::is_whitespace).enumerate() {
            if i > 0 {
                measure(&mut word, last);
            }
            if !part.is_empty() {
                word.append(part, std::mem::take(&mut lead), p.format.clone());
            }
        }
    }
    measure(&mut word, last);
    out
}

/// The running text of a block as it is laid out, piece after piece: the job for the fonts, and
/// what the shown characters will have to be matched with.
struct Run<'a> {
    ui: &'a egui::Ui,
    kind: Kind,
    /// A task's line, checked.
    done: bool,
    /// What a tall formula on the line adds above and below it.
    room: f32,
    /// The line's own format, and its font's ascent: what other fonts sit on.
    line_format: &'a egui::TextFormat,
    line_ascent: f32,
    /// A table row's columns, the width of each of its cells' text, and whether each cell
    /// goes right to left (it aligns at its right).
    cols: Option<&'a Columns>,
    own: Vec<f32>,
    cell_rtl: Vec<bool>,
    /// A right-to-left table: its first column at the right.
    turned: bool,
    job: LayoutJob,
    segs: Vec<Seg>,
    boxes: Vec<Checkbox>,
    bullets: Vec<Bullet>,
    icons: Vec<Icon>,
    /// The formulas, each with the character of its placeholder.
    pending: Vec<(usize, MathLook)>,
    backs: Vec<(Range<usize>, Arc<ComputedStyle>)>,
    /// Characters laid out so far.
    chars: usize,
    /// Where a table row's text has come to.
    x: f32,
    /// The cell whose first piece was laid out last.
    started: Option<usize>,
    /// Where each cell after the first starts (galley characters): ordered on its own.
    cells: Vec<usize>,
    /// The cells are laid out each on its own, wrapped in its column ([`super::cells`]): where
    /// each starts in the job's text (its column, a byte), and no room is left before it.
    wrapped: bool,
    marks: Vec<(usize, usize)>,
    /// The right padding of the inline box just laid out: room before what follows it.
    carry: f32,
}

impl Run<'_> {
    /// One piece more.
    fn add(&mut self, p: &Piece) {
        if p.display == Display::Hidden {
            self.segs.push(Seg { shown: self.chars..self.chars, source: p.source.clone(), verbatim: false });
            return;
        }
        let n = p.text.chars().count();
        let mut lead = self.cell_start(p);
        if let Some(m) = &p.math {
            // The formula takes the room before its placeholder.
            let w = m.layout.width * m.em;
            lead += w;
            self.x += w;
            self.pending.push((self.chars, m.clone()));
        }
        let mut format = p.format.clone();
        lead += std::mem::take(&mut self.carry);
        if let Some((left, right)) = boxed(p) {
            format.background = egui::Color32::TRANSPARENT;
            lead += left;
            self.carry = right;
            self.backs.push((self.chars..self.chars.saturating_add(n), Arc::clone(&p.style)));
        }
        self.fit_to_line(p, &mut format);
        self.job.append(&p.text, lead, format);
        self.note_drawn(p);
        self.segs.push(Seg {
            shown: self.chars..self.chars.saturating_add(n),
            source: p.source.clone(),
            verbatim: p.display == Display::Text,
        });
        self.chars = self.chars.saturating_add(n);
    }

    /// The first piece of a cell starts at its column: the room to leave before it.
    fn cell_start(&mut self, p: &Piece) -> f32 {
        let (Some(c), Some(k)) = (self.cols, p.cell) else { return 0.0 };
        if self.started == Some(k) {
            return 0.0;
        }
        self.started = Some(k);
        if self.chars > 0 {
            self.cells.push(self.chars);
        }
        self.marks.push((k, self.job.text.len()));
        // The room after an inline box ending the cell before isn't this one's.
        self.carry = 0.0;
        if self.wrapped {
            return 0.0;
        }
        let width = self.own.get(k).copied().unwrap_or(0.0);
        let target = self.text_x(c, k).unwrap_or(self.x);
        if self.turned {
            // Laid out from the left, the cell after it in the row first: the room left is
            // from where that one's text ends.
            let next = k.saturating_add(1);
            let after = self.text_x(c, next).map_or(0.0, |x| x + self.own.get(next).copied().unwrap_or(0.0));
            return (target - after).max(0.0);
        }
        let lead = (target - self.x).max(0.0);
        self.x = target + width;
        lead
    }

    /// Where cell `k`'s text starts in the row: at its column, aligned (a cell going right to
    /// left at its right, unless its column says otherwise: `:--` is the left). `None` past the row's cells.
    fn text_x(&self, c: &Columns, k: usize) -> Option<f32> {
        let width = *self.own.get(k)?;
        let col_w = c.w.get(k).copied().unwrap_or(width);
        let free = (col_w - 2.0 * c.pad - width).max(0.0);
        let shift = match c.aligns.get(k) {
            Some(table::Align::Center) => free / 2.0,
            Some(table::Align::Right) => free,
            // `:--` is the left, even for a cell going right to left.
            Some(table::Align::Left) => 0.0,
            _ if self.cell_rtl.get(k).copied().unwrap_or(false) => free,
            _ => 0.0,
        };
        let x = if self.turned { c.mirrored_x(k)? } else { *c.x.get(k)? };
        Some(x + c.pad + shift)
    }

    /// Keep a piece's baseline on the line's.
    fn fit_to_line(&self, p: &Piece, format: &mut egui::TextFormat) {
        // A tall formula: its row grows as much above as below, the text centred in it, so the
        // formula's baseline stays the text's.
        if self.room > 0.0 {
            format.valign = egui::Align::Center;
            if p.math.is_some() {
                let (_, row) = font_metrics(self.ui, &p.format);
                format.line_height = Some(row + 2.0 * self.room);
            }
        }
        // A run in another font (code, a smaller marker) sits on the line's baseline: egui
        // aligns the bottoms of the runs' line boxes, so its box is made as much shorter as
        // its font's ascent is.
        if p.math.is_none()
            && format.font_id != self.line_format.font_id
            && format.valign != egui::Align::TOP
            && let (Some(own), Some(line)) = (format.line_height, self.line_format.line_height)
        {
            let (ascent, _) = font_metrics(self.ui, format);
            let factor = if format.valign == egui::Align::Center { 2.0 } else { 1.0 };
            let h = line + factor * (ascent - self.line_ascent);
            if h.is_finite() && h > 1.0 && (h - own).abs() > 0.01 {
                format.line_height = Some(h);
            }
        }
    }

    /// What is drawn in code over this piece's room: a checkbox, a bullet, an icon.
    fn note_drawn(&mut self, p: &Piece) {
        let chars = self.chars;
        if p.is_box {
            let (shown, checked) = (chars..chars.saturating_add(1), self.done);
            self.boxes.push(Checkbox { shown, checked, style: Arc::clone(&p.style) });
        }
        if p.is_bullet {
            self.bullets.push(Bullet { at: chars, style: Arc::clone(&p.style) });
        }
        if let Some(role) = p.icon {
            let name = match (role, self.kind) {
                (IconRole::Callout, Kind::Callout { kind: t, .. }) => t.class,
                (IconRole::Callout, _) => "callout-note",
                (IconRole::Fold, Kind::Callout { folded: true, .. }) => "chevron-right",
                (IconRole::Fold, _) => "chevron-down",
                (IconRole::Back, _) => "footnote-back",
            };
            // The em space of the room.
            let at = p.text.chars().position(|c| c == '\u{2003}').unwrap_or(0);
            self.icons.push(Icon { at: chars.saturating_add(at), name, role, style: Arc::clone(&p.style) });
        }
    }
}

/// The formulas laid out by `run` at their places in `galley`, `room` as in [`Run`].
fn place_formulas(
    ui: &egui::Ui,
    ready: bool,
    pending: Vec<(usize, MathLook)>,
    galley: &Galley,
    room: f32,
) -> Vec<Painted> {
    let mut maths = Vec::with_capacity(pending.len().saturating_add(1));
    for (c, m) in pending {
        let mut p = prepare_math(ui, ready, &m);
        // A placeholder made taller by `room` above and below sits `room` above the text's
        // baseline (both centred in the row).
        if let Some(b) = baseline_of(galley, c) {
            p.origin = vec2(b.x - m.layout.width * m.em, b.y + room);
        }
        maths.push(p);
    }
    maths
}

/// The boxes of a table row's cells, by column; a right-to-left table's (`turned`) from the
/// right, each one's box turned (the border between two columns on its left).
fn cell_boxes(
    look: &mut Look,
    kind: Kind,
    cols: Option<&Columns>,
    turned: bool,
) -> Vec<(f32, f32, Arc<ComputedStyle>)> {
    let (Some(c), Kind::Row(role)) = (cols, kind) else { return Vec::new() };
    let head = role == table::Role::Header;
    let tr = Node::with("tr", if head { &["head"] } else { &[] });
    let style = look.style(&[EDITOR, tr, Node::new(if head { "th" } else { "td" })]);
    let style = if turned { Arc::new(style.mirrored()) } else { style };
    (0..c.x.len())
        .filter_map(|k| {
            let x = if turned { c.mirrored_x(k)? } else { *c.x.get(k)? };
            Some((x, *c.w.get(k)?, Arc::clone(&style)))
        })
        .collect()
}

/// Whether each cell of a table row goes right to left (its own first strong character; a
/// cell without one left to right).
fn cell_ways(pieces: &[Piece]) -> Vec<bool> {
    let n = pieces.iter().filter_map(|p| p.cell).max().map_or(0, |m| m.saturating_add(1));
    (0..n)
        .map(|k| {
            let text: String = pieces.iter().filter(|p| p.cell == Some(k)).map(|p| p.text.as_str()).collect();
            pyrite_engine::model::line::direction(&text) == Some(Direction::Rtl)
        })
        .collect()
}

/// Lay out one block: its galley, the source map, the checkboxes to draw, and the line style.
/// A table row is placed on `cols` (its cells start at their column, aligned) and not wrapped.
fn layout_block(
    ui: &egui::Ui,
    look: &mut Look,
    block: &Block,
    kind: Kind,
    tex: &str,
    mode: Mode,
    active: bool,
    reveal: Option<(usize, usize)>,
    lead: f32,
    wrap: f32,
    cols: Option<&Columns>,
    notes: Option<&Footnotes>,
    dir: Direction,
) -> Layout {
    let (pieces, line_style, selection, rl) = pieces(look, block, kind, tex, mode, active, reveal, notes);
    // A right-to-left line's box is turned: its quote bar, its indent on the right.
    let line_style = if dir == Direction::Rtl { Arc::new(line_style.mirrored()) } else { line_style };
    let (pad, border) = (line_style.padding, line_style.border_width);
    let inner = (wrap - pad.left - pad.right - border.left - border.right).max(40.0);
    let wrapping = if cols.is_some() { TextWrapping::no_max_width() } else { TextWrapping::wrap_at_width(inner) };
    let room = math_room(ui, &pieces);
    let line_format = look.text_format(&line_style);
    let (line_ascent, _) = font_metrics(ui, &line_format);
    let own = if cols.is_some() { cell_widths(ui, &pieces) } else { Vec::new() };
    // A cell wider than its column: the row's cells wrap, each in its column.
    let wrapped = cols
        .is_some_and(|c| own.iter().enumerate().any(|(k, w)| c.w.get(k).is_some_and(|cw| *w > cw - 2.0 * c.pad + 0.5)));
    let mut run = Run {
        ui,
        kind,
        done: rl.elem.classes.contains(&"done"),
        room,
        line_format: &line_format,
        line_ascent,
        cols,
        own,
        cell_rtl: if cols.is_some() { cell_ways(&pieces) } else { Vec::new() },
        turned: cols.is_some() && dir == Direction::Rtl,
        job: LayoutJob { wrap: wrapping, ..LayoutJob::default() },
        segs: Vec::with_capacity(pieces.len()),
        boxes: Vec::new(),
        bullets: Vec::new(),
        icons: Vec::new(),
        pending: Vec::new(),
        backs: Vec::new(),
        chars: 0,
        x: 0.0,
        started: None,
        cells: Vec::new(),
        wrapped,
        marks: Vec::new(),
        carry: 0.0,
    };
    for p in &pieces {
        run.add(p);
    }
    let Run {
        mut job,
        mut segs,
        boxes,
        bullets,
        icons,
        pending,
        backs,
        chars,
        cells: cell_starts,
        marks,
        cell_rtl,
        ..
    } = run;
    // A rendered `$$` block: one placeholder as tall as the formula, which is centred on it.
    let block_math = rl.math.as_deref().map(|tex| {
        let m = block_math_look(look, &rl.elem, tex);
        let h = ((m.layout.ascent + m.layout.descent) * m.em).ceil().max(line_style.font_size);
        let mut format = look.text_format(&line_style);
        format.line_height = Some(h);
        // The line paints its own background (a callout's): the placeholder adds none over it.
        format.background = egui::Color32::TRANSPARENT;
        job.append("\u{200b}", 0.0, format);
        segs.push(Seg { shown: chars..chars.saturating_add(1), source: 0..block.text.len(), verbatim: false });
        m
    });
    if job.text.is_empty() {
        // An empty line still has the height of its font.
        job.append("", 0.0, look.text_format(&line_style));
    }
    if lead > 0.0
        && let Some(first) = job.sections.first_mut()
    {
        first.leading_space = lead;
    }
    let turned = dir == Direction::Rtl;
    let cut =
        cols.filter(|_| wrapped).and_then(|c| super::cells::wrap_cells(ui.ctx(), &job, &marks, c, &cell_rtl, turned));
    let (galley, bidi) = match cut {
        Some((g, b)) => (g, Some(Arc::new(b))),
        None => match right_to_left(ui, &job, inner, cols.is_some(), &cell_starts, dir) {
            Some((g, b)) => (g, Some(b)),
            None => (ui.ctx().fonts_mut(|f| f.layout_job(job)), None),
        },
    };
    let above = if block_math.is_none() { (line_leading(ui, &line_format) / 2.0).round() } else { 0.0 };
    let above = if above >= 1.0 && above.is_finite() { above } else { 0.0 };
    let galley = half_leading(galley, above);
    if bidi.is_some() {
        crate::bidi::already_shown(ui.ctx(), &galley);
    }
    let mut maths = place_formulas(ui, look.fonts_ready, pending, &galley, room);
    if let Some(m) = block_math {
        let mut p = prepare_math(ui, look.fonts_ready, &m);
        let h = (m.layout.ascent + m.layout.descent) * m.em;
        let x = block_math_x(ui, look, block, &line_style, inner, m.layout.width * m.em);
        p.origin = vec2(x, (galley.size().y - h) / 2.0 + m.layout.ascent * m.em);
        maths.push(p);
    }
    // The last line of a `$$` block being edited: its formula under it, where it will show.
    let preview = matches!(kind, Kind::Math { preview: true, .. }).then(|| {
        let m = block_math_look(look, &rl.elem, tex);
        let mut formula = prepare_math(ui, look.fonts_ready, &m);
        let h = (m.layout.ascent + m.layout.descent) * m.em;
        let x = block_math_x(ui, look, block, &line_style, inner, m.layout.width * m.em);
        formula.origin = vec2(x, galley.size().y + PREVIEW_GAP + m.layout.ascent * m.em);
        Preview { formula, height: h + 2.0 * PREVIEW_GAP }
    });
    let cells = cell_boxes(look, kind, cols, dir == Direction::Rtl);
    let backs = inline_boxes(&galley, &backs);
    Layout {
        galley,
        segs,
        boxes,
        bullets,
        icons,
        links: rl.links,
        style: line_style,
        selection,
        maths,
        preview,
        lead,
        above,
        backs,
        cells,
        bidi,
    }
}

/// A line going right to left or holding right-to-left text, laid out in its order
/// ([`crate::bidi`]): its galley and how it shows. `None` for a line without (egui's layout is
/// right). A line goes the way `dir` its source goes; a table row's cells are each ordered on
/// their own (a cell without a strong character left to right), from the right in a table
/// going right to left (`dir`), and don't wrap.
fn right_to_left(
    ui: &egui::Ui,
    job: &LayoutJob,
    inner: f32,
    table: bool,
    cells: &[usize],
    dir: Direction,
) -> Option<(Arc<Galley>, Arc<crate::bidi::Bidi>)> {
    if !crate::bidi::has_rtl(&job.text) && dir == Direction::Ltr {
        return None;
    }
    let req = crate::bidi::Request {
        job,
        width: if table { f32::INFINITY } else { inner },
        fallback: Direction::Ltr,
        base: (!table).then_some(dir),
        turned: table && dir == Direction::Rtl,
        cells: if table { cells } else { &[] },
        frame: (!table).then_some((0.0, inner, egui::Align::Min)),
    };
    let shown = crate::bidi::lay_out(ui.ctx(), &req)?;
    let bidi = Arc::new(crate::bidi::Bidi::from(&shown));
    Some((shown.galley, bidi))
}

impl Editor {
    /// The layout of block `i`, from the cache when nothing it depends on changed.
    pub(super) fn layout(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        block: &Arc<Block>,
        kind: Kind,
        tex: &str,
        mode: Mode,
        active: bool,
        reveal: Option<(usize, usize)>,
        lead: f32,
        wrap: f32,
        cols: Option<&Columns>,
        notes: Option<&Footnotes>,
        dir: Direction,
    ) -> Arc<Layout> {
        let rtl = dir == Direction::Rtl;
        let key = LayoutKey {
            rtl,
            notes: notes.filter(|_| mode == Mode::Reading).map_or(0, Footnotes::key),
            active,
            reveal,
            lead: lead.to_bits(),
            mode,
            wrap: wrap.to_bits(),
            theme: look.theme.version(),
            fonts: look.fonts_key(),
            kind,
            cols: cols.map_or(0, Columns::key),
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
        let layout =
            Arc::new(layout_block(ui, look, block, kind, tex, mode, active, reveal, lead, wrap, cols, notes, dir));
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
        let (p, line, _, _) = pieces(look, block, Kind::Row(role), "", mode, false, None, None);
        let inset = line.padding.left + line.padding.right + line.border_width.left + line.border_width.right;
        let widths = Arc::new(Widths { text: cell_widths(ui, &p), word: word_widths(ui, &p), inset });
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

    /// The lines, as last placed, that show a formula's preview under them (tests).
    pub fn previewed(&self) -> Vec<usize> {
        self.lines.iter().filter(|l| l.layout.preview.is_some()).map(|l| l.block).collect()
    }

    /// Where line `block`'s first embed is on screen (tests).
    pub fn embed_rect(&self, block: usize) -> Option<Rect> {
        self.lines.iter().find(|l| l.block == block)?.embeds.first().map(|(r, _)| *r)
    }

    /// Line `block`'s inline boxes on screen, and the baselines of its glyphs (tests).
    pub fn inline_boxes_of(&self, block: usize) -> (Vec<Rect>, Vec<f32>) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), Vec::new()) };
        let boxes = line.layout.backs.iter().map(|(r, _)| r.translate(line.origin.to_vec2())).collect();
        let galley = line.galley();
        let rows = galley.rows.iter();
        let baselines = rows.flat_map(|r| r.row.glyphs.iter().map(|g| line.origin.y + r.pos.y + g.pos.y)).collect();
        (boxes, baselines)
    }

    /// Where source offset `off` of line `block` is on screen: its caret's x (tests).
    pub fn x_of(&self, doc: &Document, block: usize, off: usize) -> Option<f32> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        Some(line.caret_rect(&doc.block(block)?.text, off).left())
    }

    /// The language shown on line `block` (a code block's first line), as last placed (tests).
    pub fn code_label_of(&self, block: usize) -> Option<String> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        line.code_label.as_ref().map(|g| g.text().to_string())
    }

    /// The centres of line `block`'s bullets on screen (tests).
    pub fn bullets_of(&self, block: usize) -> Vec<Pos2> {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return Vec::new() };
        line.layout.bullets.iter().map(|b| super::paint::bullet_center(line, b)).collect()
    }

    /// Line `block`'s task boxes and icons on screen, and its first glyph's baseline (tests).
    pub fn marks_of(&self, block: usize) -> (Vec<Rect>, Option<f32>) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), None) };
        let boxes = line.layout.boxes.iter().map(|b| super::paint::checkbox_rect(line, b));
        let icons = line.layout.icons.iter().map(|ic| super::hit::icon_rect(line, ic));
        let baseline = super::paint::baseline_of(line.galley(), 0).map(|b| line.origin.y + b.y);
        (boxes.chain(icons).collect(), baseline)
    }

    /// Line `block`'s text room on screen (its box less its padding and borders), and the top
    /// and bottom of its first row's glyphs (the fonts' ascent and descent) (tests).
    pub fn text_band_of(&self, block: usize) -> Option<(Rect, f32, f32)> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        let row = line.galley().rows.first()?;
        let y = line.origin.y + row.pos.y;
        let top = row.row.glyphs.iter().map(|g| g.pos.y - g.font_face_ascent).fold(f32::INFINITY, f32::min);
        let bottom =
            row.row.glyphs.iter().map(|g| g.pos.y - g.font_face_ascent + g.font_face_height).fold(f32::MIN, f32::max);
        let room = line.frame - crate::look::inset(&line.layout.style);
        Some((room, y + top, y + bottom))
    }

    /// What line `block` embeds, as last placed: `image`, `note` or `missing`, with its size;
    /// and whether its text is hidden (tests).
    pub fn embeds_of(&self, block: usize) -> (Vec<(&'static str, Vec2)>, bool) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), false) };
        let kinds = line
            .embeds
            .iter()
            .map(|(r, e)| {
                let k = match e {
                    crate::embeds::Shown::Image(..) => "image",
                    crate::embeds::Shown::Note(..) => "note",
                    crate::embeds::Shown::Missing(..) => "missing",
                    crate::embeds::Shown::Diagram(d, _) if d.is_error() => "diagram-error",
                    crate::embeds::Shown::Diagram(..) => "diagram",
                    crate::embeds::Shown::Query(q, _) if q.is_error() => "query-error",
                    crate::embeds::Shown::Query(..) => "query",
                    crate::embeds::Shown::Sound(..) => "audio",
                    crate::embeds::Shown::Video(..) => "video",
                    crate::embeds::Shown::Remote(..) => "remote",
                };
                (k, r.size())
            })
            .collect();
        (kinds, line.hide_text)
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
