//! A line's pieces laid out as one text: the job given to the fonts (a cell's text at its
//! column, a formula's room, every font on one baseline), the map from the characters shown to
//! the source, and what is drawn in code over the text.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Galley, Rect, vec2};
use pyrite_engine::model::line::Direction;
use pyrite_engine::model::{Block, BlockKind};
use pyrite_engine::render::{Display, Elem, math, table};
use pyrite_engine::style::{ComputedStyle, Node};

use super::EDITOR;
use super::layout::{Bullet, Checkbox, Columns, Icon, Kind, Layout, Painted, Preview, Seg};
use super::paint::{MathLook, baseline_of, prepare_math};
use super::pieces::{Dressed, IconRole, Piece, Showing, boxed, cell_ways, cell_widths, line_node};
use crate::look::{Look, tint};

/// The room a line is laid out in.
#[derive(Clone, Copy)]
pub(super) struct Room<'a> {
    /// Where its first row starts (a line that goes on with the paragraph before it).
    pub(super) lead: f32,
    /// The width it wraps at, its box's padding and borders included.
    pub(super) wrap: f32,
    /// A rendered table's columns: its row's cells are placed on them.
    pub(super) cols: Option<&'a Columns>,
    /// The way it goes.
    pub(super) dir: Direction,
}

/// The least width a line's text gets, however deep its box is.
pub(super) const MIN_TEXT_WIDTH: f32 = 40.0;

