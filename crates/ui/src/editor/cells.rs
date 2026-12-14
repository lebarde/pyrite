//! A rendered table row whose text doesn't all fit its columns: each cell laid out on its own,
//! wrapped at its column's width, its rows placed in its column side by side with the other
//! cells' (top-aligned), all of them one galley in the text's order (egui indexes a galley's
//! glyphs row after row, which the cells' rows keep: a cell's rows, then the next cell's).
//!
//! The galley's rows are not in order from top to bottom: what finds a row by where it shows
//! (a click, the caret going up or down) looks at all of them.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, LayoutSection, TextWrapping};
use egui::{Galley, Rect, vec2};
use pyrite_engine::model::line::Direction;
use pyrite_engine::render::table;

use super::layout::Columns;
use crate::bidi::Bidi;

/// The narrowest a column is made to fit the room: a cell's padding and a few letters.
const MIN_TEXT: f32 = 24.0;

/// The widths of a table's columns to fit `room`: each as wide as its widest cell (`natural`,
/// padding included) when they all fit, else narrowed together, the widest first, down to the
/// longest word of their cells (`floor`, padding included); when those don't fit, a column's
/// longest word wider than an equal share of the room is cut to it. Only a room too narrow
/// for a few letters in each column leaves the table wider than it.
pub(super) fn fit(natural: &[f32], floor: &[f32], room: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= room || natural.is_empty() {
        return natural.to_vec();
    }
    let mut floor: Vec<f32> = natural.iter().zip(floor).map(|(n, f)| f.max(MIN_TEXT).min(*n)).collect();
    if floor.iter().sum::<f32>() > room {
        #[allow(clippy::cast_precision_loss)]
        let share = (room / natural.len() as f32).max(MIN_TEXT);
        for f in &mut floor {
            *f = f.min(share);
        }
    }
    let at = |level: f32| -> f32 { natural.iter().zip(&floor).map(|(n, f)| level.clamp(*f, n.max(*f))).sum() };
    if at(0.0) >= room {
        return floor;
    }
    // The level each column is cut down to: found by halving (the sum grows with it).
    let (mut lo, mut hi) = (0.0f32, natural.iter().copied().fold(0.0, f32::max));
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if at(mid) > room {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    natural.iter().zip(&floor).map(|(n, f)| lo.clamp(*f, n.max(*f))).collect()
}

/// Lay out a row's `job` cell by cell: `marks` says where each cell's text starts in it (its
/// column, and a byte of the job's text), in order. With the characters each shows right to
/// left (a cell's own way). `None` when the cells aren't as expected (the row is then laid out
/// on one line).
pub(super) fn wrap_cells(
    ctx: &egui::Context,
    job: &LayoutJob,
    marks: &[(usize, usize)],
    c: &Columns,
    cell_rtl: &[bool],
    turned: bool,
) -> Option<(Arc<Galley>, Bidi)> {
    if marks.first().is_none_or(|(_, at)| *at != 0) {
        return None;
    }
    let mut parts: Vec<Arc<Galley>> = Vec::with_capacity(marks.len());
    let mut rtl: Vec<bool> = Vec::with_capacity(job.text.len());
    let mut rows = Vec::new();
    for (i, &(k, from)) in marks.iter().enumerate() {
        let to = marks.get(i.saturating_add(1)).map_or(job.text.len(), |m| m.1);
        let width = (c.w.get(k).copied()? - 2.0 * c.pad).max(8.0);
        let sub = cell_job(job, from..to, width);
        let n = sub.text.chars().count();
        let (galley, ways) = lay_out_cell(ctx, &sub, width)?;
        if galley.rows.iter().map(|r| r.row.glyphs.len()).sum::<usize>() != n {
            return None;
        }
        let x = if turned { c.mirrored_x(k)? } else { *c.x.get(k)? } + c.pad;
        let way = cell_rtl.get(k).copied().unwrap_or(false);
        for placed in &galley.rows {
            let mut placed = placed.clone();
            let shown = placed.row.glyphs.iter().map(egui::epaint::text::Glyph::max_x).fold(0.0, f32::max);
            let free = (width - shown).max(0.0);
            placed.pos.x += x + shift(c.aligns.get(k), way, free);
            placed.ends_with_newline = false;
            rows.push(placed);
        }
        rtl.extend(ways);
        parts.push(galley);
    }
    let first = parts.first()?;
    let mut out = (**first).clone();
    out.job = Arc::new(job.clone());
    out.rows = rows;
    out.elided = false;
    out.rect = out.rows.iter().fold(Rect::NOTHING, |r, p| r | Rect::from_min_size(p.pos, p.row.size));
    out.mesh_bounds =
        out.rows.iter().fold(Rect::NOTHING, |r, p| r | p.row.visuals.mesh_bounds.translate(p.pos.to_vec2()));
    out.num_vertices = parts.iter().map(|g| g.num_vertices).sum();
    out.num_indices = parts.iter().map(|g| g.num_indices).sum();
    if out.rect == Rect::NOTHING {
        out.rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(0.0, first.size().y));
    }
    Some((Arc::new(out), Bidi { rtl, base_rtl: turned }))
}

