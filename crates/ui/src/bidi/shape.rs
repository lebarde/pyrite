//! A text with right-to-left words laid out by egui in the order [`order`](super::order) gives,
//! then made into a galley whose glyphs are in the text's order again (egui's cursors index
//! them by character), each where it shows on screen.
//!
//! Two passes when the text wraps: the first lays each paragraph out on one row to measure its
//! characters, which are then broken into rows (after spaces, as egui does); the second lays
//! out each row in its own order (Unicode's bidirectional algorithm reorders a line, not a
//! paragraph).

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::{Glyph, LayoutJob, LayoutSection, TextFormat, TextWrapping};
use egui::{Align, Galley, Rect};
use pyrite_engine::model::line::{self, Direction};

use super::order::{Paragraph, Unit, has_rtl, is_mark, joins};

/// Given to egui after each unit: a character it draws as nothing, which marks where the
/// unit's glyphs end in the galley (egui doesn't tell which section a glyph comes from, and
/// a right-to-left run can have more glyphs than characters).
const END: char = '\u{2063}';
/// Given to egui at the side where a word cut by two styles goes on: its letters keep their
/// joined forms (each section is shaped on its own).
const ZWJ: char = '\u{200d}';
/// What an [`END`] in the text itself is given as: another invisible character.
const END_STANDIN: char = '\u{2064}';

/// Paragraphs longer than this, in bytes, are left as egui lays them out: reordering copies a
/// paragraph's levels for each of its rows.
const MAX_PARAGRAPH: usize = 16 * 1024;

/// What to lay out.
pub(crate) struct Request<'a> {
    /// The text and its sections, in the text's order.
    pub(crate) job: &'a LayoutJob,
    /// Rows break before this width; infinite: only at the text's line breaks.
    pub(crate) width: f32,
    /// The direction of a paragraph without a strong character (digits, nothing).
    pub(crate) fallback: Direction,
    /// The direction of every paragraph, whatever it holds (an editor's line goes the way its
    /// source does); `None`: each its own. Not a table's cells: each goes its own way.
    pub(crate) base: Option<Direction>,
    /// The cells of a row go from the right (a right-to-left table's).
    pub(crate) turned: bool,
    /// Characters where a piece starts that is ordered on its own, after the one before on
    /// the same row (a table row's cells); empty for none.
    pub(crate) cells: &'a [usize],
    /// Where rows go across: from `x`, in `w`: a paragraph's rows at its start (the right of
    /// a right-to-left one) with [`Align::Min`], else as egui places them. `None`: from 0.
    pub(crate) frame: Option<(f32, f32, Align)>,
}

/// A text laid out with its right-to-left words in place.
pub(crate) struct Shown {
    /// Its glyphs, one per character in the text's order (as egui's), each where it shows.
    pub(crate) galley: Arc<Galley>,
    /// Whether each character is shown right to left (by galley index).
    pub(crate) rtl: Vec<bool>,
    /// Whether the first paragraph goes right to left.
    pub(crate) base_rtl: bool,
}

/// One paragraph of the text, or one cell of it.
struct Piece<'a> {
    para: Paragraph<'a>,
    /// Its first character in the whole text.
    first: usize,
    /// It starts a row (not a cell after another).
    starts_row: bool,
}

/// A row to lay out: parts of pieces (their own character ranges), and whether a line break
/// of the text ends it.
#[derive(Clone, Debug, Default)]
struct RowPlan {
    parts: Vec<(usize, Range<usize>)>,
    newline: bool,
}

/// One section given to egui: its characters (in the whole text) in the order given, as
/// given, and whether egui turns them.
struct Given {
    chars: Vec<usize>,
    text: Vec<char>,
    turned: bool,
}

/// Where a character shows in its row: its left and right, and a glyph of its run to copy.
#[derive(Clone)]
struct Place {
    x0: f32,
    x1: f32,
    glyph: Glyph,
}

/// The text, its characters' sections and paragraphs.
struct Text<'a> {
    req: &'a Request<'a>,
    chars: Vec<char>,
    /// Each character's section.
    section: Vec<usize>,
    /// The room a section leaves before it, at its first character.
    lead: Vec<f32>,
    pieces: Vec<Piece<'a>>,
}

