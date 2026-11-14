//! The icon drawn: `assets/pyrite.svg`, the owner's design, by a tiny rasterizer for the few
//! SVG shapes it may use (a rounded `rect`, `polygon`s with `fill-opacity`,
//! `line`s in a `g` that gives their stroke, `circle`s) on its 64 × 64 view box. The window
//! manager shows it (Alt-Tab, task bar). Each pixel takes 4 × 4 samples; shapes are composited
//! in order, "source over".

/// The icon's source, compiled in.
const SVG: &str = include_str!("../../../assets/pyrite.svg");
/// The view box's side.
const GRID: f32 = 64.0;
/// The most shapes read from the source (it has 43).
const MAX_SHAPES: usize = 1024;
/// The largest icon drawn.
pub const MAX_SIZE: u32 = 512;

type Pt = (f32, f32);

#[derive(Debug, Clone, PartialEq)]
enum Geometry {
    /// Rounded rectangle: corner, size, corner radius.
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
    },
    Polygon(Vec<Pt>),
    /// A segment with round caps, `width` wide.
    Line {
        a: Pt,
        b: Pt,
        width: f32,
    },
    Circle {
        c: Pt,
        r: f32,
    },
}

/// A shape and its paint: RGB and opacity.
#[derive(Debug, Clone, PartialEq)]
struct Shape {
    geometry: Geometry,
    color: [u8; 3],
    opacity: f32,
}

/// `name="value"` in a tag's attributes.
fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attrs;
    loop {
        let (before, after) = rest.split_once(&format!("{name}=\""))?;
        let (value, tail) = after.split_once('"')?;
        // A whole attribute name: preceded by a space (`fill` must not match `x-fill`).
        if before.is_empty() || before.ends_with(char::is_whitespace) {
            return Some(value);
        }
        rest = tail;
    }
}

fn num(attrs: &str, name: &str) -> Option<f32> {
    attr(attrs, name)?.trim().parse().ok().filter(|v: &f32| v.is_finite())
}

/// `#RRGGBB`.
fn color(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// The shapes of the source, in painting order; what it doesn't know is skipped.
fn shapes(svg: &str) -> Vec<Shape> {
    let mut out = Vec::new();
    // Stroke inherited from enclosing `g`s: colour, width.
    let mut strokes: Vec<Option<([u8; 3], f32)>> = Vec::new();
    let mut rest = svg;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((tag, tail)) = after.split_once('>') else { break };
        rest = tail;
        if out.len() >= MAX_SHAPES {
            break;
        }
        let tag = tag.trim().trim_end_matches('/');
        let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let attrs = format!(" {attrs}");
        let opacity = num(&attrs, "fill-opacity").unwrap_or(1.0).clamp(0.0, 1.0);
        let fill = attr(&attrs, "fill").and_then(color);
        let geometry = match name {
            "g" => {
                let stroke =
                    attr(&attrs, "stroke").and_then(color).map(|c| (c, num(&attrs, "stroke-width").unwrap_or(1.0)));
                strokes.push(stroke.or_else(|| strokes.last().copied().flatten()));
                continue;
            }
            "/g" => {
                strokes.pop();
                continue;
            }
            "rect" => Geometry::Rect {
                x: num(&attrs, "x").unwrap_or(0.0),
                y: num(&attrs, "y").unwrap_or(0.0),
                w: num(&attrs, "width").unwrap_or(0.0),
                h: num(&attrs, "height").unwrap_or(0.0),
                r: num(&attrs, "rx").unwrap_or(0.0),
            },
            "polygon" => {
                let values: Vec<f32> = attr(&attrs, "points")
                    .unwrap_or("")
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(|v| v.parse().ok())
                    .collect();
                Geometry::Polygon(values.as_chunks::<2>().0.iter().map(|&[x, y]| (x, y)).collect())
            }
            "circle" => Geometry::Circle {
                c: (num(&attrs, "cx").unwrap_or(0.0), num(&attrs, "cy").unwrap_or(0.0)),
                r: num(&attrs, "r").unwrap_or(0.0),
            },
            "line" => {
                let own =
                    attr(&attrs, "stroke").and_then(color).map(|c| (c, num(&attrs, "stroke-width").unwrap_or(1.0)));
                let Some((c, width)) = own.or_else(|| strokes.last().copied().flatten()) else { continue };
                out.push(Shape {
                    geometry: Geometry::Line {
                        a: (num(&attrs, "x1").unwrap_or(0.0), num(&attrs, "y1").unwrap_or(0.0)),
                        b: (num(&attrs, "x2").unwrap_or(0.0), num(&attrs, "y2").unwrap_or(0.0)),
                        width,
                    },
                    color: c,
                    opacity: num(&attrs, "stroke-opacity").unwrap_or(1.0).clamp(0.0, 1.0),
                });
                continue;
            }
            _ => continue,
        };
        if let Some(c) = fill {
            out.push(Shape { geometry, color: c, opacity });
        }
    }
    out
}

