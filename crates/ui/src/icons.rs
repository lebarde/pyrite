//! Icons: the engine's SVG path data ([`pyrite_engine::icons`], original shapes on a 24 × 24
//! grid, no image files, nothing from another product). [`paint`] reads the path
//! ([`pyrite_engine::icons::outline`]) and strokes it in the theme's colour, scaled to the
//! button.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};
use pyrite_engine::icons::outline;

/// Bold is drawn with a heavier line.
fn weight(name: &str) -> f32 {
    if name == "bold" { 1.5 } else { 1.0 }
}

/// Paint the icon named `name` ([`pyrite_engine::icons::ICONS`]) into `r` in colour `c`;
/// nothing for an unknown name.
pub fn paint(name: &str, p: &Painter, r: Rect, c: Color32) {
    let Some(d) = pyrite_engine::icons::path(name) else { return };
    let scale = r.width().min(r.height()) / 24.0;
    let origin = r.center() - egui::vec2(12.0, 12.0) * scale;
    let stroke = Stroke::new((1.9 * scale * weight(name)).clamp(1.0, 4.0), c);
    for (pts, closed) in outline(d) {
        let pts: Vec<Pos2> = pts.into_iter().map(|q| origin + egui::vec2(q.x, q.y) * scale).collect();
        p.add(if closed { Shape::closed_line(pts, stroke) } else { Shape::line(pts, stroke) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_drawable_path_on_the_grid() {
        for (name, d) in pyrite_engine::icons::ICONS {
            let o = outline(d);
            assert!(!o.is_empty(), "{name}");
            for (pts, _) in &o {
                for p in pts {
                    assert!((0.0..=24.0).contains(&p.x) && (0.0..=24.0).contains(&p.y), "{name}: {p:?}");
                }
            }
        }
    }
}