/// Lay out one line: its text, the map to its source, what is drawn over it, its style.
pub(super) fn layout_block(ui: &egui::Ui, look: &mut Look, line: &Showing<'_>, at: &Room<'_>) -> Layout {
    let Dressed { pieces, style, selection, rendered } = line.dressed(look);
    // A right-to-left line's box is turned: its quote bar, its indent on the right.
    let style = if at.dir == Direction::Rtl { Arc::new(style.mirrored()) } else { style };
    let (pad, border) = (style.padding, style.border_width);
    let inner = (at.wrap - pad.left - pad.right - border.left - border.right).max(MIN_TEXT_WIDTH);
    let format = look.text_format(&style);
    let done = rendered.elem.classes.contains(&"done");
    let mut run = Run::new(ui, line.kind, done, &format, &pieces, at, inner);
    pieces.iter().for_each(|p| run.add(p));
    let formula = rendered.math.as_deref().map(|tex| block_math_look(look, &rendered.elem, tex));
    if let Some(m) = &formula {
        run.add_block_formula(m, line.block.text.len(), style.font_size);
    }
    let (galley, bidi) = run.laid_out(at, inner);
    let above = if formula.is_none() { half_leading(ui, &format) } else { 0.0 };
    let galley = lowered(galley, above);
    if bidi.is_some() {
        crate::bidi::already_shown(ui.ctx(), &galley);
    }
    let height = galley.size().y;
    let mut maths = place_formulas(ui, look.fonts_ready, run.pending, &galley, run.room);
    if let Some(m) = &formula {
        maths.push(block_formula(ui, look, line.block, &style, inner, m, (height - height_of(m)) / 2.0));
    }
    // The last line of a `$$` block being edited: its formula under it, where it will show.
    let preview = matches!(line.kind, Kind::Math { preview: true, .. }).then(|| {
        let m = block_math_look(look, &rendered.elem, line.tex);
        let formula = block_formula(ui, look, line.block, &style, inner, &m, height + PREVIEW_GAP);
        Preview { formula, height: height_of(&m) + 2.0 * PREVIEW_GAP }
    });
    Layout {
        cells: cell_boxes(look, line.kind, at.cols, at.dir == Direction::Rtl),
        backs: inline_boxes(&galley, &run.backs),
        galley,
        segs: run.segs,
        boxes: run.boxes,
        bullets: run.bullets,
        icons: run.icons,
        links: rendered.links,
        style,
        selection,
        maths,
        preview,
        lead: at.lead,
        above,
        bidi,
    }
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

impl<'a> Run<'a> {
    /// An empty run for a line of `kind` in `format`, whose `pieces` will be added.
    fn new(
        ui: &'a egui::Ui,
        kind: Kind,
        done: bool,
        format: &'a egui::TextFormat,
        pieces: &[Piece],
        at: &Room<'a>,
        inner: f32,
    ) -> Self {
        let cols = at.cols;
        let own = if cols.is_some() { cell_widths(ui, pieces) } else { Vec::new() };
        let too_wide = |c: &Columns, k: usize, w: f32| c.w.get(k).is_some_and(|cw| w > cw - 2.0 * c.pad + 0.5);
        Run {
            ui,
            kind,
            done,
            room: math_room(ui, pieces),
            line_format: format,
            line_ascent: font_metrics(ui, format).0,
            cols,
            wrapped: cols.is_some_and(|c| own.iter().enumerate().any(|(k, w)| too_wide(c, k, *w))),
            own,
            cell_rtl: if cols.is_some() { cell_ways(pieces) } else { Vec::new() },
            turned: cols.is_some() && at.dir == Direction::Rtl,
            job: LayoutJob {
                wrap: if cols.is_some() { TextWrapping::no_max_width() } else { TextWrapping::wrap_at_width(inner) },
                ..LayoutJob::default()
            },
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
            marks: Vec::new(),
            carry: 0.0,
        }
    }

    /// The rendered `$$` block a line of `len` bytes ends: one placeholder as tall as the
    /// formula `m`, which is centred on it.
    fn add_block_formula(&mut self, m: &MathLook, len: usize, font_size: f32) {
        let mut format = self.line_format.clone();
        format.line_height = Some(height_of(m).ceil().max(font_size));
        // The line paints its own background (a callout's): the placeholder adds none over it.
        format.background = egui::Color32::TRANSPARENT;
        self.job.append("\u{200b}", 0.0, format);
        let shown = self.chars..self.chars.saturating_add(1);
        self.segs.push(Seg { shown, source: 0..len, verbatim: false });
    }

    /// The text laid out by the fonts, and how it shows when some of it goes right to left.
    fn laid_out(&mut self, at: &Room<'_>, inner: f32) -> (Arc<Galley>, Option<Arc<crate::bidi::Bidi>>) {
        let mut job = std::mem::take(&mut self.job);
        if job.text.is_empty() {
            // An empty line still has the height of its font.
            job.append("", 0.0, self.line_format.clone());
        }
        if at.lead > 0.0
            && let Some(first) = job.sections.first_mut()
        {
            first.leading_space = at.lead;
        }
        let ctx = self.ui.ctx();
        if let Some(c) = self.cols.filter(|_| self.wrapped)
            && let Some((galley, bidi)) =
                super::cells::wrap_cells(ctx, &job, &self.marks, c, &self.cell_rtl, at.dir == Direction::Rtl)
        {
            return (galley, Some(Arc::new(bidi)));
        }
        match right_to_left(self.ui, &job, inner, self.cols.is_some(), &self.cells, at.dir) {
            Some((galley, bidi)) => (galley, Some(bidi)),
            None => (ctx.fonts_mut(|f| f.layout_job(job)), None),
        }
    }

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

/// A font's ascent (its baseline under the row's top) and its row height.
fn font_metrics(ui: &egui::Ui, format: &egui::TextFormat) -> (f32, f32) {
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(LayoutJob::single_section("x".into(), format.clone())));
    let ascent = galley.rows.first().and_then(|r| r.row.glyphs.first()).map_or(0.0, |g| g.pos.y);
    (ascent, galley.size().y)
}

/// Half the leading of a line in `format` (its line height less its font's own height), in
/// whole points: how far its rows are [`lowered`].
fn half_leading(ui: &egui::Ui, format: &egui::TextFormat) -> f32 {
    let natural = egui::TextFormat { line_height: None, ..format.clone() };
    let (_, own) = font_metrics(ui, &natural);
    let half = (format.line_height.map_or(0.0, |h| (h - own).max(0.0)) / 2.0).round();
    if half >= 1.0 && half.is_finite() { half } else { 0.0 }
}

/// The galley's rows moved down by `half` (a whole number of points): egui puts a row's leading under its
/// text, CSS half above and half below, which centres the text in its line (in a table's
/// cell, a callout's box). The galley keeps its size: the last row's lower half of leading
/// is what goes past it.
fn lowered(mut galley: Arc<Galley>, half: f32) -> Arc<Galley> {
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

/// The formula of the `$$` block `block` ends, ready to paint: across the line as
/// [`block_math_x`] says, from `top` down.
fn block_formula(
    ui: &egui::Ui,
    look: &Look,
    block: &Block,
    style: &ComputedStyle,
    inner: f32,
    m: &MathLook,
    top: f32,
) -> Painted {
    let mut formula = prepare_math(ui, look.fonts_ready, m);
    let x = block_math_x(ui, look, block, style, inner, m.layout.width * m.em);
    formula.origin = vec2(x, top + m.layout.ascent * m.em);
    formula
}

/// How tall a formula is.
fn height_of(m: &MathLook) -> f32 {
    (m.layout.ascent + m.layout.descent) * m.em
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

/// The most columns a `$$` block is indented by (deeper lines are centred as at that depth).
const MAX_MATH_INDENT: usize = 64;

/// The room above and below a previewed formula.
const PREVIEW_GAP: f32 = 6.0;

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
