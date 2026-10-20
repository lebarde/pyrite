//! Icons drawn in code: original shapes, no image files, nothing from another product.
//! Each icon is a few strokes in a unit square, scaled to the button.

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Undo,
    Redo,
    Bold,
}

/// A point of the unit square mapped into `r`.
fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

/// `named_fonts`: the bundled faces are loaded (else egui's default font is used).
pub fn paint(icon: Icon, p: &Painter, r: Rect, c: Color32, named_fonts: bool) {
    let s = Stroke::new(1.6, c);
    match icon {
        Icon::New => {
            // A sheet with a folded corner.
            let pts = [at(r, 0.2, 0.05), at(r, 0.62, 0.05), at(r, 0.85, 0.3), at(r, 0.85, 0.95), at(r, 0.2, 0.95)];
            for w in pts.windows(2) {
                if let [a, b] = w {
                    p.line_segment([*a, *b], s);
                }
            }
            p.line_segment([at(r, 0.2, 0.95), at(r, 0.2, 0.05)], s);
            p.line_segment([at(r, 0.62, 0.05), at(r, 0.62, 0.3)], s);
            p.line_segment([at(r, 0.62, 0.3), at(r, 0.85, 0.3)], s);
        }
        Icon::Undo | Icon::Redo => {
            // A hooked arrow; Redo is the mirror image.
            let m = |x: f32| if icon == Icon::Undo { x } else { 1.0 - x };
            p.line_segment([at(r, m(0.15), 0.4), at(r, m(0.65), 0.4)], s);
            let center = at(r, m(0.65), 0.6);
            let radius = 0.2 * r.height();
            let steps = 12;
            let mut prev = at(r, m(0.65), 0.4);
            for i in 1..=steps {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / steps as f32;
                let dx = if icon == Icon::Undo { a.cos() } else { -a.cos() };
                let next = center + vec2(dx * radius, a.sin() * radius);
                p.line_segment([prev, next], s);
                prev = next;
            }
            p.line_segment([at(r, m(0.15), 0.4), at(r, m(0.32), 0.25)], s);
            p.line_segment([at(r, m(0.15), 0.4), at(r, m(0.32), 0.55)], s);
        }
        Icon::Bold => {
            // The letter in the bundled bold face.
            let family =
                if named_fonts { egui::FontFamily::Name("sans-bold".into()) } else { egui::FontFamily::Proportional };
            let font = egui::FontId::new(r.height() * 1.1, family);
            p.text(r.center(), Align2::CENTER_CENTER, "B", font, c);
        }
    }
}
