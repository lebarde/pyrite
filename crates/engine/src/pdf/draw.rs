//! What is drawn rather than written: Mermaid diagrams (vector paths) and math (glyphs, rules
//! and paths from `pyrite_render::math::layout`).

use std::fmt::Write as _;

use pyrite_model::Document;
use pyrite_render::math::{self, MathLayout};

use super::fonts::{FontKey, Fonts};
use super::theme::paper;
use super::{ERROR, Rgb, color_op};

/// The note's Mermaid diagrams that can be drawn: their blocks and their geometry (in
/// points, measured with the bundled fonts).
pub(super) fn figures(doc: &Document, base: f32) -> Vec<(std::ops::Range<usize>, pyrite_render::mermaid::Geometry)> {
    use pyrite_render::mermaid;
    let fonts = std::cell::RefCell::new(Fonts::new());
    let size = base * 0.9;
    let measure = |t: &str| fonts.borrow_mut().width(FontKey::Sans, t, size);
    let m = mermaid::Metrics { font_size: size, line_height: 1.35, measure: &measure };
    mermaid::fences(doc)
        .into_iter()
        .take(crate::mermaid::MAX_DIAGRAMS)
        .filter_map(|f| mermaid::render(&f.source(doc), &m).ok().map(|g| (f.blocks, g)))
        .collect()
}

fn path_ops(points: &[pyrite_render::mermaid::Point], x0: f32, y0: f32, scale: f32) -> String {
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        let (x, y) = (x0 + p.x * scale, y0 - p.y * scale);
        if x.is_finite() && y.is_finite() {
            let _ = write!(out, "{x:.2} {y:.2} {} ", if i == 0 { "m" } else { "l" });
        }
    }
    out
}

/// Draw a diagram with its top left at (`x0`, `y0`), scaled.
pub(super) fn draw_figure(
    page: &mut String,
    fonts: &mut Fonts,
    g: &pyrite_render::mermaid::Geometry,
    look: &pyrite_render::mermaid::Look,
    x0: f32,
    y0: f32,
    scale: f32,
) {
    use pyrite_render::mermaid::{Anchor, Item};
    for it in &g.items {
        match it {
            Item::Shape(s) => {
                let p = look.paint(s.role);
                let path = path_ops(&s.polygon(), x0, y0, scale);
                let (fill, stroke) = (p.fill[3] > 0, p.stroke[3] > 0 && p.stroke_width > 0.0);
                let op = match (fill, stroke) {
                    (true, true) => "h B",
                    (true, false) => "h f",
                    (false, true) => "h S",
                    (false, false) => continue,
                };
                let _ = writeln!(
                    page,
                    "{} {} {:.2} w {path}{op}",
                    color_op(paper(p.fill), false),
                    color_op(paper(p.stroke), true),
                    p.stroke_width * scale
                );
                for d in s.details() {
                    let _ = writeln!(page, "{}S", path_ops(&d, x0, y0, scale));
                }
            }
            Item::Line(l) => {
                let p = look.paint(l.role);
                let dash = if l.dashed { format!("[{0:.2} {0:.2}] 0 d ", 3.0 * scale) } else { String::new() };
                let _ = writeln!(
                    page,
                    "{} {:.2} w 1 j {dash}{}S [] 0 d",
                    color_op(paper(p.stroke), true),
                    p.stroke_width * scale,
                    path_ops(&l.points, x0, y0, scale)
                );
            }
            Item::Head(h) => {
                let p = look.paint(h.role);
                let _ =
                    writeln!(page, "{} {}h f", color_op(paper(p.stroke), false), path_ops(&h.points, x0, y0, scale));
            }
            Item::Text(t) => {
                let p = look.paint(t.role);
                let size = g.font_size * t.size * scale;
                let step = g.font_size * g.line_height * t.size * scale;
                let font = if t.bold { FontKey::SansBold } else { FontKey::Sans };
                let cy = y0 - t.at.y * scale;
                let first = cy + step * (t.lines.len().saturating_sub(1) as f32) / 2.0;
                for (i, line) in t.lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let w = fonts.width(font, line, size);
                    let x = x0 + t.at.x * scale - if t.anchor == Anchor::Middle { w / 2.0 } else { 0.0 };
                    let baseline = first - step * i as f32 - size * 0.35;
                    let hex = fonts.encode(font, line);
                    let _ = writeln!(
                        page,
                        "BT /F{} {size:.2} Tf {} {x:.2} {baseline:.2} Td <{hex}> Tj ET",
                        font.resource(),
                        color_op(paper(p.text), false)
                    );
                }
            }
        }
    }
}

/// Draw a formula whose baseline starts at `(x, baseline)` (PDF coordinates, y up), its em
/// `size` points.
pub(super) fn draw_math(
    page: &mut String,
    fonts: &mut Fonts,
    m: &MathLayout,
    x: f32,
    baseline: f32,
    size: f32,
    color: Rgb,
) {
    let px = |v: f32| x + v * size;
    let py = |v: f32| baseline - v * size;
    for item in &m.items {
        match item {
            math::Item::Glyph { x: gx, y: gy, size: gs, text, error } => {
                let hex = fonts.encode(FontKey::Math, text);
                let c = if *error { ERROR } else { color };
                let _ = writeln!(
                    page,
                    "BT /F{} {:.2} Tf {} 0 Ts {:.2} {:.2} Td <{hex}> Tj ET",
                    FontKey::Math.resource(),
                    gs * size,
                    color_op(c, false),
                    px(*gx),
                    py(*gy)
                );
            }
            math::Item::Rule { x: rx, y: ry, w, h } => {
                let _ = writeln!(
                    page,
                    "{} {:.2} {:.2} {:.2} {:.2} re f",
                    color_op(color, false),
                    px(*rx),
                    py(ry + h),
                    w * size,
                    (h * size).max(0.3)
                );
            }
            math::Item::Path { points, width } => {
                let mut ops = format!("{} {:.2} w 1 J 1 j", color_op(color, true), (width * size).max(0.3));
                for (k, (a, b)) in points.iter().enumerate() {
                    let _ = write!(ops, " {:.2} {:.2} {}", px(*a), py(*b), if k == 0 { "m" } else { "l" });
                }
                let _ = writeln!(page, "{ops} S");
            }
        }
    }
}
