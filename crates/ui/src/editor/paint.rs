//! Painting over the laid-out lines: formulas, the selection, task checkboxes, embeds; and
//! Markdown laid out as in Reading view for small views (a canvas's text cards).

use std::sync::Arc;

use egui::epaint::text::cursor::CCursor;
use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Galley, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use pyrite_engine::model::Document;
use pyrite_engine::render::math::{self, MathLayout};
use pyrite_engine::render::{Display, Mode, code};
use pyrite_engine::style::Node;

use super::layout::{Bullet, Checkbox, Kind, Line, Painted, Piece, pieces};
use crate::look::{Look, color, paint_box};

/// A formula's look: its layout, its font size in points, its colour and its errors' colour.
#[derive(Clone)]
pub(super) struct MathLook {
    pub(super) layout: Arc<MathLayout>,
    pub(super) em: f32,
    pub(super) color: egui::Color32,
    pub(super) error: egui::Color32,
}

/// Turn a formula's layout into galleys and shapes (origin at its baseline's left end).
pub(super) fn prepare_math(ui: &egui::Ui, named: bool, m: &MathLook) -> Painted {
    let em = m.em;
    let mut out =
        Painted { origin: Vec2::ZERO, glyphs: Vec::new(), rules: Vec::new(), paths: Vec::new(), color: m.color };
    for item in &m.layout.items {
        match item {
            math::Item::Glyph { x, y, size, text, error } => {
                let font = egui::FontId::new((size * em).clamp(1.0, 2000.0), crate::look::math_family(named));
                let color = if *error { m.error } else { m.color };
                let job = LayoutJob::simple_singleline(text.clone(), font, color);
                let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
                // Where the galley's baseline is, from its top.
                let base = g
                    .rows
                    .first()
                    .map_or(0.0, |r| r.pos.y + r.row.glyphs.first().map_or(r.row.size.y * 0.8, |gl| gl.pos.y));
                out.glyphs.push((vec2(x * em, y * em - base), g));
            }
            math::Item::Rule { x, y, w, h } => {
                out.rules.push(Rect::from_min_size(pos2(x * em, y * em), vec2(w * em, (h * em).max(1.0))));
            }
            math::Item::Path { points, width } => {
                out.paths.push((points.iter().map(|(x, y)| pos2(x * em, y * em)).collect(), (width * em).max(1.0)));
            }
        }
    }
    out
}

/// Paint a prepared formula whose baseline starts at `at`.
pub(super) fn paint_math(painter: &egui::Painter, at: Pos2, m: &Painted) {
    let d = at.to_vec2();
    for (off, g) in &m.glyphs {
        painter.galley(at + *off, Arc::clone(g), m.color);
    }
    for r in &m.rules {
        painter.rect_filled(r.translate(d), 0.0, m.color);
    }
    for (pts, w) in &m.paths {
        painter.add(egui::Shape::line(pts.iter().map(|p| *p + d).collect(), Stroke::new(*w, m.color)));
    }
}

/// The baseline position of galley character `c`, from the galley's top-left.
pub(super) fn baseline_of(galley: &Galley, c: usize) -> Option<Pos2> {
    let mut at = 0usize;
    for row in &galley.rows {
        let n = row.row.glyphs.len();
        if c < at.saturating_add(n) {
            let g = row.row.glyphs.get(c.saturating_sub(at))?;
            return Some(row.pos + g.pos.to_vec2());
        }
        at = at.saturating_add(row.char_count_including_newline().0);
    }
    None
}

/// Where an icon drawn in the text at character `c` is centred, from the galley's top: half a
/// capital's height above the baseline (not the row's middle, which counts its leading).
pub(super) fn text_middle(galley: &Galley, c: usize, em: f32) -> Option<f32> {
    baseline_of(galley, c).map(|b| b.y - CAP_MIDDLE * em)
}

/// Half the height of a capital, in ems (Liberation Sans: 0.73).
const CAP_MIDDLE: f32 = 0.36;

