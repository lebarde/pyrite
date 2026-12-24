//! The characters a terminal draws itself instead of taking them from the font: box drawing
//! (U+2500 to U+257F), block elements (U+2580 to U+259F), braille (U+2800 to U+28FF), the
//! triangles programs mark a sort or a fold with (U+25B2 to U+25C5) and the separators of
//! Powerline prompts (U+E0B0 to U+E0B3).
//!
//! `htop`, `btop`, `tmux`, `mc` and shell prompts draw frames, bars and graphs with them, cell
//! against cell. A font rarely has them all (the bundled Liberation Mono has the light lines and
//! a few blocks), and the glyphs it has are sized for its own line height, not the cell's, so a
//! frame breaks between lines and blocks leave seams. Drawn here as shapes measured on the cell,
//! they meet their neighbours exactly, as in every modern terminal.
//!
//! [`marks`] gives a character's shapes in the cell's own coordinates (points, from its top
//! left); the window paints them in the cell's ink. Nothing here knows a toolkit.

/// A shape that makes up a drawn character, in the cell's coordinates (from its top left).
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A filled rectangle; `alpha` of the ink (255: solid; less for the shades ░ ▒ ▓).
    #[allow(missing_docs)]
    Rect { min: [f32; 2], max: [f32; 2], alpha: u8 },
    /// A filled convex polygon.
    Polygon(Vec<[f32; 2]>),
    /// A line through the points, `width` thick (a curve is many short steps).
    #[allow(missing_docs)]
    Line { points: Vec<[f32; 2]>, width: f32 },
}

/// Whether the window draws `c` itself ([`marks`]) rather than with the font.
pub fn drawn(c: char) -> bool {
    matches!(u32::from(c), 0x2500..=0x259F | 0x2800..=0x28FF | 0x25B2..=0x25C5 | 0xE0B0..=0xE0B3)
}

/// How far a solid shape that reaches the cell's edge goes past it: anti-aliasing softens each
/// shape's edge over a pixel, and two softened edges side by side leave a faint seam between
/// two blocks; going half a pixel past, each covers the other's soft edge.
const BLEED: f32 = 0.5;

/// The shapes of `c` in a cell `w` wide and `h` tall; empty for a character that isn't drawn
/// (or a cell too small to draw in).
pub fn marks(c: char, w: f32, h: f32) -> Vec<Mark> {
    if !(w >= 1.0 && h >= 1.0 && w.is_finite() && h.is_finite()) {
        return Vec::new();
    }
    let cell = Cell::new(w, h);
    let code = u32::from(c);
    let mut out = match code {
        0x2500..=0x257F => cell.box_drawing(code),
        0x2580..=0x259F => cell.block(code),
        0x2800..=0x28FF => cell.braille(code - 0x2800),
        0x25B2..=0x25C5 => cell.triangle(code),
        0xE0B0..=0xE0B3 => cell.powerline(code),
        _ => Vec::new(),
    };
    for m in &mut out {
        if let Mark::Rect { min, max, alpha: 255 } = m {
            bleed(min, max, w, h);
        }
    }
    out
}

/// Push a solid rectangle's sides that lie on the cell's edge [`BLEED`] past it.
fn bleed(min: &mut [f32; 2], max: &mut [f32; 2], w: f32, h: f32) {
    let [x0, y0] = min;
    let [x1, y1] = max;
    if *x0 <= 0.0 {
        *x0 -= BLEED;
    }
    if *y0 <= 0.0 {
        *y0 -= BLEED;
    }
    if *x1 >= w {
        *x1 += BLEED;
    }
    if *y1 >= h {
        *y1 += BLEED;
    }
}

/// What a box-drawing arm is, from the junction to one side of the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    None,
    Light,
    Heavy,
    Double,
}

/// The four arms of a box-drawing character: up, right, down, left.
type Arms = [Arm; 4];

/// The cell measured: its size, the line weights, and where the lines' centres fall.
struct Cell {
    w: f32,
    h: f32,
    /// A light line's thickness; a heavy one is twice that. A tenth of the width, as fonts draw
    /// them at text sizes, and never less than a pixel.
    light: f32,
    heavy: f32,
    /// How far each line of a double one is from the centre: the two lines and the gap between
    /// them are each a light line wide.
    gap: f32,
    /// The centre lines, placed so that a light line covers whole pixels.
    cx: f32,
    cy: f32,
}