/// Lay out `req`: `None` when it has no right-to-left text (or a paragraph too long, or egui
/// didn't lay it out as expected): egui's own layout is right then.
pub(crate) fn lay_out(ctx: &egui::Context, req: &Request) -> Option<Shown> {
    let text = &req.job.text;
    if !has_rtl(text) && req.base != Some(Direction::Rtl) && !req.turned {
        return None;
    }
    let t = Text::new(req)?;
    let mut plan = t.one_row_each();
    let (mut feed, mut given, mut rtl) = t.feed(&plan);
    let mut galley = ctx.fonts_mut(|f| f.layout_job(feed));
    let mut places = t.places(&galley, &given)?;
    if req.width.is_finite() && t.too_wide(&plan, &places) {
        plan = t.wrapped(&places);
        (feed, given, rtl) = t.feed(&plan);
        galley = ctx.fonts_mut(|f| f.layout_job(feed));
        places = t.places(&galley, &given)?;
    }
    let base_rtl = t.pieces.first().is_some_and(|p| p.para.rtl());
    Some(Shown { galley: Arc::new(t.assemble(&galley, &plan, &places)?), rtl, base_rtl })
}

impl<'a> Text<'a> {
    fn new(req: &'a Request<'a>) -> Option<Text<'a>> {
        let text = req.job.text.as_str();
        let chars: Vec<char> = text.chars().collect();
        let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let mut section = vec![0usize; chars.len()];
        let mut lead = vec![0.0f32; chars.len()];
        for (k, s) in req.job.sections.iter().enumerate() {
            let range = usize::from(s.byte_range.start)..usize::from(s.byte_range.end);
            let first = starts.partition_point(|b| *b < range.start);
            let last = starts.partition_point(|b| *b < range.end);
            for c in section.get_mut(first..last).into_iter().flatten() {
                *c = k;
            }
            if first < last
                && let Some(l) = lead.get_mut(first)
            {
                *l += s.leading_space;
            }
        }
        // Paragraphs at line breaks, cut at the cells.
        let mut pieces = Vec::new();
        let mut start = 0usize;
        for end in (0..=chars.len()).filter(|i| *i == chars.len() || chars.get(*i) == Some(&'\n')) {
            let mut cuts: Vec<usize> = req.cells.iter().copied().filter(|c| *c > start && *c < end).collect();
            cuts.push(end);
            let mut from = start;
            for to in cuts {
                let (a, b) =
                    (starts.get(from).copied().unwrap_or(text.len()), starts.get(to).copied().unwrap_or(text.len()));
                let sub = text.get(a..b)?;
                if sub.len() > MAX_PARAGRAPH {
                    return None;
                }
                let dir = match req.base {
                    Some(d) if req.cells.is_empty() => d,
                    _ => line::direction(sub).unwrap_or(req.fallback),
                };
                pieces.push(Piece { para: Paragraph::new(sub, dir), first: from, starts_row: from == start });
                from = to;
            }
            start = end.saturating_add(1);
        }
        Some(Text { req, chars, section, lead, pieces })
    }

    /// Each paragraph on one row (its cells side by side).
    fn one_row_each(&self) -> Vec<RowPlan> {
        let mut rows: Vec<RowPlan> = Vec::new();
        for (k, p) in self.pieces.iter().enumerate() {
            if p.starts_row || rows.is_empty() {
                if let Some(last) = rows.last_mut() {
                    last.newline = true;
                }
                rows.push(RowPlan::default());
            }
            if let Some(row) = rows.last_mut() {
                row.parts.push((k, 0..p.para.len()));
            }
        }
        rows
    }

    /// The job egui lays out for `plan`: each row's units, each followed by [`END`], the rows
    /// apart by line breaks; the sections given; whether each character is shown right to left.
    fn feed(&self, plan: &[RowPlan]) -> (LayoutJob, Vec<Given>, Vec<bool>) {
        let mut job = LayoutJob {
            wrap: TextWrapping::no_max_width(),
            break_on_newline: true,
            halign: Align::LEFT,
            first_row_min_height: self.req.job.first_row_min_height,
            round_output_to_gui: self.req.job.round_output_to_gui,
            ..LayoutJob::default()
        };
        let mut given = Vec::new();
        let mut rtl = vec![false; self.chars.len()];
        let fallback_format = self.req.job.sections.first().map(|s| s.format.clone()).unwrap_or_default();
        for (r, row) in plan.iter().enumerate() {
            let mut last_format = fallback_format.clone();
            let parts: Vec<&(usize, Range<usize>)> =
                if self.req.turned { row.parts.iter().rev().collect() } else { row.parts.iter().collect() };
            for (k, range) in parts {
                let Some(piece) = self.pieces.get(*k) else { continue };
                let (units, levels) = piece.para.line(range.clone());
                for (i, odd) in range.clone().zip(levels) {
                    if let Some(f) = rtl.get_mut(piece.first.saturating_add(i)) {
                        *f = odd;
                    }
                }
                // The room before the part's first character goes at its start on screen.
                let first = piece.first.saturating_add(range.start);
                let mut start_lead = self.lead.get(first).copied().unwrap_or(0.0);
                for unit in units {
                    for part in self.by_section(piece, &unit) {
                        let Some(&c0) = part.first() else { continue };
                        let sec = self.section.get(c0).copied().unwrap_or(0);
                        let format =
                            self.req.job.sections.get(sec).map_or(fallback_format.clone(), |s| s.format.clone());
                        let inner_lead: f32 = part
                            .iter()
                            .filter(|c| **c != first)
                            .map(|c| self.lead.get(*c).copied().unwrap_or(0.0))
                            .sum();
                        let text: Vec<char> = part
                            .iter()
                            .map(|c| {
                                let local = c.saturating_sub(piece.first);
                                let ch = piece.para.given(local, rtl.get(*c).copied().unwrap_or(false), unit.turned);
                                if ch == END { END_STANDIN } else { ch }
                            })
                            .collect();
                        // A word cut by two styles: each part shaped with a joiner where it
                        // meets the other, so that its letters keep their joined forms.
                        let joined = |a: usize, b: usize| {
                            unit.turned
                                && [a, b].iter().all(|c| unit.chars.contains(&c.wrapping_sub(piece.first)))
                                && [a, b].iter().all(|c| self.chars.get(*c).is_some_and(|ch| joins(*ch)))
                        };
                        let before = part.first().is_some_and(|f| f.checked_sub(1).is_some_and(|p| joined(p, *f)));
                        let after = part.last().is_some_and(|l| joined(*l, l.saturating_add(1)));
                        let mut s = String::with_capacity(text.len().saturating_add(2));
                        if before {
                            s.push(ZWJ);
                        }
                        s.extend(text.iter());
                        if after {
                            s.push(ZWJ);
                        }
                        section(&mut job, &s, std::mem::take(&mut start_lead) + inner_lead, format.clone());
                        section(&mut job, &END.to_string(), 0.0, format.clone());
                        last_format = format;
                        given.push(Given { chars: part, text, turned: unit.turned });
                    }
                }
            }
            if r.saturating_add(1) < plan.len() {
                section(&mut job, "\n", 0.0, last_format);
            }
        }
        if job.sections.is_empty() {
            // An empty line: as high as its font.
            section(&mut job, "", 0.0, fallback_format);
        }
        (job, given, rtl)
    }

    /// A unit's characters (in the whole text) cut where their section changes: each part is
    /// a section given to egui. Parts of a unit egui turns go in the other order.
    fn by_section(&self, piece: &Piece, unit: &Unit) -> Vec<Vec<usize>> {
        let mut parts: Vec<Vec<usize>> = Vec::new();
        let mut current: Option<usize> = None;
        for local in &unit.chars {
            let c = piece.first.saturating_add(*local);
            let sec = self.section.get(c).copied();
            match parts.last_mut() {
                Some(p) if sec == current => p.push(c),
                _ => parts.push(vec![c]),
            }
            current = sec;
        }
        if unit.turned {
            parts.reverse();
        }
        parts
    }

    /// Where each character shows in `galley`, laid out from [`Self::feed`]'s job. `None` when
    /// the galley isn't as expected (then egui's own layout is shown).
    fn places(&self, galley: &Galley, given: &[Given]) -> Option<Vec<Place>> {
        let mut out: Vec<Option<Place>> = vec![None; self.chars.len()];
        let mut group: Vec<&Glyph> = Vec::new();
        let mut k = 0usize;
        for row in &galley.rows {
            for g in &row.row.glyphs {
                if g.chr == ZWJ {
                    continue;
                }
                if g.chr != END {
                    group.push(g);
                    continue;
                }
                place_group(&group, given.get(k)?, &mut out);
                group.clear();
                k = k.saturating_add(1);
            }
        }
        if k != given.len() || !group.is_empty() {
            return None;
        }
        // A character nothing was drawn for (a line break): where the one before it ends, or
        // the first one drawn starts.
        let first_drawn = out.iter().flatten().next().cloned().map(|p| Place { x1: p.x0, ..p });
        let mut prev = first_drawn;
        out.into_iter()
            .map(|p| {
                let p = p.or_else(|| prev.clone().map(|q| Place { x0: q.x1, ..q }));
                prev = p.clone();
                p
            })
            .collect::<Option<Vec<Place>>>()
    }

    /// Whether a row of `plan` is wider than the room.
    fn too_wide(&self, plan: &[RowPlan], places: &[Place]) -> bool {
        plan.iter().any(|row| {
            let chars = row.parts.iter().flat_map(|(k, r)| {
                let first = self.pieces.get(*k).map_or(0, |p| p.first);
                r.clone().map(move |i| first.saturating_add(i))
            });
            let w: f32 = chars.map(|c| self.width_of(c, places)).sum();
            w > self.req.width
        })
    }

    /// The room character `c` takes: its own and the room left before it.
    fn width_of(&self, c: usize, places: &[Place]) -> f32 {
        places.get(c).map_or(0.0, |p| (p.x1 - p.x0).max(0.0)) + self.lead.get(c).copied().unwrap_or(0.0)
    }

    /// The paragraphs broken into rows of the room's width: after spaces, else (a word wider
    /// than the room) between two clusters. Cells (a table's row) never wrap.
    fn wrapped(&self, places: &[Place]) -> Vec<RowPlan> {
        let mut rows: Vec<RowPlan> = Vec::new();
        for (k, p) in self.pieces.iter().enumerate() {
            if !p.starts_row {
                if let Some(row) = rows.last_mut() {
                    row.parts.push((k, 0..p.para.len()));
                }
                continue;
            }
            if let Some(last) = rows.last_mut() {
                last.newline = true;
            }
            for r in self.break_paragraph(p, places) {
                rows.push(RowPlan { parts: vec![(k, r)], newline: false });
            }
        }
        rows
    }

    fn break_paragraph(&self, p: &Piece, places: &[Place]) -> Vec<Range<usize>> {
        let n = p.para.len();
        let w = |i: usize| self.width_of(p.first.saturating_add(i), places);
        let mut rows = Vec::new();
        let (mut start, mut x, mut after_space) = (0usize, 0.0f32, None::<usize>);
        let mut i = 0usize;
        while i < n {
            let c = p.para.char(i);
            if c.is_whitespace() {
                // Spaces hang past the end of a row.
                x += w(i);
                after_space = Some(i.saturating_add(1));
                i = i.saturating_add(1);
                continue;
            }
            if x + w(i) > self.req.width && i > start {
                let mut end = after_space.filter(|e| *e > start).unwrap_or(i);
                // Never between a letter and its marks.
                while end > start.saturating_add(1) && is_mark(p.para.char(end)) {
                    end = end.saturating_sub(1);
                }
                rows.push(start..end);
                start = end;
                after_space = None;
                x = (start..i).map(w).sum();
                continue;
            }
            x += w(i);
            i = i.saturating_add(1);
        }
        rows.push(start..n);
        rows
    }

    /// The galley shown: egui's rows of `galley`, their glyphs one per character of the text in
    /// its order, placed where `places` says; rows aligned by the request's frame.
    fn assemble(&self, galley: &Galley, plan: &[RowPlan], places: &[Place]) -> Option<Galley> {
        if galley.rows.len() != plan.len() {
            return None;
        }
        let mut out = galley.clone();
        out.job = Arc::new(self.req.job.clone());
        let mut c = 0usize;
        let mut rect = Rect::NOTHING;
        let mut mesh_bounds = Rect::NOTHING;
        for (placed, row) in out.rows.iter_mut().zip(plan) {
            let count: usize = row.parts.iter().map(|(_, r)| r.len()).sum();
            let glyphs: Vec<Glyph> = (c..c.saturating_add(count))
                .map(|i| {
                    let p = places.get(i)?;
                    let mut g = p.glyph;
                    g.chr = self.chars.get(i).copied().unwrap_or(' ');
                    g.pos.x = p.x0;
                    g.advance_width = (p.x1 - p.x0).max(0.0);
                    Some(g)
                })
                .collect::<Option<Vec<Glyph>>>()?;
            c = c.saturating_add(count).saturating_add(usize::from(row.newline));
            let first_rtl = row.parts.first().and_then(|(k, _)| self.pieces.get(*k)).is_some_and(|p| p.para.rtl());
            Arc::make_mut(&mut placed.row).glyphs = glyphs;
            placed.ends_with_newline = row.newline;
            if let Some((x, w, align)) = self.req.frame {
                let k = match align {
                    Align::Min if first_rtl => 1.0,
                    Align::Min => 0.0,
                    Align::Center => 0.5,
                    Align::Max => 1.0,
                };
                // A row wider than the room overflows past its start, the way it goes (a right-to-left
                // one on the left).
                placed.pos.x = if k > 0.0 { x + (w - placed.row.size.x) * k } else { x };
            }
            rect |= Rect::from_min_size(placed.pos, placed.row.size);
            mesh_bounds |= placed.row.visuals.mesh_bounds.translate(placed.pos.to_vec2());
        }
        out.rect = rect;
        out.mesh_bounds = mesh_bounds;
        out.elided = false;
        Some(out)
    }
}

