//! A small painter of pictures (a canvas exported as PNG): shapes filled with smooth edges,
//! lines of a width, text in the bundled fonts, pictures, onto opaque pixels. Pure Rust on what
//! the tree has (ttf-parser for the glyphs' outlines, image for decoding and PNG): no new
//! dependency. Its filling counts the area each pixel's share of the outline covers (the
//! method of font-rs, Raph Levien's, MIT/Apache-2.0), so edges are smooth without sampling.

use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// The most pixels a picture holds (about 100 MB of them).
pub const MAX_PIXELS: u64 = 25_000_000;
/// The longest side, in pixels.
pub const MAX_SIDE: u32 = 16_384;

/// A colour: red, green, blue, opacity.
pub type Rgba = [u8; 4];

/// A shape's outlines, as closed polygons (curves are made of short lines as they are added).
#[derive(Clone, Debug, Default)]
pub struct Path {
    contours: Vec<Vec<(f32, f32)>>,
}

impl Path {
    /// Begin a contour here.
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(vec![(x, y)]);
    }

    /// A straight line to here.
    pub fn line_to(&mut self, x: f32, y: f32) {
        match self.contours.last_mut() {
            Some(c) => c.push((x, y)),
            None => self.move_to(x, y),
        }
    }

    fn last(&self) -> (f32, f32) {
        self.contours.last().and_then(|c| c.last()).copied().unwrap_or((0.0, 0.0))
    }

    /// How many lines a curve over these points is made of.
    fn steps(points: &[(f32, f32)]) -> usize {
        let hull: f32 = points
            .windows(2)
            .map(|w| match w {
                [a, b] => (b.0 - a.0).hypot(b.1 - a.1),
                _ => 0.0,
            })
            .sum();
        ((hull / 3.0).ceil() as usize).clamp(1, 64)
    }

    /// A curve with one control point (TrueType's), as short lines.
    pub fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = self.last();
        let n = Path::steps(&[p0, (x1, y1), (x, y)]);
        for k in 1..=n {
            let t = k as f32 / n as f32;
            let u = 1.0 - t;
            self.line_to(u * u * p0.0 + 2.0 * u * t * x1 + t * t * x, u * u * p0.1 + 2.0 * u * t * y1 + t * t * y);
        }
    }

    /// A curve with two (OpenType's, PDF's), as short lines.
    pub fn cubic_to(&mut self, c1: (f32, f32), c2: (f32, f32), to: (f32, f32)) {
        let p0 = self.last();
        let n = Path::steps(&[p0, c1, c2, to]);
        for k in 1..=n {
            let p = cubic(&[p0, c1, c2, to], k as f32 / n as f32);
            self.line_to(p.0, p.1);
        }
    }

    /// A rectangle with rounded corners.
    pub fn rounded(x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> Path {
        let r = radius.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let mut p = Path::default();
        p.move_to(x0 + r, y0);
        p.line_to(x1 - r, y0);
        p.quad_to(x1, y0, x1, y0 + r);
        p.line_to(x1, y1 - r);
        p.quad_to(x1, y1, x1 - r, y1);
        p.line_to(x0 + r, y1);
        p.quad_to(x0, y1, x0, y1 - r);
        p.line_to(x0, y0 + r);
        p.quad_to(x0, y0, x0 + r, y0);
        p
    }

    /// A line through `points`, `width` wide (each piece a band; where they meet, they overlap).
    pub fn stroke(points: &[(f32, f32)], width: f32) -> Path {
        let mut p = Path::default();
        let h = width / 2.0;
        for w in points.windows(2) {
            let [a, b] = w else { continue };
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            if len <= f32::EPSILON {
                continue;
            }
            // A little longer at both ends: no seam where two pieces meet at an angle.
            let (ux, uy) = (dx / len * h, dy / len * h);
            let (nx, ny) = (-uy, ux);
            p.move_to(a.0 - ux + nx, a.1 - uy + ny);
            p.line_to(b.0 + ux + nx, b.1 + uy + ny);
            p.line_to(b.0 + ux - nx, b.1 + uy - ny);
            p.line_to(a.0 - ux - nx, a.1 - uy - ny);
        }
        p
    }

    /// `other`'s outlines added to these (`other` is left empty).
    pub fn append(&mut self, other: &mut Path) {
        self.contours.append(&mut other.contours);
    }

    /// A polygon through `points`.
    pub fn polygon(points: &[(f32, f32)]) -> Path {
        let mut p = Path::default();
        for (i, q) in points.iter().enumerate() {
            if i == 0 { p.move_to(q.0, q.1) } else { p.line_to(q.0, q.1) }
        }
        p
    }
}