impl Cell {
    fn new(w: f32, h: f32) -> Cell {
        let light = (w / 10.0).round().max(1.0);
        let centre = |size: f32| ((size - light) / 2.0).round() + light / 2.0;
        Cell { w, h, light, heavy: light * 2.0, gap: light, cx: centre(w), cy: centre(h) }
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Mark {
        Mark::Rect { min: [x0.min(x1), y0.min(y1)], max: [x0.max(x1), y0.max(y1)], alpha: 255 }
    }

    /// Half the width of a line of this kind across its centre (a double one: both lines).
    fn half(&self, arm: Arm) -> f32 {
        match arm {
            Arm::None => 0.0,
            Arm::Light => self.light / 2.0,
            Arm::Heavy => self.heavy / 2.0,
            Arm::Double => self.gap + self.light / 2.0,
        }
    }

    // --- Box drawing ---

    fn box_drawing(&self, code: u32) -> Vec<Mark> {
        match code {
            0x2504 | 0x2505 => self.dashes(false, code == 0x2505, 3),
            0x2506 | 0x2507 => self.dashes(true, code == 0x2507, 3),
            0x2508 | 0x2509 => self.dashes(false, code == 0x2509, 4),
            0x250A | 0x250B => self.dashes(true, code == 0x250B, 4),
            0x254C | 0x254D => self.dashes(false, code == 0x254D, 2),
            0x254E | 0x254F => self.dashes(true, code == 0x254F, 2),
            0x256D..=0x2570 => self.arc(code),
            0x2571..=0x2573 => self.diagonals(code),
            _ => arms(code).map(|a| self.junction(a)).unwrap_or_default(),
        }
    }

    /// The arms of a junction, each from its side of the cell to where it meets the others.
    fn junction(&self, arms: Arms) -> Vec<Mark> {
        let [up, right, down, left] = arms;
        let mut out = Vec::new();
        // Horizontal arms: across is y; the side arms are up (before) and down (after).
        for (arm, toward_right) in [(right, true), (left, false)] {
            for (offset, reach) in self.lines(arm, up, down) {
                let (y0, y1) =
                    (self.cy + offset - self.thickness(arm) / 2.0, self.cy + offset + self.thickness(arm) / 2.0);
                out.push(if toward_right {
                    Cell::rect(self.cx + reach, y0, self.w, y1)
                } else {
                    Cell::rect(0.0, y0, self.cx - reach, y1)
                });
            }
        }
        // Vertical arms: across is x; the side arms are left (before) and right (after).
        for (arm, toward_down) in [(down, true), (up, false)] {
            for (offset, reach) in self.lines(arm, left, right) {
                let (x0, x1) =
                    (self.cx + offset - self.thickness(arm) / 2.0, self.cx + offset + self.thickness(arm) / 2.0);
                out.push(if toward_down {
                    Cell::rect(x0, self.cy + reach, x1, self.h)
                } else {
                    Cell::rect(x0, 0.0, x1, self.cy - reach)
                });
            }
        }
        out
    }

    /// One line's thickness in an arm of this kind (each of a double's two lines is light).
    fn thickness(&self, arm: Arm) -> f32 {
        if arm == Arm::Heavy { self.heavy } else { self.light }
    }

    /// The lines of an arm: each one's offset across from the centre line, and where it starts
    /// along, measured from the centre toward the arm's side (negative: it starts past the
    /// centre, to cover the lines it meets). `before` and `after` are the arms across it on
    /// either side (up and down for a horizontal arm, left and right for a vertical one).
    fn lines(&self, arm: Arm, before: Arm, after: Arm) -> Vec<(f32, f32)> {
        match arm {
            Arm::None => Vec::new(),
            Arm::Light | Arm::Heavy => {
                // A double line passing across stops it at its near line (╟); otherwise it runs
                // over the lines across to close the corner (└, ╓).
                let reach = if before == Arm::Double && after == Arm::Double {
                    self.gap
                } else {
                    -self.half(before).max(self.half(after))
                };
                vec![(0.0, reach)]
            }
            Arm::Double => {
                // Each line turns into the arm on its side when there is one (the inner corner
                // of ╔), or runs to the far side of the arm on the other side (the outer one).
                let start = |near: Arm, far: Arm| match (near, far) {
                    (Arm::Double, _) => self.gap - self.light / 2.0,
                    (Arm::None, Arm::None) => 0.0,
                    (Arm::None, far) => -self.half(far),
                    (near, _) => self.half(near),
                };
                vec![(-self.gap, start(before, after)), (self.gap, start(after, before))]
            }
        }
    }

    /// `count` dashes along the cell, light or heavy, across it when `vertical`.
    fn dashes(&self, vertical: bool, heavy: bool, count: u8) -> Vec<Mark> {
        let s = if heavy { self.heavy } else { self.light };
        let length = if vertical { self.h } else { self.w };
        let step = length / f32::from(count);
        // A dash is two thirds of its step, the gap the rest, half of it on each side.
        let dash = (step * 2.0 / 3.0).round().max(1.0);
        (0..count)
            .map(|i| {
                let start = (f32::from(i) * step + (step - dash) / 2.0).round();
                if vertical {
                    Cell::rect(self.cx - s / 2.0, start, self.cx + s / 2.0, start + dash)
                } else {
                    Cell::rect(start, self.cy - s / 2.0, start + dash, self.cy + s / 2.0)
                }
            })
            .collect()
    }

    /// A rounded corner (╭ ╮ ╯ ╰): from the side it opens down or up to the side it opens right
    /// or left, through a quarter circle about the centre.
    fn arc(&self, code: u32) -> Vec<Mark> {
        /// The quarter circle's steps: smooth at a cell's size.
        const STEPS: u8 = 8;
        // Which way the corner opens: +1 right or down, -1 left or up.
        let (sx, sy) = match code {
            0x256D => (1.0, 1.0),
            0x256E => (-1.0, 1.0),
            0x256F => (-1.0, -1.0),
            _ => (1.0, -1.0),
        };
        let r = (self.w / 2.0).min(self.h / 2.0);
        let (ox, oy) = (self.cx + r * sx, self.cy + r * sy);
        let edge_y = if sy > 0.0 { self.h } else { 0.0 };
        let edge_x = if sx > 0.0 { self.w } else { 0.0 };
        let mut points = vec![[self.cx, edge_y]];
        for i in 0..=STEPS {
            let a = std::f32::consts::FRAC_PI_2 * f32::from(i) / f32::from(STEPS);
            points.push([ox - sx * r * a.cos(), oy - sy * r * a.sin()]);
        }
        points.push([edge_x, self.cy]);
        vec![Mark::Line { points, width: self.light }]
    }

    /// ╱ ╲ ╳, corner to corner.
    fn diagonals(&self, code: u32) -> Vec<Mark> {
        let rising = Mark::Line { points: vec![[0.0, self.h], [self.w, 0.0]], width: self.light };
        let falling = Mark::Line { points: vec![[0.0, 0.0], [self.w, self.h]], width: self.light };
        match code {
            0x2571 => vec![rising],
            0x2572 => vec![falling],
            _ => vec![rising, falling],
        }
    }

    // --- Block elements ---

    fn block(&self, code: u32) -> Vec<Mark> {
        let (w, h) = (self.w, self.h);
        let eighth_x = |n: u8| (w * f32::from(n) / 8.0).round();
        let eighth_y = |n: u8| (h * f32::from(n) / 8.0).round();
        let shade = |alpha: u8| vec![Mark::Rect { min: [0.0, 0.0], max: [w, h], alpha }];
        let (mx, my) = ((w / 2.0).round(), (h / 2.0).round());
        let quadrants = |ul: bool, ur: bool, ll: bool, lr: bool| {
            [(ul, 0.0, 0.0, mx, my), (ur, mx, 0.0, w, my), (ll, 0.0, my, mx, h), (lr, mx, my, w, h)]
                .into_iter()
                .filter(|q| q.0)
                .map(|(_, x0, y0, x1, y1)| Cell::rect(x0, y0, x1, y1))
                .collect()
        };
        match code {
            0x2580 => vec![Cell::rect(0.0, 0.0, w, my)],
            // ▁ to █: the lower eighths.
            0x2581..=0x2588 => {
                let n = (code - 0x2580) as u8;
                vec![Cell::rect(0.0, h - eighth_y(n), w, h)]
            }
            // ▉ to ▏: the left eighths, seven down to one.
            0x2589..=0x258F => {
                let n = (0x2590 - code) as u8;
                vec![Cell::rect(0.0, 0.0, eighth_x(n), h)]
            }
            0x2590 => vec![Cell::rect(mx, 0.0, w, h)],
            0x2591 => shade(64),
            0x2592 => shade(128),
            0x2593 => shade(192),
            0x2594 => vec![Cell::rect(0.0, 0.0, w, eighth_y(1))],
            0x2595 => vec![Cell::rect(w - eighth_x(1), 0.0, w, h)],
            0x2596 => quadrants(false, false, true, false),
            0x2597 => quadrants(false, false, false, true),
            0x2598 => quadrants(true, false, false, false),
            0x2599 => quadrants(true, false, true, true),
            0x259A => quadrants(true, false, false, true),
            0x259B => quadrants(true, true, true, false),
            0x259C => quadrants(true, true, false, true),
            0x259D => quadrants(false, true, false, false),
            0x259E => quadrants(false, true, true, false),
            _ => quadrants(false, true, true, true),
        }
    }

    // --- Braille ---

    /// The dots of braille pattern `bits` (U+2800 + bits): two columns of four, Unicode's dot
    /// numbering (1 2 3 down the left, 4 5 6 down the right, then 7 and 8 at the bottom).
    fn braille(&self, bits: u32) -> Vec<Mark> {
        const DOTS: [(u32, u8, u8); 8] = [
            (0x01, 0, 0),
            (0x02, 0, 1),
            (0x04, 0, 2),
            (0x08, 1, 0),
            (0x10, 1, 1),
            (0x20, 1, 2),
            (0x40, 0, 3),
            (0x80, 1, 3),
        ];
        let size = (self.w / 4.0).round().max(1.0);
        DOTS.iter()
            .filter(|(bit, ..)| bits & bit != 0)
            .map(|&(_, col, row)| {
                let x = (self.w * (1.0 + 2.0 * f32::from(col)) / 4.0 - size / 2.0).round();
                let y = (self.h * (1.0 + 2.0 * f32::from(row)) / 8.0 - size / 2.0).round();
                Mark::Rect { min: [x, y], max: [x + size, y + size], alpha: 255 }
            })
            .collect()
    }

    // --- Triangles and Powerline ---

    /// ▲ △ ▴ ▵ ▶ ▷ ▸ ▹ ► ▻ ▼ ▽ ▾ ▿ ◀ ◁ ◂ ◃ ◄ ◅: filled or hollow, full-size or small, pointing
    /// up, right, down or left, centred in the cell.
    fn triangle(&self, code: u32) -> Vec<Mark> {
        // Unicode's order: up (4), right (6, with the two pointers), down (4), left (6).
        let (direction, i) = match code {
            0x25B2..=0x25B5 => (0, code - 0x25B2),
            0x25B6..=0x25BB => (1, code - 0x25B6),
            0x25BC..=0x25BF => (2, code - 0x25BC),
            _ => (3, code - 0x25C0),
        };
        let hollow = i % 2 == 1;
        // 0, 1: full size; 2, 3: small; 4, 5: a pointer (as wide, flatter).
        let (base, depth) = match i / 2 {
            0 => (0.8, 0.7),
            1 => (0.5, 0.45),
            _ => (0.5, 0.8),
        };
        let (base, depth) = (base * self.w, depth * self.w);
        let (x, y) = (self.w / 2.0, self.h / 2.0);
        let points = match direction {
            0 => vec![[x - base / 2.0, y + depth / 2.0], [x, y - depth / 2.0], [x + base / 2.0, y + depth / 2.0]],
            1 => vec![[x - depth / 2.0, y - base / 2.0], [x + depth / 2.0, y], [x - depth / 2.0, y + base / 2.0]],
            2 => vec![[x - base / 2.0, y - depth / 2.0], [x + base / 2.0, y - depth / 2.0], [x, y + depth / 2.0]],
            _ => vec![[x + depth / 2.0, y - base / 2.0], [x - depth / 2.0, y], [x + depth / 2.0, y + base / 2.0]],
        };
        vec![shape(points, hollow, self.light)]
    }

    /// Powerline's separators: a solid arrow the full cell (, ), or its outline (, ).
    fn powerline(&self, code: u32) -> Vec<Mark> {
        let (w, h) = (self.w, self.h);
        match code {
            0xE0B0 => vec![Mark::Polygon(vec![[-BLEED, -BLEED], [w, h / 2.0], [-BLEED, h + BLEED]])],
            0xE0B1 => vec![Mark::Line { points: vec![[0.0, 0.0], [w, h / 2.0], [0.0, h]], width: self.light }],
            0xE0B2 => vec![Mark::Polygon(vec![[w + BLEED, -BLEED], [0.0, h / 2.0], [w + BLEED, h + BLEED]])],
            _ => vec![Mark::Line { points: vec![[w, 0.0], [0.0, h / 2.0], [w, h]], width: self.light }],
        }
    }
}

/// A polygon, filled, or outlined `width` thick when `hollow`.
fn shape(points: Vec<[f32; 2]>, hollow: bool, width: f32) -> Mark {
    if hollow {
        let mut closed = points;
        if let Some(&first) = closed.first() {
            closed.push(first);
        }
        Mark::Line { points: closed, width }
    } else {
        Mark::Polygon(points)
    }
}

/// The arms of the box-drawing characters that are junctions of straight lines (U+2500 to
/// U+257F, but for the dashes, the arcs and the diagonals): up, right, down, left.
#[allow(clippy::too_many_lines, reason = "a table: one row per case")]
fn arms(code: u32) -> Option<Arms> {
    use Arm::{Double as D, Heavy as H, Light as L, None as N};
    let a = match code {
        0x2500 => [N, L, N, L],
        0x2501 => [N, H, N, H],
        0x2502 => [L, N, L, N],
        0x2503 => [H, N, H, N],
        0x250C => [N, L, L, N],
        0x250D => [N, H, L, N],
        0x250E => [N, L, H, N],
        0x250F => [N, H, H, N],
        0x2510 => [N, N, L, L],
        0x2511 => [N, N, L, H],
        0x2512 => [N, N, H, L],
        0x2513 => [N, N, H, H],
        0x2514 => [L, L, N, N],
        0x2515 => [L, H, N, N],
        0x2516 => [H, L, N, N],
        0x2517 => [H, H, N, N],
        0x2518 => [L, N, N, L],
        0x2519 => [L, N, N, H],
        0x251A => [H, N, N, L],
        0x251B => [H, N, N, H],
        0x251C => [L, L, L, N],
        0x251D => [L, H, L, N],
        0x251E => [H, L, L, N],
        0x251F => [L, L, H, N],
        0x2520 => [H, L, H, N],
        0x2521 => [H, H, L, N],
        0x2522 => [L, H, H, N],
        0x2523 => [H, H, H, N],
        0x2524 => [L, N, L, L],
        0x2525 => [L, N, L, H],
        0x2526 => [H, N, L, L],
        0x2527 => [L, N, H, L],
        0x2528 => [H, N, H, L],
        0x2529 => [H, N, L, H],
        0x252A => [L, N, H, H],
        0x252B => [H, N, H, H],
        0x252C => [N, L, L, L],
        0x252D => [N, L, L, H],
        0x252E => [N, H, L, L],
        0x252F => [N, H, L, H],
        0x2530 => [N, L, H, L],
        0x2531 => [N, L, H, H],
        0x2532 => [N, H, H, L],
        0x2533 => [N, H, H, H],
        0x2534 => [L, L, N, L],
        0x2535 => [L, L, N, H],
        0x2536 => [L, H, N, L],
        0x2537 => [L, H, N, H],
        0x2538 => [H, L, N, L],
        0x2539 => [H, L, N, H],
        0x253A => [H, H, N, L],
        0x253B => [H, H, N, H],
        0x253C => [L, L, L, L],
        0x253D => [L, L, L, H],
        0x253E => [L, H, L, L],
        0x253F => [L, H, L, H],
        0x2540 => [H, L, L, L],
        0x2541 => [L, L, H, L],
        0x2542 => [H, L, H, L],
        0x2543 => [H, L, L, H],
        0x2544 => [H, H, L, L],
        0x2545 => [L, L, H, H],
        0x2546 => [L, H, H, L],
        0x2547 => [H, H, L, H],
        0x2548 => [L, H, H, H],
        0x2549 => [H, L, H, H],
        0x254A => [H, H, H, L],
        0x254B => [H, H, H, H],
        0x2550 => [N, D, N, D],
        0x2551 => [D, N, D, N],
        0x2552 => [N, D, L, N],
        0x2553 => [N, L, D, N],
        0x2554 => [N, D, D, N],
        0x2555 => [N, N, L, D],
        0x2556 => [N, N, D, L],
        0x2557 => [N, N, D, D],
        0x2558 => [L, D, N, N],
        0x2559 => [D, L, N, N],
        0x255A => [D, D, N, N],
        0x255B => [L, N, N, D],
        0x255C => [D, N, N, L],
        0x255D => [D, N, N, D],
        0x255E => [L, D, L, N],
        0x255F => [D, L, D, N],
        0x2560 => [D, D, D, N],
        0x2561 => [L, N, L, D],
        0x2562 => [D, N, D, L],
        0x2563 => [D, N, D, D],
        0x2564 => [N, D, L, D],
        0x2565 => [N, L, D, L],
        0x2566 => [N, D, D, D],
        0x2567 => [L, D, N, D],
        0x2568 => [D, L, N, L],
        0x2569 => [D, D, N, D],
        0x256A => [L, D, L, D],
        0x256B => [D, L, D, L],
        0x256C => [D, D, D, D],
        0x2574 => [N, N, N, L],
        0x2575 => [L, N, N, N],
        0x2576 => [N, L, N, N],
        0x2577 => [N, N, L, N],
        0x2578 => [N, N, N, H],
        0x2579 => [H, N, N, N],
        0x257A => [N, H, N, N],
        0x257B => [N, N, H, N],
        0x257C => [N, H, N, L],
        0x257D => [L, N, H, N],
        0x257E => [N, L, N, H],
        0x257F => [H, N, L, N],
        _ => return None,
    };
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell of the default theme's code at 16 px: some 9.6 points wide, 19 tall.
    const W: f32 = 9.6;
    const H: f32 = 19.0;

    fn rects(c: char) -> Vec<([f32; 2], [f32; 2])> {
        marks(c, W, H)
            .into_iter()
            .filter_map(|m| match m {
                Mark::Rect { min, max, .. } => Some((min, max)),
                _ => None,
            })
            .collect()
    }

    /// Whether point `p` is inside one of `c`'s rectangles.
    fn inked(c: char, p: [f32; 2]) -> bool {
        rects(c).iter().any(|(a, b)| p[0] >= a[0] && p[0] <= b[0] && p[1] >= a[1] && p[1] <= b[1])
    }

    #[test]
    fn every_drawn_character_has_shapes_inside_its_cell() {
        let ranges = [0x2500..=0x259F, 0x2801..=0x28FF, 0x25B2..=0x25C5, 0xE0B0..=0xE0B3];
        for c in ranges.into_iter().flatten().filter_map(char::from_u32) {
            assert!(drawn(c), "{c} U+{:04X}", u32::from(c));
            let ms = marks(c, W, H);
            assert!(!ms.is_empty(), "{c} U+{:04X} has no shape", u32::from(c));
            let inside = |p: &[f32; 2]| {
                p[0] >= -BLEED && p[0] <= W + BLEED && p[1] >= -BLEED && p[1] <= H + BLEED && p[0].is_finite()
            };
            for m in &ms {
                let ok = match m {
                    Mark::Rect { min, max, .. } => inside(min) && inside(max) && min[0] < max[0] && min[1] < max[1],
                    Mark::Polygon(ps) => ps.len() >= 3 && ps.iter().all(inside),
                    Mark::Line { points, width } => points.len() >= 2 && points.iter().all(inside) && *width >= 1.0,
                };
                assert!(ok, "{c} U+{:04X}: {m:?}", u32::from(c));
            }
        }
        assert!(marks('\u{2800}', W, H).is_empty(), "the blank braille pattern draws nothing");
        assert!(!drawn('a') && marks('a', W, H).is_empty());
    }

    #[test]
    fn lines_run_edge_to_edge_and_meet_at_the_centre() {
        let c = Cell::new(W, H);
        // ─ crosses the whole cell at the centre line, past both edges.
        assert!(inked('─', [-0.25, c.cy]) && inked('─', [W + 0.25, c.cy]));
        assert!(!inked('─', [c.cx, 1.0]));
        // │ runs top to bottom.
        assert!(inked('│', [c.cx, -0.25]) && inked('│', [c.cx, H + 0.25]));
        // ┌ goes right and down from the centre, and its corner is closed.
        assert!(
            inked('┌', [W, c.cy]) && inked('┌', [c.cx, H]) && inked('┌', [c.cx - c.light / 2.0, c.cy - c.light / 2.0])
        );
        assert!(!inked('┌', [1.0, c.cy]) && !inked('┌', [c.cx, 1.0]));
        // ━ is twice as thick as ─.
        let thick = |ch: char| rects(ch).iter().map(|(a, b)| b[1] - a[1]).fold(0.0, f32::max);
        assert_eq!(thick('━'), 2.0 * thick('─'));
    }

    #[test]
    fn double_lines_turn_their_corners_and_cross() {
        let c = Cell::new(W, H);
        // ═: two lines, a gap between them.
        assert!(inked('═', [1.0, c.cy - c.gap]) && inked('═', [1.0, c.cy + c.gap]) && !inked('═', [1.0, c.cy]));
        // ╔: the outer line turns at (cx - g, cy - g), the inner one at (cx + g, cy + g); the
        // inside of the corner stays empty.
        assert!(inked('╔', [c.cx - c.gap, c.cy - c.gap]));
        assert!(inked('╔', [c.cx + c.gap, c.cy + c.gap]));
        assert!(!inked('╔', [c.cx - c.gap, c.cy - c.gap - c.light]), "nothing above the outer corner");
        assert!(!inked('╔', [c.cx, c.cy]), "the gap between the lines is empty at the corner");
        // ╬: four corners, the centre empty.
        assert!(!inked('╬', [c.cx, c.cy]));
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            assert!(inked('╬', [c.cx + sx * c.gap, c.cy + sy * c.gap]));
        }
        // ╟: the single arm stops at the near line of the double one, not between them.
        assert!(inked('╟', [c.cx + c.gap, c.cy]) && !inked('╟', [c.cx, c.cy]));
    }