/// Selection rectangles of `from..to` in one line, row by row; `to_eol` extends the last row
/// to show that the line break is selected.
pub(super) fn paint_selection(
    painter: &egui::Painter,
    line: &Line,
    text: &str,
    from: usize,
    to: usize,
    to_eol: bool,
    fill: egui::Color32,
) {
    let (a, b) = (line.cursor_of(text, from), line.cursor_of(text, to));
    if let Some(bidi) = &line.layout.bidi {
        // Right-to-left text: the characters' rectangles, apart where directions mix.
        let eol = to_eol && b >= line.galley().end().index.0;
        for r in crate::bidi::spans(line.galley(), bidi, a, b, eol) {
            painter.rect_filled(r.translate(line.origin.to_vec2()), 2.0, fill);
        }
        return;
    }
    let mut idx = 0usize;
    for row in &line.galley().rows {
        let n = row.char_count_including_newline().0;
        let (r0, r1) = (idx, idx.saturating_add(row.char_count_excluding_newline().0));
        idx = idx.saturating_add(n);
        let (s0, s1) = (a.max(r0), b.min(r1));
        let last_row = idx >= b && b <= r1;
        if s0 > s1 || (s0 == s1 && !(to_eol && last_row)) {
            continue;
        }
        let x0 = row.pos.x + row.x_offset(s0.saturating_sub(r0).into());
        let mut x1 = row.pos.x + row.x_offset(s1.saturating_sub(r0).into());
        if to_eol && b >= r1 && idx >= line.galley().end().index.0 {
            x1 += 6.0;
        }
        let rect = Rect::from_min_max(pos2(x0, row.pos.y), pos2(x1, row.pos.y + row.row.size.y));
        painter.rect_filled(rect.translate(line.origin.to_vec2()), 2.0, fill);
    }
}

/// A to-do checkbox, drawn over its placeholder: a rounded square, a check when done.
/// A task's box on screen: in its placeholder, centred on the text (see [`text_middle`]).
pub(super) fn checkbox_rect(line: &Line, b: &Checkbox) -> Rect {
    let r0 = line.galley().pos_from_cursor(CCursor::new(b.shown.start));
    let size = (b.style.font_size * 0.85).max(8.0);
    let mid = text_middle(line.galley(), b.shown.start, b.style.font_size).unwrap_or(r0.center().y);
    let min = pos2(r0.left() + 1.0, mid - size / 2.0) + line.origin.to_vec2();
    Rect::from_min_size(min, Vec2::splat(size))
}

/// A list item's bullet: a dot in a box's room (its centre where a box's is), at the middle
/// of the lowercase letters.
pub(super) fn bullet_center(line: &Line, b: &Bullet) -> Pos2 {
    let em = b.style.font_size;
    let r0 = line.galley().pos_from_cursor(CCursor::new(b.at));
    let size = (em * 0.85).max(8.0);
    let y = baseline_of(line.galley(), b.at).map_or(r0.center().y, |p| p.y - X_MIDDLE * em);
    pos2(r0.left() + 1.0 + size / 2.0, y) + line.origin.to_vec2()
}

/// Room the line numbers keep between the digits and the text, in pixels.
const GUTTER_GAP: f32 = 12.0;

/// The margin that holds the numbers of a note of `lines` lines.
pub(super) fn gutter_width(ui: &egui::Ui, font: &egui::FontId, lines: usize) -> f32 {
    let digits = lines.max(1).ilog10().saturating_add(1) as f32;
    digits * ui.fonts_mut(|f| f.glyph_width(font, '0')) + GUTTER_GAP
}

/// Each line's number, right-aligned against the text.
pub(super) fn paint_line_numbers(
    ui: &egui::Ui,
    lines: &[Line],
    text_left: f32,
    font: egui::FontId,
    color: egui::Color32,
) {
    let right = text_left - GUTTER_GAP;
    for line in lines.iter().filter(|l| l.frame.intersects(ui.clip_rect())) {
        let number = line.block.saturating_add(1).to_string();
        // In the middle of the first row, whatever the size of the line's text.
        let first_row = line.galley().rows.first().map_or(0.0, |r| r.rect().center().y);
        let at = pos2(right, line.origin.y + first_row);
        ui.painter().text(at, egui::Align2::RIGHT_CENTER, number, font.clone(), color);
    }
}

/// Where each level of a line's indent starts, in bytes: a tab is a level, `width` spaces too.
fn indent_stops(text: &str, width: usize) -> Vec<usize> {
    let mut stops = Vec::new();
    let (mut at, mut spaces) = (0usize, 0usize);
    for b in text.bytes().take_while(|b| *b == b' ' || *b == b'\t') {
        if b == b'\t' {
            stops.push(at.saturating_sub(spaces));
            spaces = 0;
        } else {
            spaces = spaces.saturating_add(1);
            if spaces == width {
                stops.push(at.saturating_add(1).saturating_sub(width));
                spaces = 0;
            }
        }
        at = at.saturating_add(1);
    }
    stops
}

