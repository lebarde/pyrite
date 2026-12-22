//! Right-to-left text (Arabic, Hebrew) in the window.
//!
//! egui shapes text (its harfrust joins Arabic letters) but lays it out left to right in the
//! order of the characters: a line of Hebrew would read backwards, a word at a time. Here the
//! text is put in order by Unicode's bidirectional algorithm ([`order`]), laid out by egui in
//! that order, and made into a galley whose glyphs are in the text's order again, each where
//! it shows ([`shape`]).
//!
//! - The editor lays out its lines this way ([`lay_out`]) and keeps, for each character,
//!   whether it is shown right to left: its caret, clicks and selection follow ([`caret_rect`],
//!   [`hit`], [`selection`]).
//! - Every other text the window paints (labels, buttons, lists, fields) is put in order once
//!   painted, by an egui plugin ([`install`]) that swaps the galley of each text shape holding
//!   right-to-left characters. Their widgets measured the text as egui laid it out: the same
//!   glyphs, so the same width. The text field with the focus gets its caret, selection,
//!   clicks and arrows mended the same way ([`field`]).

mod field;
mod order;
mod shape;

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use egui::epaint::text::PlacedRow;
use egui::epaint::text::cursor::CCursor;
use egui::{Galley, Pos2, Rect, Shape, pos2};
use pyrite_engine::model::line::Direction;

pub(crate) use order::has_rtl;
pub(crate) use shape::{Request, lay_out};

use crate::rows::{caret_row, covered, rows};

/// How a line laid out by [`lay_out`] shows its characters: what its caret needs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bidi {
    /// Whether each character (galley index) is shown right to left.
    pub(crate) rtl: Vec<bool>,
    /// The line goes right to left: an empty row's caret is at its right.
    pub(crate) base_rtl: bool,
}

impl From<&shape::Shown> for Bidi {
    fn from(s: &shape::Shown) -> Bidi {
        Bidi { rtl: s.rtl.clone(), base_rtl: s.base_rtl }
    }
}

/// The direction a text in the window takes when it has no strong character: the language's.
pub(crate) fn ui_direction() -> Direction {
    if pyrite_i18n::language().rtl() { Direction::Rtl } else { Direction::Ltr }
}

/// Put every text the window paints in its order from now on (see the module's doc).
pub(crate) fn install(ctx: &egui::Context) {
    ctx.add_plugin(Plugin::default());
}

/// Tell the plugin that `galley` is already in order (an editor line from [`lay_out`]).
pub(crate) fn already_shown(ctx: &egui::Context, galley: &Arc<Galley>) {
    ctx.with_plugin(|p: &mut Plugin| {
        p.ready.insert(Arc::as_ptr(galley) as usize, Arc::downgrade(galley));
    });
}

/// The egui plugin of [`install`].
#[derive(Default)]
pub(crate) struct Plugin {
    /// The galleys painted at the last frame, by address, and what shows for them (`None`: as
    /// they are). Each keeps its galley alive, so that an address isn't reused meanwhile.
    seen: HashMap<usize, Seen>,
    /// Galleys already in order, by address.
    ready: HashMap<usize, Weak<Galley>>,
    /// The text field with the focus, when it holds right-to-left text ([`field`]).
    field: Option<field::Field>,
}

struct Seen {
    source: Arc<Galley>,
    shown: Option<(Arc<Galley>, Arc<Bidi>)>,
    used: bool,
}

impl egui::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "pyrite::bidi"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        field::turn_arrows(ctx, self.field.as_ref(), input);
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let mut laid_out = false;
        let mut frame = field::Frame::new(ctx, self.field.take());
        for clipped in &mut output.shapes {
            self.visit(ctx, &mut clipped.shape, &mut laid_out, &mut frame);
        }
        self.field = frame.finish(ctx);
        self.seen.retain(|_, s| std::mem::take(&mut s.used));
        self.ready.retain(|_, w| w.strong_count() > 0);
        if laid_out {
            // Its glyphs may have reached the font atlas after this frame's textures were
            // collected: the next frame shows them.
            ctx.request_repaint();
        }
    }
}