    #[test]
    fn blocks_fill_their_part_of_the_cell() {
        // █ covers the whole cell, past its edges (no seam to the next one).
        assert_eq!(rects('█'), vec![([-BLEED, -BLEED], [W + BLEED, H + BLEED])]);
        // ▄ the lower half, ▌ the left half.
        assert!(inked('▄', [W / 2.0, H - 1.0]) && !inked('▄', [W / 2.0, 1.0]));
        assert!(inked('▌', [1.0, H / 2.0]) && !inked('▌', [W - 1.0, H / 2.0]));
        // ▁ is an eighth, ▇ seven.
        let height = |ch: char| rects(ch).iter().map(|(a, b)| b[1].min(H) - a[1]).sum::<f32>();
        assert!(height('▁') < height('▄') && height('▄') < height('▇'));
        // ▚: the upper left and lower right quadrants.
        assert!(inked('▚', [1.0, 1.0]) && inked('▚', [W - 1.0, H - 1.0]) && !inked('▚', [W - 1.0, 1.0]));
        // The shades are translucent, and don't bleed.
        assert!(matches!(marks('▒', W, H).as_slice(), [Mark::Rect { min: [0.0, 0.0], alpha: 128, .. }]));
    }

    #[test]
    fn braille_has_a_dot_for_each_bit() {
        assert_eq!(marks('⣿', W, H).len(), 8);
        assert_eq!(marks('⠁', W, H).len(), 1);
        // Dot 1 is at the top left, dot 8 at the bottom right.
        assert!(inked('⠁', [W / 4.0, H / 8.0]) && !inked('⠁', [3.0 * W / 4.0, 7.0 * H / 8.0]));
        assert!(inked('⢀', [3.0 * W / 4.0, 7.0 * H / 8.0]));
    }

    #[test]
    fn hollow_triangles_are_outlines_and_filled_ones_polygons() {
        assert!(matches!(marks('▲', W, H).as_slice(), [Mark::Polygon(p)] if p.len() == 3));
        assert!(matches!(marks('▽', W, H).as_slice(), [Mark::Line { points, .. }] if points.len() == 4));
        // ▼ points down: its tip is below its base.
        let Some(Mark::Polygon(p)) = marks('▼', W, H).into_iter().next() else { panic!("▼") };
        assert!(p.iter().map(|q| q[1]).fold(0.0, f32::max) > H / 2.0);
    }

    #[test]
    fn a_cell_too_small_or_odd_draws_nothing_and_never_panics() {
        for (w, h) in [(0.0, 10.0), (10.0, 0.0), (f32::NAN, 10.0), (f32::INFINITY, 10.0), (-3.0, -3.0)] {
            assert!(marks('█', w, h).is_empty(), "{w} × {h}");
        }
        // The smallest cell still draws.
        assert!(!marks('╬', 1.0, 1.0).is_empty());
    }
}