/// A vertical line at each level of indent of the lines in view, under the bullet of the level
/// above. Lines one under the other join into one guide.
pub(super) fn paint_indent_guides(ui: &egui::Ui, lines: &[Line], doc: &Document, width: usize, color: egui::Color32) {
    for line in lines.iter().filter(|l| !l.hide_text && l.frame.intersects(ui.clip_rect())) {
        let text = doc.block(line.block).map_or("", |b| b.text.as_str());
        let em = line.layout.style.font_size;
        for stop in indent_stops(text, width) {
            let at = line.galley().pos_from_cursor(CCursor::new(line.cursor_of(text, stop)));
            // Where a bullet's centre is, from the left of its room (see [`bullet_center`]).
            let x = (line.origin.x + at.left() + 1.0 + (em * 0.85).max(8.0) / 2.0).round() + 0.5;
            ui.painter().vline(x, line.frame.y_range(), egui::Stroke::new(1.0, color));
        }
    }
}

pub(super) fn paint_bullet(painter: &egui::Painter, line: &Line, b: &Bullet) {
    let r = (b.style.font_size * BULLET_RADIUS).max(2.0);
    painter.circle_filled(bullet_center(line, b), r, color(b.style.color));
}

/// A code block's language (`span.code-language`), laid out to go at the top right of its
/// first line; `None` when the theme hides it.
pub(super) fn code_label(ui: &egui::Ui, look: &mut Look, name: &str) -> Option<Arc<egui::Galley>> {
    let st = look.style(&[super::EDITOR, Node::with("pre", &["is-first"]), Node::with("span", &["code-language"])]);
    (!st.hidden).then(|| ui.painter().layout_no_wrap(name.to_string(), look.font(&st), color(st.color)))
}

/// A code block's language in its first line's top right corner, inside its padding.
pub(super) fn paint_code_label(painter: &egui::Painter, line: &Line, label: &Arc<egui::Galley>) {
    let ls = &line.layout.style;
    let right = line.frame.right() - ls.padding.right - ls.border_width.right;
    let at = pos2(right - label.size().x, line.frame.top() + ls.border_width.top + 2.0);
    painter.galley(at, Arc::clone(label), egui::Color32::PLACEHOLDER);
}

/// Half the height of a lowercase letter, in ems (Liberation Sans: 0.53).
const X_MIDDLE: f32 = 0.27;
/// A bullet's radius, in ems.
const BULLET_RADIUS: f32 = 0.16;

pub(super) fn paint_checkbox(painter: &egui::Painter, line: &Line, b: &Checkbox) {
    let rect = checkbox_rect(line, b);
    let size = rect.width();
    let c = color(b.style.color);
    let stroke = Stroke::new((size / 9.0).max(1.2), c);
    if b.checked {
        painter.rect_filled(rect, size / 5.0, c);
        let ink = Stroke::new((size / 7.0).max(1.4), color(pyrite_engine::style::Rgba::rgb(255, 255, 255)));
        let p = |x: f32, y: f32| pos2(rect.left() + x * size, rect.top() + y * size);
        painter.line_segment([p(0.22, 0.52), p(0.42, 0.72)], ink);
        painter.line_segment([p(0.42, 0.72), p(0.78, 0.30)], ink);
    } else {
        painter.rect_stroke(rect, size / 5.0, stroke, egui::StrokeKind::Inside);
    }
}

/// Paint an embed in its place: a picture, or a note's text (or a missing name) in its frame.
pub(super) fn paint_embed(painter: &egui::Painter, r: Rect, shown: &crate::embeds::Shown) {
    use crate::embeds::Shown;
    match shown {
        Shown::Image(tex, _) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(*tex, r, uv, egui::Color32::WHITE);
        }
        Shown::Note(g, st) | Shown::Missing(g, st) => {
            paint_box(painter, r, st);
            painter.galley(r.min + vec2(st.padding.left, st.padding.top), Arc::clone(g), color(st.color));
        }
        Shown::Diagram(d, _) => d.paint(painter, r, egui::Color32::GRAY),
        Shown::Query(q, _) => q.paint(painter, r),
    }
}