impl Plugin {
    fn visit(&mut self, ctx: &egui::Context, shape: &mut Shape, laid_out: &mut bool, frame: &mut field::Frame) {
        match shape {
            Shape::Vec(shapes) => {
                for s in shapes {
                    self.visit(ctx, s, laid_out, frame);
                }
            }
            Shape::Text(t) => {
                let Some((g, bidi)) = self.shown(ctx, &t.galley, laid_out) else { return };
                t.galley = g;
                // A focused field's selection goes under its text.
                let under = frame.text(ctx, t.pos, &t.galley, &bidi);
                if !under.is_empty() {
                    let text = std::mem::replace(shape, Shape::Noop);
                    *shape = Shape::Vec(under.into_iter().chain([text]).collect());
                }
            }
            Shape::LineSegment { .. } => frame.caret(shape),
            _ => {}
        }
    }

    /// What shows for `g`: `None` when it is right as it is.
    fn shown(&mut self, ctx: &egui::Context, g: &Arc<Galley>, laid_out: &mut bool) -> Option<(Arc<Galley>, Arc<Bidi>)> {
        let key = Arc::as_ptr(g) as usize;
        if self.ready.get(&key).and_then(Weak::upgrade).is_some_and(|r| Arc::ptr_eq(&r, g)) {
            return None;
        }
        if let Some(s) = self.seen.get_mut(&key)
            && Arc::ptr_eq(&s.source, g)
        {
            s.used = true;
            return s.shown.clone();
        }
        let shown = (!g.elided && has_rtl(g.text()))
            .then(|| {
                self.same_text(g).or_else(|| {
                    let s = lay_out(ctx, &request_for(g))?;
                    *laid_out = true;
                    let bidi = Arc::new(Bidi::from(&s));
                    Some((s.galley, bidi))
                })
            })
            .flatten();
        self.seen.insert(key, Seen { source: Arc::clone(g), shown: shown.clone(), used: true });
        shown
    }

    /// What shows for a copy of `g` painted already. egui copies a galley at every frame to
    /// paint it faded (a pane without the focus, a disabled button), sharing its job: laid out
    /// again each time, it would ask for a frame more each time, and the window never rest.
    fn same_text(&self, g: &Galley) -> Option<(Arc<Galley>, Arc<Bidi>)> {
        let copy = |s: &&Seen| Arc::ptr_eq(&s.source.job, &g.job) && s.source.rect == g.rect;
        self.seen.values().find(copy)?.shown.clone()
    }
}

/// How a galley egui laid out is laid out again in order: as wide, its rows where egui put
/// them (a paragraph going right to left from the right).
fn request_for(g: &Galley) -> Request<'_> {
    let job = &g.job;
    let width = if g.rows.len() > 1 && job.wrap.max_width.is_finite() { job.wrap.max_width } else { f32::INFINITY };
    Request {
        job,
        width,
        fallback: ui_direction(),
        base: None,
        turned: false,
        cells: &[],
        frame: Some((g.rect.min.x, g.rect.width(), job.halign)),
    }
}

impl Bidi {
    /// Whether character `c` is shown right to left (past the text: the line's way).
    pub(crate) fn rtl(&self, c: usize) -> bool {
        self.rtl.get(c).copied().unwrap_or(self.base_rtl)
    }
}

/// The caret before character `c` (zero wide, the row's height), from the galley's top-left.
/// In a line laid out by [`lay_out`] (`bidi`): at the side of the character after it where
/// its writing starts (a right-to-left one's right), past a row's end at the end of its last
/// character. Else where egui puts it.
pub(crate) fn caret_rect(galley: &Galley, bidi: Option<&Bidi>, c: usize, ahead: bool) -> Rect {
    let Some((bidi, (start, row))) = bidi.zip(caret_row(galley, c)) else {
        return galley.pos_from_cursor(CCursor { index: c.into(), prefer_next_row: ahead });
    };
    let glyphs = &row.row.glyphs;
    let k = c.saturating_sub(start);
    let x = match (glyphs.get(k), k.checked_sub(1).and_then(|p| glyphs.get(p))) {
        (Some(g), _) if bidi.rtl(c) => g.max_x(),
        (Some(g), _) => g.pos.x,
        (None, Some(g)) if bidi.rtl(c.saturating_sub(1)) => g.pos.x,
        (None, Some(g)) => g.max_x(),
        (None, None) => 0.0,
    };
    let top = row.pos.y;
    Rect::from_min_max(pos2(row.pos.x + x, top), pos2(row.pos.x + x, top + row.row.size.y))
}

