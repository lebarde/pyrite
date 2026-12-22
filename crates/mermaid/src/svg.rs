//! A laid-out diagram as an SVG picture, in the theme's colours (the engine reads them from
//! the style tree: `div.mermaid` and its `shape`/`edge` nodes).

use std::fmt::Write as _;

use super::{Anchor, Geometry, Item, Point, Role};

/// How one role is painted: RGBA colours, a stroke width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// The inside of shapes.
    pub fill: [u8; 4],
    /// Lines and outlines.
    pub stroke: [u8; 4],
    /// The width of the lines, in pixels.
    pub stroke_width: f32,
    /// Text.
    pub text: [u8; 4],
}

impl Default for Paint {
    fn default() -> Self {
        Paint { fill: [255, 255, 255, 255], stroke: [60, 60, 60, 255], stroke_width: 1.0, text: [30, 30, 30, 255] }
    }
}

/// The theme's look for diagrams.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// The picture's background (transparent: none).
    pub background: [u8; 4],
    /// The text's font family.
    pub font_family: String,
    /// How each role is painted; what isn't here gets [`Paint::default`].
    pub paints: Vec<(Role, Paint)>,
}

impl Look {
    /// How `role` is painted.
    pub fn paint(&self, role: Role) -> Paint {
        self.paints.iter().find(|(r, _)| *r == role).map(|(_, p)| *p).unwrap_or_default()
    }
}

/// A text as SVG holds it, its control characters left out.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().filter(|c| !c.is_control()) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn color(c: [u8; 4]) -> String {
    let [r, g, b, a] = c;
    if a == 255 { format!("rgb({r},{g},{b})") } else { format!("rgba({r},{g},{b},{:.3})", f32::from(a) / 255.0) }
}

fn n(v: f32) -> String {
    if v.is_finite() { format!("{v:.1}") } else { "0".into() }
}

fn path(points: &[Point], closed: bool) -> String {
    let mut d = String::new();
    for (i, p) in points.iter().enumerate() {
        let _ = write!(d, "{}{} {} ", if i == 0 { "M" } else { "L" }, n(p.x), n(p.y));
    }
    if closed {
        d.push('Z');
    }
    d.trim_end().to_string()
}

/// The diagram as an SVG document.
pub fn svg(g: &Geometry, look: &Look) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="{f}" font-size="{s}">"#,
        w = n(g.width),
        h = n(g.height),
        f = escape(&look.font_family),
        s = n(g.font_size),
    );
    if look.background[3] > 0 {
        let _ = writeln!(out, r#"<rect width="100%" height="100%" fill="{}"/>"#, color(look.background));
    }
    let lh = g.font_size * g.line_height;
    for it in &g.items {
        match it {
            Item::Shape(s) => {
                let p = look.paint(s.role);
                let _ = writeln!(
                    out,
                    r#"<path d="{}" fill="{}" stroke="{}" stroke-width="{}"/>"#,
                    path(&s.polygon(), true),
                    color(p.fill),
                    color(p.stroke),
                    n(p.stroke_width)
                );
                for d in s.details() {
                    let _ = writeln!(
                        out,
                        r#"<path d="{}" fill="none" stroke="{}" stroke-width="{}"/>"#,
                        path(&d, false),
                        color(p.stroke),
                        n(p.stroke_width)
                    );
                }
            }
            Item::Line(l) => {
                let p = look.paint(l.role);
                let dash = if l.dashed {
                    format!(
                        r#" stroke-dasharray="{} {}""#,
                        n(p.stroke_width * 3.0 + 1.0),
                        n(p.stroke_width * 3.0 + 1.0)
                    )
                } else {
                    String::new()
                };
                let _ = writeln!(
                    out,
                    r#"<path d="{}" fill="none" stroke="{}" stroke-width="{}" stroke-linejoin="round"{dash}/>"#,
                    path(&l.points, false),
                    color(p.stroke),
                    n(p.stroke_width)
                );
            }
            Item::Head(h) => {
                let p = look.paint(h.role);
                let _ = writeln!(out, r#"<path d="{}" fill="{}"/>"#, path(&h.points, true), color(p.stroke));
            }
            Item::Text(t) => {
                let p = look.paint(t.role);
                let anchor = match t.anchor {
                    Anchor::Middle => "middle",
                    Anchor::Start => "start",
                };
                let size = g.font_size * t.size;
                let step = lh * t.size;
                let y0 = t.at.y - step * (t.lines.len().saturating_sub(1) as f32) / 2.0;
                let weight = if t.bold { r#" font-weight="bold""# } else { "" };
                for (i, line) in t.lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let _ = writeln!(
                        out,
                        r#"<text x="{}" y="{}" text-anchor="{anchor}" dominant-baseline="central" font-size="{}" fill="{}"{weight}>{}</text>"#,
                        n(t.at.x),
                        n(y0 + step * i as f32),
                        n(size),
                        color(p.text),
                        escape(line)
                    );
                }
            }
        }
    }
    out.push_str("</svg>\n");
    out
}