/// Where a cell's row goes in its column, `free` the room it leaves: as its column says (`:--`
/// at the left even for a cell going right to left), else where the cell's writing starts.
fn shift(align: Option<&table::Align>, rtl: bool, free: f32) -> f32 {
    match align {
        Some(table::Align::Center) => free / 2.0,
        Some(table::Align::Right) => free,
        Some(table::Align::Left) => 0.0,
        _ if rtl => free,
        _ => 0.0,
    }
}

/// The part `bytes` of `job` as a job of its own, wrapped at `width`: the sections it covers,
/// cut to it (a section's leading space kept where the section starts in it).
fn cell_job(job: &LayoutJob, bytes: Range<usize>, width: f32) -> LayoutJob {
    let mut out = LayoutJob {
        text: job.text.get(bytes.clone()).unwrap_or("").to_string(),
        wrap: TextWrapping::wrap_at_width(width),
        ..LayoutJob::default()
    };
    for s in &job.sections {
        let (a, b) = (usize::from(s.byte_range.start), usize::from(s.byte_range.end));
        let (lo, hi) = (a.max(bytes.start), b.min(bytes.end));
        if lo > hi || (lo == hi && a != b) {
            continue;
        }
        let leading_space = if a >= bytes.start { s.leading_space } else { 0.0 };
        let byte_range = (lo - bytes.start).into()..(hi - bytes.start).into();
        out.sections.push(LayoutSection { leading_space, byte_range, format: s.format.clone() });
    }
    out
}

/// One cell laid out at `width`, and whether each of its characters shows right to left: in
/// its own order when it holds right-to-left text ([`crate::bidi`]).
fn lay_out_cell(ctx: &egui::Context, sub: &LayoutJob, width: f32) -> Option<(Arc<Galley>, Vec<bool>)> {
    let n = sub.text.chars().count();
    if crate::bidi::has_rtl(&sub.text) {
        let req = crate::bidi::Request {
            job: sub,
            width,
            fallback: Direction::Ltr,
            base: None,
            turned: false,
            cells: &[],
            frame: None,
        };
        let shown = crate::bidi::lay_out(ctx, &req)?;
        return Some((shown.galley, shown.rtl));
    }
    Some((ctx.fonts_mut(|f| f.layout_job(sub.clone())), vec![false; n]))
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn columns_that_fit_keep_their_widths() {
        assert_eq!(fit(&[100.0, 200.0], &[50.0, 50.0], 400.0), vec![100.0, 200.0]);
    }

    #[test]
    fn the_widest_columns_are_narrowed_first() {
        let w = fit(&[100.0, 300.0, 600.0], &[60.0, 80.0, 80.0], 700.0);
        assert!((w.iter().sum::<f32>() - 700.0).abs() < 0.5, "{w:?}");
        assert!((w.first().copied().unwrap_or(0.0) - 100.0).abs() < 0.01, "{w:?}");
        let (b, c) = (w.get(1).copied().unwrap_or(0.0), w.get(2).copied().unwrap_or(0.0));
        assert!((b - c).abs() < 0.5, "{w:?}");
    }

    #[test]
    fn a_columns_longest_word_is_kept_while_there_is_room() {
        let w = fit(&[400.0, 400.0], &[300.0, 50.0], 500.0);
        assert!((w.first().copied().unwrap_or(0.0) - 300.0).abs() < 0.5, "{w:?}");
        assert!((w.get(1).copied().unwrap_or(0.0) - 200.0).abs() < 0.5, "{w:?}");
    }

    #[test]
    fn a_longer_word_than_an_equal_share_is_cut() {
        assert_eq!(fit(&[400.0, 400.0], &[100.0, 100.0], 150.0), vec![75.0, 75.0]);
    }

    #[test]
    fn a_room_too_narrow_leaves_the_table_wider() {
        assert_eq!(fit(&[400.0, 400.0], &[100.0, 100.0], 30.0), vec![24.0, 24.0]);
    }
}