/// A point of a cubic curve.
pub fn cubic(p: &[(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let [a, b, c, d] = p;
    let (k0, k1, k2, k3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (k0 * a.0 + k1 * b.0 + k2 * c.0 + k3 * d.0, k0 * a.1 + k1 * b.1 + k2 * c.1 + k3 * d.1)
}

/// A rectangle shapes are cut to: left, top, right, bottom, in pixels.
pub type Clip = (f32, f32, f32, f32);

/// Opaque pixels, row after row.
pub struct Pixmap {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    data: Vec<u8>,
}

fn add(acc: &mut [f32], i: usize, v: f32) {
    if let Some(a) = acc.get_mut(i) {
        *a += v;
    }
}

/// Add the line `p0`–`p1` (relative to the area's corner) to `acc`: how much of each pixel the
/// shape covers, as a difference along its row. `w` and `h`: the area's size, `stride` its row.
fn accumulate(acc: &mut [f32], stride: usize, w: f32, h: usize, p0: (f32, f32), p1: (f32, f32)) {
    if (p0.1 - p1.1).abs() <= f32::EPSILON {
        return;
    }
    let (dir, a, b) = if p0.1 < p1.1 { (1.0, p0, p1) } else { (-1.0, p1, p0) };
    let dxdy = (b.0 - a.0) / (b.1 - a.1);
    let mut x = a.0;
    if a.1 < 0.0 {
        x -= a.1 * dxdy;
    }
    let first = a.1.max(0.0) as usize;
    let end = (b.1.ceil().max(0.0) as usize).min(h);
    for y in first..end {
        let row = y * stride;
        let dy = ((y + 1) as f32).min(b.1) - (y as f32).max(a.1);
        let next = x + dxdy * dy;
        let d = dy * dir;
        // Cut to the area: what lies left or right of it adds at its edge.
        let (lo, hi) = if x < next { (x, next) } else { (next, x) };
        let (lo, hi) = (lo.clamp(0.0, w), hi.clamp(0.0, w));
        let lof = lo.floor();
        let loi = lof as usize;
        let hic = hi.ceil();
        let hii = hic as usize;
        if hii <= loi + 1 {
            let xm = 0.5 * (lo + hi) - lof;
            add(acc, row + loi, d - d * xm);
            add(acc, row + loi + 1, d * xm);
        } else {
            let s = (hi - lo).recip();
            let x0f = lo - lof;
            let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
            let x1f = hi - hic + 1.0;
            let am = 0.5 * s * x1f * x1f;
            add(acc, row + loi, d * a0);
            if hii == loi + 2 {
                add(acc, row + loi + 1, d * (1.0 - a0 - am));
            } else {
                let a1 = s * (1.5 - x0f);
                add(acc, row + loi + 1, d * (a1 - a0));
                for xi in loi + 2..hii - 1 {
                    add(acc, row + xi, d * s);
                }
                let a2 = a1 + (hii - loi - 3) as f32 * s;
                add(acc, row + hii - 1, d * (1.0 - a2 - am));
            }
            add(acc, row + hii, d * am);
        }
        x = next;
    }
}

impl Pixmap {
    /// `width` × `height` pixels of `background`; `None` past [`MAX_PIXELS`] or [`MAX_SIDE`].
    pub fn new(width: u32, height: u32, background: Rgba) -> Option<Pixmap> {
        let pixels = u64::from(width) * u64::from(height);
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || pixels > MAX_PIXELS {
            return None;
        }
        let [r, g, b, _] = background;
        let data = [r, g, b, 255].repeat(usize::try_from(pixels).ok()?);
        Some(Pixmap { width, height, data })
    }

    /// The colour of a pixel (tests).
    pub fn pixel(&self, x: u32, y: u32) -> Option<Rgba> {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = self.data.get(i..i + 4)?;
        Some([*p.first()?, *p.get(1)?, *p.get(2)?, *p.get(3)?])
    }

    /// Lay `color` over the pixel at `i` (its first byte), `cover` of it.
    fn blend(&mut self, i: usize, color: Rgba, cover: f32) {
        let a = cover * f32::from(color[3]) / 255.0;
        if a <= 0.0 {
            return;
        }
        if let Some(px) = self.data.get_mut(i..i + 3) {
            for (p, c) in px.iter_mut().zip(color) {
                *p = (f32::from(*p) * (1.0 - a) + f32::from(c) * a).round() as u8;
            }
        }
    }

    fn area(&self, clip: Clip) -> Clip {
        (clip.0.max(0.0), clip.1.max(0.0), clip.2.min(self.width as f32), clip.3.min(self.height as f32))
    }

    /// Fill `path` with `color` (where its outlines wind round, any way), cut to `clip`.
    pub fn fill(&mut self, path: &Path, color: Rgba, clip: Clip) {
        let pts = path.contours.iter().flatten();
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in pts {
            (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
        }
        let (cx0, cy0, cx1, cy1) = self.area(clip);
        let (bx0, by0) = (x0.max(cx0).floor(), y0.max(cy0).floor());
        let (bx1, by1) = (x1.min(cx1).ceil(), y1.min(cy1).ceil());
        if !(bx1 > bx0 && by1 > by0) || !x0.is_finite() {
            return;
        }
        let (w, h) = ((bx1 - bx0) as usize, (by1 - by0) as usize);
        let stride = w + 2;
        let mut acc = vec![0.0f32; stride.saturating_mul(h)];
        // Rows outside the area are skipped; what lies left or right of it adds at its edges.
        for c in &path.contours {
            let Some(first) = c.first() else { continue };
            for (a, b) in c.iter().zip(c.iter().skip(1).chain(std::iter::once(first))) {
                let p = |q: &(f32, f32)| (q.0 - bx0, q.1 - by0);
                accumulate(&mut acc, stride, w as f32, h, p(a), p(b));
            }
        }
        let (ox, oy) = (bx0 as usize, by0 as usize);
        for y in 0..h {
            let mut sum = 0.0f32;
            let row = acc.get(y * stride..y * stride + w).unwrap_or(&[]);
            let mut covers = Vec::with_capacity(w);
            for v in row {
                sum += v;
                covers.push(sum.abs().min(1.0));
            }
            for (x, cover) in covers.into_iter().enumerate() {
                if cover > 0.002 {
                    let i = ((oy + y) * self.width as usize + ox + x) * 4;
                    self.blend(i, color, cover);
                }
            }
        }
    }

    /// Draw `picture` (RGBA pixels) into the rectangle `to` (pixels), cut to `clip`.
    pub fn picture(&mut self, picture: &image::RgbaImage, to: Clip, clip: Clip) {
        let (w, h) = ((to.2 - to.0).round(), (to.3 - to.1).round());
        if w < 1.0 || h < 1.0 || w > MAX_SIDE as f32 || h > MAX_SIDE as f32 {
            return;
        }
        let sized = image::imageops::resize(picture, w as u32, h as u32, image::imageops::FilterType::Triangle);
        let (cx0, cy0, cx1, cy1) = self.area(clip);
        for (px, py, p) in sized.enumerate_pixels() {
            let (x, y) = (to.0.round() + px as f32, to.1.round() + py as f32);
            if x < cx0 || y < cy0 || x >= cx1 || y >= cy1 {
                continue;
            }
            let i = (y as usize * self.width as usize + x as usize) * 4;
            self.blend(i, p.0, 1.0);
        }
    }

    /// The pixels, four bytes each (red, green, blue, opacity), row after row.
    pub fn rgba(&self) -> &[u8] {
        &self.data
    }

    /// The pixels as a PNG file.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        use image::ImageEncoder as _;
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&self.data, self.width, self.height, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// A font to write with: its face, parsed once, and the face for the Arabic letters it lacks.
pub struct Font {
    face: Face<'static>,
    data: &'static [u8],
    arabic: Option<(Face<'static>, &'static [u8])>,
}

/// A glyph's outline, scaled and placed.
struct Outline<'a> {
    path: &'a mut Path,
    x: f32,
    y: f32,
    k: f32,
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.x + x * self.k, self.y - y * self.k);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.x + x * self.k, self.y - y * self.k);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(self.x + x1 * self.k, self.y - y1 * self.k, self.x + x * self.k, self.y - y * self.k);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p = |a: f32, b: f32| (self.x + a * self.k, self.y - b * self.k);
        let (c1, c2, to) = (p(x1, y1), p(x2, y2), p(x, y));
        self.path.cubic_to(c1, c2, to);
    }
    fn close(&mut self) {}
}

impl Font {
    /// Read a font's file; `None` when it isn't one.
    pub fn new(data: &'static [u8]) -> Option<Font> {
        Face::parse(data, 0).ok().map(|face| Font { face, data, arabic: None })
    }

    /// The same font, with `data` for the Arabic letters it lacks.
    pub fn with_arabic(mut self, data: &'static [u8]) -> Font {
        self.arabic = Face::parse(data, 0).ok().map(|f| (f, data));
        self
    }

    /// A line's pieces as they show, from the left (Unicode's bidirectional algorithm: a line
    /// goes its first strong character's way), each with its glyphs, already placed: (glyph,
    /// x and y from the pen in font units, which face) and its advance in font units of the
    /// main face. Right-to-left pieces are shaped (Arabic letters joined).
    fn shown(&self, text: &str) -> Vec<(Vec<(GlyphId, f32, f32, bool)>, f32)> {
        let em = f32::from(self.face.units_per_em().max(1));
        let mut out = Vec::new();
        for (r, rtl) in pyrite_render::shape::visual_runs(text, None) {
            let Some(run) = text.get(r) else { continue };
            // The Arabic face for a run of letters the main face lacks.
            let lacks = run.chars().any(|c| c.is_alphabetic() && self.face.glyph_index(c).is_none());
            let other = self.arabic.as_ref().filter(|(f, _)| lacks && run.chars().any(|c| f.glyph_index(c).is_some()));
            let (face, data) = other.map_or((&self.face, self.data), |(f, d)| (f, *d));
            let k = em / f32::from(face.units_per_em().max(1));
            let shaped = if rtl && pyrite_render::shape::has_rtl(run) {
                pyrite_render::shape::shape(data, run, true)
            } else {
                None
            };
            match shaped {
                Some(glyphs) => {
                    let mut at = 0.0f32;
                    let mut placed = Vec::with_capacity(glyphs.len());
                    for g in glyphs {
                        placed.push((GlyphId(g.id), (at + g.dx) * k, g.dy * k, other.is_some()));
                        at += g.advance;
                    }
                    out.push((placed, at * k));
                }
                None => {
                    let mut at = 0.0f32;
                    let mut placed = Vec::new();
                    for c in run.chars() {
                        let g = if other.is_some() { face.glyph_index(c).unwrap_or(GlyphId(0)) } else { self.glyph(c) };
                        placed.push((g, at * k, 0.0, other.is_some()));
                        at += f32::from(face.glyph_hor_advance(g).unwrap_or(0));
                    }
                    out.push((placed, at * k));
                }
            }
        }
        out
    }

    fn glyph(&self, c: char) -> GlyphId {
        self.face.glyph_index(c).or_else(|| self.face.glyph_index('?')).unwrap_or(GlyphId(0))
    }

    /// The main face's units per em over `face`'s: what scales `face`'s outlines like the main
    /// face's.
    fn ratio(&self, face: &Face<'_>) -> f32 {
        f32::from(self.face.units_per_em().max(1)) / f32::from(face.units_per_em().max(1))
    }

    fn scale(&self, size: f32) -> f32 {
        size / f32::from(self.face.units_per_em().max(1))
    }

    /// How wide `text` is at `size` pixels.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        let k = self.scale(size);
        if pyrite_render::shape::has_rtl(text) {
            return self.shown(text).iter().map(|(_, w)| w).sum::<f32>() * k;
        }
        text.chars().map(|c| f32::from(self.face.glyph_hor_advance(self.glyph(c)).unwrap_or(0)) * k).sum()
    }

    /// How far above the baseline the text rises, at `size`.
    pub fn ascent(&self, size: f32) -> f32 {
        f32::from(self.face.ascender()) * self.scale(size)
    }

    /// Write `text` at `size` pixels, its baseline starting at (`x`, `y`).
    pub fn draw(&self, pix: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, color: Rgba, clip: Clip) {
        let k = self.scale(size);
        let mut path = Path::default();
        if pyrite_render::shape::has_rtl(text) {
            let mut at = x;
            for (glyphs, w) in self.shown(text) {
                for (g, dx, dy, arabic) in glyphs {
                    let face = if arabic { self.arabic.as_ref().map_or(&self.face, |(f, _)| f) } else { &self.face };
                    let mut o = Outline { path: &mut path, x: at + dx * k, y: y - dy * k, k: k * self.ratio(face) };
                    let _ = face.outline_glyph(g, &mut o);
                }
                at += w * k;
            }
            pix.fill(&path, color, clip);
            return;
        }
        let mut at = x;
        for c in text.chars() {
            let g = self.glyph(c);
            if !c.is_whitespace() {
                let mut o = Outline { path: &mut path, x: at, y, k };
                let _ = self.face.outline_glyph(g, &mut o);
            }
            at += f32::from(self.face.glyph_hor_advance(g).unwrap_or(0)) * k;
            if at > clip.2 {
                break;
            }
        }
        pix.fill(&path, color, clip);
    }

    /// `text` broken into lines no wider than `width` at `size` (between words; a word too
    /// long goes on a line of its own, cut by the card).
    pub fn wrap(&self, text: &str, size: f32, width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let tried = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && self.width(&tried, size) > width {
                    lines.push(std::mem::take(&mut line));
                    line = word.to_string();
                } else {
                    line = tried;
                }
            }
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgba = [255, 255, 255, 255];
    const BLACK: Rgba = [0, 0, 0, 255];

    #[test]
    fn a_shape_covers_its_pixels_and_smooths_its_edges() {
        let mut p = Pixmap::new(20, 20, WHITE).unwrap();
        p.fill(&Path::polygon(&[(2.0, 2.0), (10.0, 2.0), (10.0, 10.0), (2.0, 10.0)]), BLACK, (0.0, 0.0, 20.0, 20.0));
        assert_eq!(p.pixel(5, 5), Some(BLACK));
        assert_eq!(p.pixel(12, 5), Some(WHITE));
        // Half a pixel covered: half grey.
        p.fill(&Path::polygon(&[(14.0, 2.0), (14.5, 2.0), (14.5, 4.0), (14.0, 4.0)]), BLACK, (0.0, 0.0, 20.0, 20.0));
        let grey = p.pixel(14, 3).unwrap()[0];
        assert!((120..=135).contains(&grey), "{grey}");
        // Cut to the clip, and off the picture: nothing beyond.
        p.fill(&Path::polygon(&[(-5.0, 15.0), (30.0, 15.0), (30.0, 25.0), (-5.0, 25.0)]), BLACK, (0.0, 0.0, 8.0, 20.0));
        assert_eq!(p.pixel(3, 17), Some(BLACK));
        assert_eq!(p.pixel(10, 17), Some(WHITE));
        assert!(Pixmap::new(MAX_SIDE + 1, 1, WHITE).is_none());
        assert!(p.png().unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn text_is_written_in_the_bundled_font() {
        let font = Font::new(pyrite_render::fonts::SANS).unwrap();
        let mut p = Pixmap::new(80, 30, WHITE).unwrap();
        font.draw(&mut p, "Hi", 2.0, 22.0, 20.0, BLACK, (0.0, 0.0, 80.0, 30.0));
        let inked = (0..80).flat_map(|x| (0..30).map(move |y| (x, y))).filter(|(x, y)| p.pixel(*x, *y) != Some(WHITE));
        assert!(inked.count() > 40);
        assert!(font.width("Hi", 20.0) > 10.0);
        let lines = font.wrap("one two three", 20.0, 60.0);
        assert!(lines.len() >= 2 && lines.join(" ") == "one two three", "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains(' ') || font.width(l, 20.0) <= 60.0));
    }

    #[test]
    fn arabic_is_written_in_its_face_with_its_letters_joined() {
        let font = Font::new(pyrite_render::fonts::SANS).unwrap().with_arabic(pyrite_render::fonts::ARABIC);
        assert!(font.width("بب", 20.0) < 2.0 * font.width("ب", 20.0) - 1.0, "joined forms");
        let mut p = Pixmap::new(90, 30, WHITE).unwrap();
        font.draw(&mut p, "مرحبا", 2.0, 22.0, 20.0, BLACK, (0.0, 0.0, 90.0, 30.0));
        let inked = (0..90).flat_map(|x| (0..30).map(move |y| (x, y))).filter(|(x, y)| p.pixel(*x, *y) != Some(WHITE));
        assert!(inked.count() > 40);
        // A line in two scripts measures what its pieces do.
        let whole = font.width("abc שלום", 20.0);
        assert!((whole - font.width("abc ", 20.0) - font.width("שלום", 20.0)).abs() < 0.5, "{whole}");
    }
}
