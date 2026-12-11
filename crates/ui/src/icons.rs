//! Icons: the engine's SVG path data ([`pyrite_engine::icons`], original shapes on a 24 × 24
//! grid, no image files, nothing from another product). [`paint`] reads the path
//! ([`pyrite_engine::icons::outline`]) and strokes it in the theme's colour, scaled to the
//! button; [`paint_styled`] draws it as a node's style says, turned and sized by its `rotate`
//! and `scale` (which an animation may change at each frame).

use egui::emath::Rot2;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};
use pyrite_engine::icons::outline;
use pyrite_engine::style::ComputedStyle;

/// The side of the grid the icons are drawn on.
const GRID: f32 = 24.0;
/// Below this size, in points, an icon is not drawn: its strokes would make a dot.
const LEAST: f32 = 1.0;

/// Bold is drawn with a heavier line.
fn weight(name: &str) -> f32 {
    if name == "bold" { 1.5 } else { 1.0 }
}

/// Paint the icon named `name` ([`pyrite_engine::icons::ICONS`]) into `r` in colour `c`;
/// nothing for an unknown name.
pub fn paint(name: &str, p: &Painter, r: Rect, c: Color32) {
    draw(name, p, r, c, Turn::NONE);
}

/// Paint the icon named `name` into `r` as the node styled `s` shows it: in its colour faded by
/// its opacity, turned by its `rotate` and sized by its `scale` around the middle of `r`;
/// nothing for a hidden node or an unknown name.
pub fn paint_styled(name: &str, p: &Painter, r: Rect, s: &ComputedStyle) {
    if s.hidden {
        return;
    }
    draw(name, p, r, crate::look::tint(s.color, s), Turn { degrees: s.rotate, scale: s.scale });
}

/// How an icon is turned and sized around its middle.
#[derive(Clone, Copy)]
struct Turn {
    /// Clockwise.
    degrees: f32,
    /// A multiple of the icon's size in its place; negative, it is flipped.
    scale: f32,
}

impl Turn {
    const NONE: Turn = Turn { degrees: 0.0, scale: 1.0 };

    /// Where a point of the grid goes in `r`: the grid fits `r`, its middle on `r`'s middle,
    /// then turned and sized around it.
    fn place(self, r: Rect) -> impl Fn(Pos2) -> Pos2 {
        let unit = r.width().min(r.height()) / GRID * self.scale;
        let rotation = Rot2::from_angle(self.degrees.to_radians());
        let middle = r.center();
        move |q| middle + rotation * (egui::vec2(q.x - GRID / 2.0, q.y - GRID / 2.0) * unit)
    }
}

fn draw(name: &str, p: &Painter, r: Rect, c: Color32, turn: Turn) {
    let Some(d) = pyrite_engine::icons::path(name) else { return };
    let unit = r.width().min(r.height()) / GRID * turn.scale.abs();
    if unit * GRID < LEAST {
        return;
    }
    let stroke = Stroke::new((1.9 * unit * weight(name)).clamp(1.0, 4.0), c);
    let place = turn.place(r);
    for (pts, closed) in outline(d) {
        let pts: Vec<Pos2> = pts.into_iter().map(|q| place(Pos2::new(q.x, q.y))).collect();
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

    /// An icon turns clockwise around the middle of its place, and grows or shrinks around it.
    #[test]
    fn an_icon_turns_and_grows_around_its_middle() {
        let r = Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(48.0, 48.0));
        let right_middle = Pos2::new(24.0, 12.0);
        let near = |a: Pos2, b: Pos2| a.distance(b) < 0.001;
        assert!(near(Turn::NONE.place(r)(right_middle), egui::pos2(148.0, 74.0)));
        assert!(near(Turn::NONE.place(r)(Pos2::new(0.0, 0.0)), r.min), "as `paint` always drew it");
        let quarter = Turn { degrees: 90.0, scale: 1.0 };
        assert!(near(quarter.place(r)(right_middle), egui::pos2(124.0, 98.0)), "the right goes down");
        let half = Turn { degrees: 0.0, scale: 0.5 };
        assert!(near(half.place(r)(right_middle), egui::pos2(136.0, 74.0)));
    }
}