/// Place the characters of one given section from its glyphs.
fn place_group(group: &[&Glyph], given: &Given, out: &mut [Option<Place>]) {
    let Some(&first) = group.first() else { return };
    let n = given.chars.len();
    let mut set = |k: usize, x0: f32, x1: f32, g: &Glyph| {
        if let Some(slot) = given.chars.get(k).and_then(|c| out.get_mut(*c)) {
            *slot = Some(Place { x0, x1, glyph: *g });
        }
    };
    if !given.turned && group.len() == n {
        for (k, g) in group.iter().enumerate() {
            set(k, g.pos.x, g.pos.x + g.advance_width, g);
        }
        return;
    }
    if given.turned
        && let Some(clusters) = turned_clusters(group, &given.text)
    {
        for (range, x0, x1, g) in clusters {
            split(range, x0, x1, true, &given.text, |k, a, b| set(k, a, b, g));
        }
        return;
    }
    // Not as expected: the characters share the glyphs' width evenly.
    let x0 = group.iter().map(|g| g.pos.x).fold(f32::INFINITY, f32::min);
    let x1 = group.iter().map(|g| g.pos.x + g.advance_width).fold(f32::NEG_INFINITY, f32::max);
    split(0..n, x0, x1.max(x0), given.turned, &given.text, |k, a, b| set(k, a, b, first));
}

