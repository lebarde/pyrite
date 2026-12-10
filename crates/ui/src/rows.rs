//! A galley's rows by character: which row holds a character, and what part of a row a range
//! of characters covers. egui indexes glyphs by character, row by row; the selection, the
//! spell checker's waves, inline boxes and the caret all walk the rows the same way.

use std::ops::Range;

use egui::Galley;
use egui::epaint::text::PlacedRow;

/// Each row of `galley`, with the galley index of its first character.
pub(crate) fn rows(galley: &Galley) -> impl Iterator<Item = (usize, &PlacedRow)> {
    galley.rows.iter().scan(0usize, |at, row| {
        let start = *at;
        *at = at.saturating_add(row.char_count_including_newline().0);
        Some((start, row))
    })
}

/// The row holding character `c`, and its first character.
pub(crate) fn row_holding(galley: &Galley, c: usize) -> Option<(usize, &PlacedRow)> {
    rows(galley).find(|(start, row)| c >= *start && c < start.saturating_add(row.row.glyphs.len()))
}

/// The row the caret before character `c` is on, and its first character: a row's end is
/// the next row's start, but the last row's (or one ending with a line break) its own.
pub(crate) fn caret_row(galley: &Galley, c: usize) -> Option<(usize, &PlacedRow)> {
    let last = galley.rows.len().saturating_sub(1);
    rows(galley).enumerate().find_map(|(i, (start, row))| {
        let end = start.saturating_add(row.row.glyphs.len());
        (c < end || (c == end && (row.ends_with_newline || i == last))).then_some((start, row))
    })
}

/// What characters `chars` cover of `row` (whose first character is `start`): from the row's
/// left, one part for each run of them going the same way (`rtl` says which go right to
/// left), parts that touch made one. Left-to-right text gives one part, from its first
/// character's left to its last one's right.
pub(crate) fn covered(
    row: &PlacedRow,
    start: usize,
    chars: Range<usize>,
    rtl: impl Fn(usize) -> bool,
) -> Vec<(f32, f32)> {
    let glyphs = &row.row.glyphs;
    let end = start.saturating_add(glyphs.len());
    let mut parts: Vec<(f32, f32)> = Vec::new();
    let mut run: Option<(bool, f32, f32)> = None;
    for c in chars.start.max(start)..chars.end.min(end) {
        let Some(g) = glyphs.get(c.saturating_sub(start)) else { break };
        let way = rtl(c);
        match &mut run {
            Some((w, lo, hi)) if *w == way => {
                *lo = lo.min(g.pos.x);
                *hi = hi.max(g.max_x());
            }
            _ => {
                parts.extend(run.take().map(|(_, lo, hi)| (lo, hi)));
                run = Some((way, g.pos.x, g.max_x()));
            }
        }
    }
    parts.extend(run.map(|(_, lo, hi)| (lo, hi)));
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (a, b) in parts {
        match merged.last_mut() {
            // Half a point: glyphs side by side don't always meet exactly.
            Some(m) if a <= m.1 + 0.5 => m.1 = m.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}