/// Whether `p` is inside the polygon (even-odd).
fn inside(poly: &[Pt], p: Pt) -> bool {
    let mut hit = false;
    let mut prev = poly.last().copied().unwrap_or_default();
    for &cur in poly {
        if (cur.1 > p.1) != (prev.1 > p.1) {
            let x = prev.0 + (p.1 - prev.1) / (cur.1 - prev.1) * (cur.0 - prev.0);
            if p.0 < x {
                hit = !hit;
            }
        }
        prev = cur;
    }
    hit
}

/// The distance from `p` to the segment `a`–`b`.
fn to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    (qx * qx + qy * qy).sqrt()
}

impl Geometry {
    fn contains(&self, p: Pt) -> bool {
        match self {
            Geometry::Rect { x, y, w, h, r } => {
                let (x1, y1) = (x + w, y + h);
                if p.0 < *x || p.0 > x1 || p.1 < *y || p.1 > y1 {
                    return false;
                }
                let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
                let cx = p.0.clamp(x + r, x1 - r);
                let cy = p.1.clamp(y + r, y1 - r);
                let (dx, dy) = (p.0 - cx, p.1 - cy);
                dx * dx + dy * dy <= r * r
            }
            Geometry::Polygon(points) => inside(points, p),
            Geometry::Line { a, b, width } => to_segment(p, *a, *b) <= width / 2.0,
            Geometry::Circle { c, r } => {
                let (dx, dy) = (p.0 - c.0, p.1 - c.1);
                dx * dx + dy * dy <= r * r
            }
        }
    }
}

/// The premultiplied colour (0..=1) at a point of the grid.
fn sample(shapes: &[Shape], p: Pt) -> [f32; 4] {
    let mut px = [0.0f32; 4];
    for s in shapes.iter().filter(|s| s.geometry.contains(p)) {
        let a = s.opacity;
        let [r, g, b] = s.color.map(|v| f32::from(v) / 255.0);
        px = [r * a + px[0] * (1.0 - a), g * a + px[1] * (1.0 - a), b * a + px[2] * (1.0 - a), a + px[3] * (1.0 - a)];
    }
    px
}

/// The icon as RGBA pixels, `size` × `size` (clamped to 16..=[`MAX_SIZE`]): the crystal on a
/// transparent ground (the owner's choice: a dark square around it looked black under GNOME).
pub fn rgba(size: u32) -> (Vec<u8>, u32) {
    raster(&shapes(SVG), size)
}

/// The crystal's reach from the grid's centre, in grid units: its farthest point, a line's
/// round cap counted.
fn reach(shapes: &[Shape]) -> f32 {
    let c = GRID / 2.0;
    let far = |p: Pt, extra: f32| ((p.0 - c).powi(2) + (p.1 - c).powi(2)).sqrt() + extra;
    shapes
        .iter()
        .map(|s| match &s.geometry {
            Geometry::Rect { x, y, w, h, .. } => [(*x, *y), (x + w, *y), (*x, y + h), (x + w, y + h)]
                .into_iter()
                .map(|p| far(p, 0.0))
                .fold(0.0, f32::max),
            Geometry::Polygon(points) => points.iter().map(|p| far(*p, 0.0)).fold(0.0, f32::max),
            Geometry::Line { a, b, width } => far(*a, width / 2.0).max(far(*b, width / 2.0)),
            Geometry::Circle { c: centre, r } => far(*centre, *r),
        })
        .fold(0.0, f32::max)
}

/// Android's adaptive icon: its foreground layer, `size` × `size` for 108 units, the crystal
/// centred and reaching 32 units from the centre. The launcher cuts the layer to a shape of
/// its own (a circle 72 across on a Pixel) and guarantees a circle 66 across: the crystal
/// fills it (as a legacy icon, it was shrunk inside the launcher's white circle).
pub fn adaptive_foreground(size: u32) -> (Vec<u8>, u32) {
    let shapes = shapes(SVG);
    // 32 of the layer's 108 units for the crystal's reach: the grid shown is wider.
    let span = reach(&shapes).max(1.0) * 108.0 / 32.0;
    let origin = GRID / 2.0 - span / 2.0;
    raster_view(&shapes, size, (origin, origin), span)
}