/// The character before which a click at `p` (from the galley's top-left) puts the caret. In
/// a line laid out by [`lay_out`]: the nearest edge of a character on the row under it, by
/// the side it is on. Else where egui puts it.
pub(crate) fn hit(galley: &Galley, bidi: Option<&Bidi>, p: Pos2) -> usize {
    let Some(bidi) = bidi else { return galley.cursor_from_pos(p.to_vec2()).index.0 };
    let Some((start, row)) = nearest_row(galley, p) else { return 0 };
    let x = p.x - row.pos.x;
    let mut nearest = (f32::INFINITY, start);
    for (k, g) in row.row.glyphs.iter().enumerate() {
        let c = start.saturating_add(k);
        let (left, right) = if bidi.rtl(c) { (c.saturating_add(1), c) } else { (c, c.saturating_add(1)) };
        for (edge, at) in [(g.pos.x, left), (g.max_x(), right)] {
            let d = (edge - x).abs();
            if d < nearest.0 {
                nearest = (d, at);
            }
        }
    }
    nearest.1
}

/// The character of `galley` whose glyph is under `p` (from the galley's top-left), between its
/// left and right edges; `None` beside the text. Rows have gaps between them: the nearest counts.
pub(crate) fn char_under(galley: &Galley, p: Pos2) -> Option<usize> {
    let (start, row) = nearest_row(galley, p)?;
    let x = p.x - row.pos.x;
    row.row.glyphs.iter().position(|g| g.pos.x <= x && x < g.max_x()).map(|k| start.saturating_add(k))
}

/// The row under `p`, or the nearest one: the rows of a table row's cells are side by side,
/// not in order from top to bottom.
fn nearest_row(galley: &Galley, p: Pos2) -> Option<(usize, &PlacedRow)> {
    let mut best: Option<((f32, f32), (usize, &PlacedRow))> = None;
    for (start, row) in rows(galley) {
        let (top, bottom) = (row.pos.y, row.pos.y + row.row.size.y);
        let dy = if p.y < top {
            top - p.y
        } else if p.y >= bottom {
            p.y - bottom + 0.001
        } else {
            0.0
        };
        let (left, right) = (row.pos.x, row.pos.x + row.row.size.x);
        let dx = (left - p.x).max(p.x - right).max(0.0);
        if best.is_none_or(|(d, _)| (dy, dx) < d) {
            best = Some(((dy, dx), (start, row)));
        }
    }
    best.map(|(_, r)| r)
}

/// The selection of characters `from..to` of `galley`, from its top-left: on each row, the
/// rectangles around them (more than one where directions mix, in a line laid out by
/// [`lay_out`]); with `to_eol`, a mark past the end of the last row's text (the line break is
/// selected: on its left in a right-to-left line).
pub(crate) fn selection(galley: &Galley, bidi: Option<&Bidi>, from: usize, to: usize, to_eol: bool) -> Vec<Rect> {
    /// How wide the mark of a selected line break is.
    const EOL: f32 = 6.0;
    let rtl = |c: usize| bidi.is_some_and(|b| b.rtl(c));
    let mut out = Vec::new();
    let last = galley.rows.len().saturating_sub(1);
    for (i, (start, row)) in rows(galley).enumerate() {
        let end = start.saturating_add(row.row.glyphs.len());
        let mut parts = covered(row, start, from..to, rtl);
        if to_eol && i == last && to >= end && from <= end {
            let text = covered(row, start, start..end, |_| false);
            let (lo, hi) = (text.first().map_or(0.0, |p| p.0), text.last().map_or(0.0, |p| p.1));
            parts.push(if bidi.is_some_and(|b| b.base_rtl) { (lo - EOL, lo) } else { (hi, hi + EOL) });
        }
        let (top, h) = (row.pos.y, row.row.size.y);
        out.extend(
            parts.into_iter().map(|(a, b)| Rect::from_min_max(pos2(row.pos.x + a, top), pos2(row.pos.x + b, top + h))),
        );
    }
    out
}

#[cfg(test)]
mod tests;
