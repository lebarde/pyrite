//! Pyrite's application icon, drawn in code (an original design, nothing taken from elsewhere):
//! a pyritohedron, the crystal's pentagon-faced form, seen face on, on a slate rounded square.
//! The window manager shows it (Alt-Tab, task bar). Shapes are on a 64 × 64 grid, filled with
//! 4 × 4 samples per pixel; the facets' shared edges stay a hair apart, so the slate shows
//! between them as a thin line.

/// The slate square: its inset, corner radius and colour.
const BACK: (f32, f32, [u8; 3]) = (2.0, 14.0, [0x1F, 0x24, 0x33]);

/// The facets, back to front: points on the 64 grid, colour.
const FACETS: &[(&[(f32, f32)], [u8; 3])] = &[
    (&[(32.0, 8.0), (54.0, 20.0), (44.0, 26.0), (32.0, 18.0)], [0xE3, 0xB9, 0x4E]),
    (&[(54.0, 20.0), (54.0, 44.0), (40.0, 42.0), (44.0, 26.0)], [0xB9, 0x8C, 0x2C]),
    (&[(54.0, 44.0), (32.0, 56.0), (40.0, 42.0)], [0x8E, 0x6A, 0x1C]),
    (&[(32.0, 56.0), (10.0, 44.0), (24.0, 42.0), (40.0, 42.0)], [0xA2, 0x7A, 0x24]),
    (&[(10.0, 44.0), (10.0, 20.0), (20.0, 26.0), (24.0, 42.0)], [0xC9, 0x9A, 0x35]),
    (&[(10.0, 20.0), (32.0, 8.0), (32.0, 18.0), (20.0, 26.0)], [0xF0, 0xCD, 0x63]),
    (&[(32.0, 18.0), (44.0, 26.0), (40.0, 42.0), (24.0, 42.0), (20.0, 26.0)], [0xF7, 0xDA, 0x7C]),
];

/// How far each facet pulls in from its edges, on the grid (the line between facets).
const SEAM: f32 = 0.45;
/// The largest icon drawn.
pub const MAX_SIZE: u32 = 512;

/// Whether `p` is inside the polygon (even-odd).
fn inside(poly: &[(f32, f32)], p: (f32, f32)) -> bool {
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
fn to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    (qx * qx + qy * qy).sqrt()
}

/// Inside the polygon and at least [`SEAM`] from its edges.
fn in_facet(poly: &[(f32, f32)], p: (f32, f32)) -> bool {
    if !inside(poly, p) {
        return false;
    }
    let mut prev = poly.last().copied().unwrap_or_default();
    for &cur in poly {
        if to_segment(p, prev, cur) < SEAM {
            return false;
        }
        prev = cur;
    }
    true
}

/// Inside the rounded square.
fn in_back(p: (f32, f32)) -> bool {
    let (inset, r, _) = BACK;
    let (lo, hi) = (inset, 64.0 - inset);
    if p.0 < lo || p.0 > hi || p.1 < lo || p.1 > hi {
        return false;
    }
    let cx = p.0.clamp(lo + r, hi - r);
    let cy = p.1.clamp(lo + r, hi - r);
    let (dx, dy) = (p.0 - cx, p.1 - cy);
    dx * dx + dy * dy <= r * r
}

/// The colour at a point of the grid, if any.
fn sample(p: (f32, f32)) -> Option<[u8; 3]> {
    if !in_back(p) {
        return None;
    }
    let facet = FACETS.iter().rev().find(|(poly, _)| in_facet(poly, p));
    Some(facet.map_or(BACK.2, |(_, c)| *c))
}

/// The icon as RGBA pixels, `size` × `size` (clamped to 16..=[`MAX_SIZE`]).
pub fn rgba(size: u32) -> (Vec<u8>, u32) {
    const N: u32 = 4;
    let size = size.clamp(16, MAX_SIZE);
    let scale = 64.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..N {
                for sx in 0..N {
                    let p = (
                        (x as f32 + (sx as f32 + 0.5) / N as f32) * scale,
                        (y as f32 + (sy as f32 + 0.5) / N as f32) * scale,
                    );
                    if let Some([cr, cg, cb]) = sample(p) {
                        r += u32::from(cr);
                        g += u32::from(cg);
                        b += u32::from(cb);
                        a += 1;
                    }
                }
            }
            let px = if a == 0 {
                [0, 0, 0, 0]
            } else {
                // Colour averaged over the covered samples; coverage is the alpha.
                let avg = |v: u32| u8::try_from(v / a).unwrap_or(u8::MAX);
                [avg(r), avg(g), avg(b), u8::try_from(a * 255 / (N * N)).unwrap_or(u8::MAX)]
            };
            out.extend_from_slice(&px);
        }
    }
    (out, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_a_gold_crystal_on_a_rounded_slate_square() {
        let (px, size) = rgba(64);
        assert_eq!(size, 64);
        assert_eq!(px.len(), 64 * 64 * 4);
        let at = |x: usize, y: usize| {
            let i = (y * 64 + x) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        // Rounded corners are transparent; the edge of the square is slate.
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(3, 32), [0x1F, 0x24, 0x33, 255]);
        // The middle facet is the lightest gold.
        assert_eq!(at(32, 30), [0xF7, 0xDA, 0x7C, 255]);
        // Out-of-range sizes are clamped.
        assert_eq!(rgba(0).1, 16);
        assert_eq!(rgba(100_000).1, MAX_SIZE);
    }
}