/// The clusters of a run egui turned: its glyphs come from the left, from the run's last
/// cluster to its first; each glyph names its cluster's first character (its marks follow it
/// with no advance; after the first cluster, egui adds glyphs of no width, which are skipped).
/// Each cluster's characters (given indices) and its left and right.
fn turned_clusters<'g>(group: &[&'g Glyph], text: &[char]) -> Option<Vec<(Range<usize>, f32, f32, &'g Glyph)>> {
    let mut out = Vec::new();
    let mut hi = text.len();
    for g in group {
        if hi == 0 {
            break;
        }
        if g.advance_width <= 0.0 && !out.is_empty() {
            continue;
        }
        let s = (0..hi).rev().find(|i| text.get(*i) == Some(&g.chr) && !is_mark(g.chr))?;
        out.push((s..hi, g.pos.x, g.pos.x + g.advance_width, *g));
        hi = s;
    }
    (hi == 0).then_some(out)
}

/// Share `x0..x1` among characters `range` of `text`: each letter an equal part (from the
/// right when `turned`), each mark nothing, at the end of its letter's part.
fn split(range: Range<usize>, x0: f32, x1: f32, turned: bool, text: &[char], mut set: impl FnMut(usize, f32, f32)) {
    let letters = range.clone().filter(|k| text.get(*k).is_none_or(|c| !is_mark(*c))).count().max(1);
    let step = (x1 - x0) / letters as f32;
    let mut done = 0usize;
    let mut edge = if turned { x1 } else { x0 };
    for k in range {
        if text.get(k).is_some_and(|c| is_mark(*c)) && done > 0 {
            set(k, edge, edge);
            continue;
        }
        done = done.saturating_add(1);
        let (a, b) = if turned { (edge - step, edge) } else { (edge, edge + step) };
        set(k, a, b);
        edge = if turned { a } else { b };
    }
}

/// Add `text` to `job` as a section of its own: egui's `append` would merge it with the one
/// before in the same format, and a section is what egui shapes on its own.
fn section(job: &mut LayoutJob, text: &str, leading_space: f32, format: TextFormat) {
    let start = job.text.len();
    job.text.push_str(text);
    let byte_range = start.into()..job.text.len().into();
    job.sections.push(LayoutSection { leading_space, byte_range, format });
}