fn raster(shapes: &[Shape], size: u32) -> (Vec<u8>, u32) {
    raster_view(shapes, size, (0.0, 0.0), GRID)
}

/// The grid's square at `origin`, `span` units across, drawn `size` × `size`.
fn raster_view(shapes: &[Shape], size: u32, origin: Pt, span: f32) -> (Vec<u8>, u32) {
    const N: u32 = 4;
    let size = size.clamp(16, MAX_SIZE);
    let scale = span / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..N {
                for sx in 0..N {
                    let p = (
                        origin.0 + (x as f32 + (sx as f32 + 0.5) / N as f32) * scale,
                        origin.1 + (y as f32 + (sy as f32 + 0.5) / N as f32) * scale,
                    );
                    let [r, g, b, a] = sample(shapes, p);
                    acc = [acc[0] + r, acc[1] + g, acc[2] + b, acc[3] + a];
                }
            }
            let n = (N * N) as f32;
            let alpha = acc[3] / n;
            // Back from premultiplied: the colour is the covered samples' average.
            let channel = |v: f32| if acc[3] > 0.0 { (v / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8 } else { 0 };
            out.extend_from_slice(&[
                channel(acc[0]),
                channel(acc[1]),
                channel(acc[2]),
                (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    (out, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Android's adaptive icon (owner's request, 2026-11-14: the crystal was tiny in the
    /// launcher's circle): its foreground layer is 108 units, of which the launcher shows a
    /// circle 72 across and guarantees 66. The crystal fills that circle and stays inside it.
    #[test]
    fn the_adaptive_foreground_fills_the_safe_circle() {
        let size = 432u32;
        let (px, side) = adaptive_foreground(size);
        assert_eq!(side, size);
        let c = size as f32 / 2.0;
        let unit = size as f32 / 108.0;
        let mut reach = 0.0f32;
        for y in 0..size {
            for x in 0..size {
                let a = px.get(((y * size + x) * 4 + 3) as usize).copied().unwrap_or(0);
                if a > 0 {
                    let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
                    reach = reach.max((dx * dx + dy * dy).sqrt());
                }
            }
        }
        assert!(reach <= 33.0 * unit, "inside the safe circle: {}", reach / unit);
        assert!(reach >= 30.0 * unit, "filling it: {}", reach / unit);
    }

    #[test]
    fn the_source_svg_is_read_whole() {
        let s = shapes(SVG);
        let count = |f: fn(&Geometry) -> bool| s.iter().filter(|s| f(&s.geometry)).count();
        assert_eq!(count(|g| matches!(g, Geometry::Rect { .. })), 0);
        assert_eq!(count(|g| matches!(g, Geometry::Polygon(p) if p.len() == 5)), 6);
        assert_eq!(count(|g| matches!(g, Geometry::Line { width, .. } if *width == 1.5)), 21);
        assert_eq!(count(|g| matches!(g, Geometry::Circle { .. })), 16);
        assert_eq!(s.first().map(|s| s.color), Some([0x94, 0x9A, 0xA2]));
        assert!(s.iter().any(|s| s.opacity == 0.5));
    }

    /// Owner's bug (2026-11-10): GNOME showed the dark square around the crystal as black. The
    /// icon is the crystal alone, on a transparent ground (the title bar shows it on the theme's
    /// colour too).
    #[test]
    fn the_icon_is_the_owners_crystal_on_a_transparent_ground() {
        let (px, size) = rgba(64);
        assert_eq!(size, 64);
        assert_eq!(px.len(), 64 * 64 * 4);
        let at = |x: usize, y: usize| {
            let i = (y * 64 + x) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        // Around the crystal, nothing: no corner, no square.
        for (x, y) in [(0, 0), (3, 32), (32, 3), (63, 63), (60, 32)] {
            assert_eq!(at(x, y)[3], 0, "({x}, {y})");
        }
        // The middle dot is white.
        assert_eq!(at(32, 32), [0xFF, 0xFF, 0xFF, 255]);
        // Out-of-range sizes are clamped.
        assert_eq!(rgba(0).1, 16);
        assert_eq!(rgba(100_000).1, MAX_SIZE);
    }

    #[test]
    fn hostile_svg_never_panics() {
        for src in [
            "",
            "<",
            "<polygon points=\"1,\" fill=\"#zz\"/>",
            "<g><line x1=\"nan\"/></g></g></g>",
            "<rect rx=\"-5\" width=\"1e40\" fill=\"#ffffff\"/>",
        ] {
            let s = shapes(src);
            for s in &s {
                let _ = s.geometry.contains((1.0, 1.0));
            }
        }
    }
}