/// Markdown text laid out as in Reading view, for small views such as a canvas's text cards:
/// each line's runs styled by the theme (headings, emphasis, code, links, tasks…), fonts
/// scaled by `scale`, wrapped at `wrap`. No boxes, icons or embeds.
pub fn markdown_job(look: &mut Look, text: &str, wrap: f32, scale: f32) -> LayoutJob {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(wrap.max(10.0)), ..LayoutJob::default() };
    let Ok(doc) = Document::from_text(text) else { return job };
    let code_lines = code::lines(&doc);
    for (i, block) in doc.blocks.iter().enumerate() {
        let kind = code_lines.get(i).copied().flatten().map_or(Kind::Line, |c| Kind::Code {
            line: Some(c),
            first: false,
            last: false,
        });
        let (pieces, line_style, _, rl) = pieces(look, block, kind, "", Mode::Reading, false, None, None);
        let done = rl.elem.classes.contains(&"done");
        if i > 0 {
            let mut f = look.text_format(&line_style);
            f.font_id.size *= scale;
            job.append("\n", 0.0, f);
        }
        for p in pieces.iter().filter(|p| p.display != Display::Hidden) {
            let mut f = p.format.clone();
            f.font_id.size = (f.font_id.size * scale).max(1.0);
            job.append(glyph_text(p, done), 0.0, f);
        }
    }
    job
}

/// What a piece shows as text where the editor draws it in code (a box, a bullet).
fn glyph_text(p: &Piece, done: bool) -> &str {
    match () {
        _ if p.is_box && done => "☑ ",
        _ if p.is_box => "☐ ",
        _ if p.is_bullet => pyrite_engine::render::BULLET_GLYPH,
        _ => p.text.as_str(),
    }
}

/// One line of a note rendered as in Reading view, for a panel's snippet (a backlink, a
/// search result): its links, tags, emphasis and code styled by the theme but every run at
/// `size`, its Markdown syntax hidden; `hits` (byte ranges of `text`) on `hit` (a search's
/// words, an unlinked mention).
pub fn snippet_job(look: &mut Look, text: &str, size: f32, hits: &[(usize, usize)], hit: egui::Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let block = Document::from_text(text).ok().and_then(|d| d.blocks.into_iter().next());
    let Some(block) = block.filter(|b| b.text == text) else {
        // (A line that isn't one block as it is: shown as typed.)
        let mut f = egui::TextFormat::simple(egui::FontId::proportional(size), egui::Color32::PLACEHOLDER);
        f.line_height = None;
        job.append(text, 0.0, f);
        return job;
    };
    let (pieces, _, _, rl) = pieces(look, &block, Kind::Line, "", Mode::Reading, false, None, None);
    let done = rl.elem.classes.contains(&"done");
    for p in pieces.iter().filter(|p| p.display != Display::Hidden) {
        let mut f = p.format.clone();
        f.font_id.size = size;
        f.line_height = None;
        f.valign = egui::Align::BOTTOM;
        if p.display != Display::Text {
            job.append(glyph_text(p, done), 0.0, f);
            continue;
        }
        // The hits cut the run: each part over its own background.
        let mut at = p.source.start;
        let mut cuts: Vec<(usize, usize)> =
            hits.iter().map(|&(a, b)| (a.max(p.source.start), b.min(p.source.end))).filter(|(a, b)| a < b).collect();
        cuts.sort_unstable();
        for (a, b) in cuts {
            if a < at {
                continue;
            }
            job.append(text.get(at..a).unwrap_or(""), 0.0, f.clone());
            job.append(text.get(a..b).unwrap_or(""), 0.0, egui::TextFormat { background: hit, ..f.clone() });
            at = b;
        }
        job.append(text.get(at..p.source.end).unwrap_or(""), 0.0, f);
    }
    job
}

#[cfg(test)]
mod indent_tests {
    use super::indent_stops;

    #[test]
    fn a_tab_or_a_full_width_of_spaces_is_a_level() {
        assert_eq!(indent_stops("\t\t- a", 4), vec![0, 1]);
        assert_eq!(indent_stops("        - a", 4), vec![0, 4]);
        assert_eq!(indent_stops("   - a", 4), Vec::<usize>::new(), "short of a level");
        assert_eq!(indent_stops("  \t- a", 4), vec![0], "a tab finishes the spaces before it");
        assert_eq!(indent_stops("text", 4), Vec::<usize>::new());
    }
}
