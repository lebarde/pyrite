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
//!   [`hit`], [`spans`]).
//! - Every other text the window paints (labels, buttons, lists, fields) is put in order once
//!   painted, by an egui plugin ([`install`]) that swaps the galley of each text shape holding
//!   right-to-left characters. Their widgets measured the text as egui laid it out: the same
//!   glyphs, so the same width; a text field's caret still follows egui's layout.

mod order;
mod shape;

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use egui::epaint::text::cursor::CCursor;
use egui::{Galley, Pos2, Rect, Shape, pos2};
use pyrite_engine::model::line::Direction;

pub(crate) use order::has_rtl;
pub(crate) use shape::{Request, lay_out};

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
}

struct Seen {
    source: Arc<Galley>,
    shown: Option<Arc<Galley>>,
    used: bool,
}

impl egui::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "pyrite::bidi"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let mut laid_out = false;
        for clipped in &mut output.shapes {
            self.visit(ctx, &mut clipped.shape, &mut laid_out);
        }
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
    fn visit(&mut self, ctx: &egui::Context, shape: &mut Shape, laid_out: &mut bool) {
        match shape {
            Shape::Vec(shapes) => {
                for s in shapes {
                    self.visit(ctx, s, laid_out);
                }
            }
            Shape::Text(t) => {
                if let Some(g) = self.shown(ctx, &t.galley, laid_out) {
                    t.galley = g;
                }
            }
            _ => {}
        }
    }

    /// What shows for `g`: `None` when it is right as it is.
    fn shown(&mut self, ctx: &egui::Context, g: &Arc<Galley>, laid_out: &mut bool) -> Option<Arc<Galley>> {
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
        let shown = (!g.elided && has_rtl(g.text())).then(|| lay_out(ctx, &request_for(g))).flatten().map(|s| {
            *laid_out = true;
            s.galley
        });
        self.seen.insert(key, Seen { source: Arc::clone(g), shown: shown.clone(), used: true });
        shown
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
        cells: &[],
        frame: Some((g.rect.min.x, g.rect.width(), job.halign)),
    }
}

/// Each row of `galley` with the galley index of its first character.
fn rows(galley: &Galley) -> impl Iterator<Item = (usize, &egui::epaint::text::PlacedRow)> {
    galley.rows.iter().scan(0usize, |at, row| {
        let start = *at;
        *at = at.saturating_add(row.char_count_including_newline().0);
        Some((start, row))
    })
}

/// The row of `galley` the caret before character `c` is on, and its first character.
fn row_of(galley: &Galley, c: usize) -> Option<(usize, &egui::epaint::text::PlacedRow)> {
    let last = galley.rows.len().saturating_sub(1);
    rows(galley).enumerate().find_map(|(i, (start, row))| {
        let end = start.saturating_add(row.row.glyphs.len());
        (c < end || (c == end && (row.ends_with_newline || i == last))).then_some((start, row))
    })
}

/// The caret before character `c` (zero wide, the row's height), from the galley's top-left:
/// at the side of the character after it where its writing starts (a right-to-left one's
/// right), at the end of the row's last character past a row's end.
pub(crate) fn caret_rect(galley: &Galley, bidi: &Bidi, c: usize) -> Rect {
    let Some((start, row)) = row_of(galley, c) else { return galley.pos_from_cursor(CCursor::new(c)) };
    let glyphs = &row.row.glyphs;
    let rtl = |i: usize| bidi.rtl.get(i).copied().unwrap_or(bidi.base_rtl);
    let k = c.saturating_sub(start);
    let x = match (glyphs.get(k), k.checked_sub(1).and_then(|p| glyphs.get(p))) {
        (Some(g), _) => {
            if rtl(c) {
                g.max_x()
            } else {
                g.pos.x
            }
        }
        (None, Some(g)) => {
            if rtl(c.saturating_sub(1)) {
                g.pos.x
            } else {
                g.max_x()
            }
        }
        (None, None) => 0.0,
    };
    let top = row.pos.y;
    Rect::from_min_max(pos2(row.pos.x + x, top), pos2(row.pos.x + x, top + row.row.size.y))
}

/// The character before which a click at `p` (from the galley's top-left) puts the caret: the
/// nearest edge of a character on the row under it, by the side it is on.
pub(crate) fn hit(galley: &Galley, bidi: &Bidi, p: Pos2) -> usize {
    let mut best: Option<(usize, &egui::epaint::text::PlacedRow)> = None;
    for (start, row) in rows(galley) {
        best = Some((start, row));
        if p.y < row.pos.y + row.row.size.y {
            break;
        }
    }
    let Some((start, row)) = best else { return 0 };
    let x = p.x - row.pos.x;
    let mut nearest = (f32::INFINITY, start);
    for (k, g) in row.row.glyphs.iter().enumerate() {
        let c = start.saturating_add(k);
        let rtl = bidi.rtl.get(c).copied().unwrap_or(false);
        let (left, right) = if rtl { (c.saturating_add(1), c) } else { (c, c.saturating_add(1)) };
        for (edge, at) in [(g.pos.x, left), (g.max_x(), right)] {
            let d = (edge - x).abs();
            if d < nearest.0 {
                nearest = (d, at);
            }
        }
    }
    nearest.1
}

/// The selection of characters `from..to` on each row of `galley`: the rectangles around its
/// characters (one or more on a row, where directions mix), from the galley's top-left; with
/// `to_eol`, a mark past the end of the last row's text (the line break is selected).
pub(crate) fn spans(galley: &Galley, bidi: &Bidi, from: usize, to: usize, to_eol: bool) -> Vec<Rect> {
    /// How wide the mark of a selected line break is.
    const EOL: f32 = 6.0;
    let mut out = Vec::new();
    let last = galley.rows.len().saturating_sub(1);
    for (i, (start, row)) in rows(galley).enumerate() {
        let glyphs = &row.row.glyphs;
        let end = start.saturating_add(glyphs.len());
        let mut xs: Vec<(f32, f32)> = (from.max(start)..to.min(end))
            .filter_map(|c| glyphs.get(c.saturating_sub(start)))
            .map(|g| (g.pos.x, g.max_x()))
            .collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f32, f32)> = Vec::new();
        for (a, b) in xs {
            match merged.last_mut() {
                Some(m) if a <= m.1 + 0.5 => m.1 = m.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        if to_eol && i == last && to >= end && from <= end {
            let (lo, hi) = glyphs
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), g| (lo.min(g.pos.x), hi.max(g.max_x())));
            let (lo, hi) = if lo.is_finite() { (lo, hi) } else { (0.0, 0.0) };
            merged.push(if bidi.base_rtl { (lo - EOL, lo) } else { (hi, hi + EOL) });
        }
        let (top, h) = (row.pos.y, row.row.size.y);
        out.extend(
            merged.into_iter().map(|(a, b)| Rect::from_min_max(pos2(row.pos.x + a, top), pos2(row.pos.x + b, top + h))),
        );
    }
    out
}

#[cfg(test)]
mod tests;
