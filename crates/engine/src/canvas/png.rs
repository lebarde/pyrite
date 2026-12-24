//! A board as a picture (`canvas.exportPng`): every card and arrow as the window draws them, in
//! the theme's colours, on [`crate::raster`]. Text cards show their text without its marks
//! (`**`, `[[ ]]`), note cards their name and the start of the note (or of the part they are
//! narrowed to), picture cards their picture, groups their label and background.

use super::layout::{self, Bounds};
use super::{Canvas, Card, Edge};
use crate::CmdError;
use crate::raster::{Clip, Font, Path, Pixmap, Rgba, cubic};

/// Room around the cards, in board units (a group's label sits above it).
const MARGIN: f32 = 48.0;
/// The most pixels per board unit.
pub const MAX_SCALE: f32 = 4.0;
/// The most lines of text drawn on a card.
const MAX_LINES: usize = 200;

/// How a kind of card is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Behind the text.
    pub fill: Rgba,
    /// Around the card.
    pub border: Rgba,
    /// The text.
    pub text: Rgba,
}

/// The theme's colours and sizes for the board (`canvas`, `card`, `arrow`), in board units.
#[allow(missing_docs)] // Each is the property of the same name in the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub background: Rgba,
    pub text_card: Paint,
    pub file_card: Paint,
    pub link_card: Paint,
    pub group: Paint,
    /// `.color-1` to `.color-6`.
    pub presets: [Paint; 6],
    pub border_width: f32,
    pub radius: f32,
    pub padding: f32,
    pub font_size: f32,
    pub group_font_size: f32,
    pub label_size: f32,
    pub arrow: Rgba,
    pub arrow_width: f32,
    /// External links' colour.
    pub link: Rgba,
}

fn rgba(c: pyrite_style::Rgba) -> Rgba {
    [c.r, c.g, c.b, c.a]
}

impl Look {
    /// The board's look in the theme `a` shows now.
    pub fn of(a: &crate::appearance::Appearance) -> Look {
        let st = |path: &str| a.inspect(path).unwrap_or_default();
        let paint = |path: &str| {
            let s = st(path);
            Paint { fill: rgba(s.background), border: rgba(s.border_color.top), text: rgba(s.color) }
        };
        let card = st("canvas > card.text");
        let board = st("canvas");
        let arrow = st("canvas > arrow");
        let group = st("canvas > card.group");
        let preset = |n: usize| paint(&format!("canvas > card.text.color-{n}"));
        Look {
            background: rgba(board.background),
            text_card: paint("canvas > card.text"),
            file_card: paint("canvas > card.file"),
            link_card: paint("canvas > card.link"),
            group: paint("canvas > card.group"),
            presets: [preset(1), preset(2), preset(3), preset(4), preset(5), preset(6)],
            border_width: card.border_width.top.max(1.0),
            radius: card.border_radius,
            padding: card.padding.left.max(4.0),
            font_size: card.font_size.max(6.0),
            group_font_size: group.font_size.max(6.0),
            label_size: board.font_size.max(6.0),
            arrow: rgba(arrow.border_color.top),
            arrow_width: arrow.border_width.top.max(1.0),
            link: rgba(st("editor > a.external").color),
        }
    }

    /// A card's paint: its kind's, or its colour's.
    fn paint(&self, c: &Card) -> Paint {
        let base = match c.kind.as_str() {
            "group" => self.group,
            "file" => self.file_card,
            "link" => self.link_card,
            _ => self.text_card,
        };
        match c.color.as_deref() {
            Some(n @ ("1" | "2" | "3" | "4" | "5" | "6")) => {
                let i = n.parse::<usize>().unwrap_or(1).saturating_sub(1);
                let p = self.presets.get(i).copied().unwrap_or(base);
                if c.kind == "group" { Paint { fill: with_alpha(p.border, 26), ..p } } else { p }
            }
            Some(hex) => match pyrite_style::value::parse_color(hex) {
                Some(col) => Paint { border: rgba(col), fill: mix(rgba(col), self.background, 0.1), ..base },
                None => base,
            },
            None => base,
        }
    }

    fn arrow_color(&self, e: &Edge) -> Rgba {
        match e.color.as_deref() {
            Some(n @ ("1" | "2" | "3" | "4" | "5" | "6")) => {
                let i = n.parse::<usize>().unwrap_or(1).saturating_sub(1);
                self.presets.get(i).map_or(self.arrow, |p| p.border)
            }
            Some(hex) => pyrite_style::value::parse_color(hex).map_or(self.arrow, rgba),
            None => self.arrow,
        }
    }
}

fn with_alpha(c: Rgba, a: u8) -> Rgba {
    [c[0], c[1], c[2], a]
}

/// `a` over `b`, `k` of it.
fn mix(a: Rgba, b: Rgba, k: f32) -> Rgba {
    let m = |x: u8, y: u8| (f32::from(x) * k + f32::from(y) * (1.0 - k)).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), 255]
}

/// What the cards show, read by the caller: a picture of the vault, a note's text (narrowed to
/// a heading or a block when given one).
pub struct Sources<'a> {
    /// The picture at this path.
    pub picture: &'a dyn Fn(&str) -> Option<image::RgbaImage>,
    /// The note at this path, and the part of it.
    pub note: &'a dyn Fn(&str, Option<&str>) -> Option<String>,
}

/// A line of Markdown as it reads: its marks taken out; whether it is a heading.
fn plain(line: &str) -> (String, bool) {
    let t = line.trim_end();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    let heading = (1..=6).contains(&hashes) && t.chars().nth(hashes) == Some(' ');
    let t = if heading { t.get(hashes + 1..).unwrap_or("") } else { t };
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("[[")
            && let Some((inner, tail)) = after.split_once("]]")
        {
            out.push_str(inner.rsplit('|').next().unwrap_or(inner).split('#').next().unwrap_or(inner));
            rest = tail;
            continue;
        }
        if rest.starts_with("**") || rest.starts_with("__") || rest.starts_with("==") || rest.starts_with("~~") {
            rest = rest.get(2..).unwrap_or("");
            continue;
        }
        if c == '`' {
            rest = rest.get(1..).unwrap_or("");
            continue;
        }
        if c == '['
            && let Some((text, tail)) = rest.get(1..).and_then(|r| r.split_once("]("))
            && let Some((_, after)) = tail.split_once(')')
        {
            out.push_str(text);
            rest = after;
            continue;
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or("");
    }
    (out, heading)
}

/// A note's text without its properties (the `---` block at its top).
fn body(text: &str) -> &str {
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        let after = rest.get(end + 4..).unwrap_or("");
        return after.strip_prefix('\n').unwrap_or(after);
    }
    text
}

/// Where the board's units land in the picture.
struct Frame {
    x0: f32,
    y0: f32,
    k: f32,
}

impl Frame {
    fn px(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.x0) * self.k, (y - self.y0) * self.k)
    }

    fn rect(&self, b: Bounds) -> Clip {
        let (l, t) = self.px(b.0 as f32, b.1 as f32);
        let (r, bt) = self.px(b.2 as f32, b.3 as f32);
        (l, t, r, bt)
    }
}

struct Painter<'a> {
    pix: Pixmap,
    frame: Frame,
    look: &'a Look,
    regular: Font,
    bold: Font,
    all: Clip,
}

/// The board drawn at `scale` pixels per unit (lowered so the picture stays within
/// [`crate::raster::MAX_PIXELS`]): the PNG file's bytes and its size.
pub fn export(board: &Canvas, look: &Look, src: &Sources, scale: f32) -> Result<(Vec<u8>, u32, u32), CmdError> {
    let (x0, y0, x1, y1) = board.bounds().unwrap_or((0, 0, 400, 300));
    let (w, h) = ((x1 - x0) as f32 + 2.0 * MARGIN, (y1 - y0) as f32 + 2.0 * MARGIN);
    let mut k = if scale.is_finite() { scale.clamp(0.05, MAX_SCALE) } else { 1.0 };
    let max_side = crate::raster::MAX_SIDE as f32;
    k = k.min(max_side / w).min(max_side / h).min((crate::raster::MAX_PIXELS as f32 / (w * h)).sqrt());
    let (pw, ph) = ((w * k).ceil().max(1.0) as u32, (h * k).ceil().max(1.0) as u32);
    let pix = Pixmap::new(pw, ph, look.background)
        .ok_or_else(|| CmdError::Failed("the canvas is too large to draw as a picture".into()))?;
    let font = |data| Font::new(data).ok_or_else(|| CmdError::Failed("the bundled font can't be read".into()));
    let mut p = Painter {
        pix,
        frame: Frame { x0: x0 as f32 - MARGIN, y0: y0 as f32 - MARGIN, k },
        look,
        regular: font(pyrite_render::fonts::SANS)?.with_arabic(pyrite_render::fonts::ARABIC),
        bold: font(pyrite_render::fonts::SANS_BOLD)?.with_arabic(pyrite_render::fonts::ARABIC_BOLD),
        all: (0.0, 0.0, pw as f32, ph as f32),
    };
    for c in board.nodes.iter().filter(|c| c.kind == "group") {
        p.card(c, src);
    }
    for e in &board.edges {
        p.arrow(board, e);
    }
    for c in board.nodes.iter().filter(|c| c.kind != "group") {
        p.card(c, src);
    }
    let bytes = p.pix.png().map_err(CmdError::Failed)?;
    Ok((bytes, pw, ph))
}

/// A side's middle point and the way it faces.
fn anchor(b: Bounds, side: &str) -> ((f32, f32), (f32, f32)) {
    let (l, t, r, bt) = (b.0 as f32, b.1 as f32, b.2 as f32, b.3 as f32);
    match side {
        "top" => (((l + r) / 2.0, t), (0.0, -1.0)),
        "bottom" => (((l + r) / 2.0, bt), (0.0, 1.0)),
        "left" => ((l, (t + bt) / 2.0), (-1.0, 0.0)),
        _ => ((r, (t + bt) / 2.0), (1.0, 0.0)),
    }
}

/// The side of `b` facing the point `to`.
fn facing(b: Bounds, to: (f32, f32)) -> &'static str {
    let (w, h) = ((b.2 - b.0) as f32, (b.3 - b.1) as f32);
    let (dx, dy) = (to.0 - (b.0 + b.2) as f32 / 2.0, to.1 - (b.1 + b.3) as f32 / 2.0);
    if dx.abs() * h > dy.abs() * w {
        if dx > 0.0 { "right" } else { "left" }
    } else if dy > 0.0 {
        "bottom"
    } else {
        "top"
    }
}

fn center(b: Bounds) -> (f32, f32) {
    ((b.0 + b.2) as f32 / 2.0, (b.1 + b.3) as f32 / 2.0)
}

impl Painter<'_> {
    fn arrow(&mut self, board: &Canvas, e: &Edge) {
        let (Some(a), Some(b)) = (board.card(&e.from_node), board.card(&e.to_node)) else { return };
        let (ra, rb) = (layout::rect(a), layout::rect(b));
        let sa = e.from_side.as_deref().unwrap_or_else(|| facing(ra, center(rb)));
        let sb = e.to_side.as_deref().unwrap_or_else(|| facing(rb, center(ra)));
        let ((pa, na), (pb, nb)) = (anchor(ra, sa), anchor(rb, sb));
        let reach = ((pb.0 - pa.0).hypot(pb.1 - pa.1) * 0.4).max(40.0);
        let pts = [pa, (pa.0 + na.0 * reach, pa.1 + na.1 * reach), (pb.0 + nb.0 * reach, pb.1 + nb.1 * reach), pb]
            .map(|(x, y)| self.frame.px(x, y));
        let color = self.look.arrow_color(e);
        let line: Vec<(f32, f32)> = (0..=48).map(|i| cubic(&pts, i as f32 / 48.0)).collect();
        let k = self.frame.k;
        self.pix.fill(&Path::stroke(&line, self.look.arrow_width * k), color, self.all);
        let head = |tip: (f32, f32), from: (f32, f32)| {
            let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
            let len = dx.hypot(dy).max(f32::EPSILON);
            let (ux, uy) = (dx / len, dy / len);
            let size = 10.0 * k;
            Path::polygon(&[
                tip,
                (tip.0 - ux * size - uy * size * 0.5, tip.1 - uy * size + ux * size * 0.5),
                (tip.0 - ux * size + uy * size * 0.5, tip.1 - uy * size - ux * size * 0.5),
            ])
        };
        let [p0, p1, p2, p3] = pts;
        if e.to_end.as_deref() != Some("none") {
            self.pix.fill(&head(p3, p2), color, self.all);
        }
        if e.from_end.as_deref() == Some("arrow") {
            self.pix.fill(&head(p0, p1), color, self.all);
        }
        if let Some(label) = e.label.as_deref().filter(|l| !l.is_empty()) {
            let (mx, my) = cubic(&pts, 0.5);
            let size = self.look.label_size * k;
            let w = self.regular.width(label, size);
            let bg = Path::rounded(
                mx - w / 2.0 - 4.0 * k,
                my - size * 0.7,
                mx + w / 2.0 + 4.0 * k,
                my + size * 0.7,
                3.0 * k,
            );
            self.pix.fill(&bg, self.look.background, self.all);
            self.regular.draw(&mut self.pix, label, mx - w / 2.0, my + size * 0.35, size, color, self.all);
        }
    }

    fn card(&mut self, c: &Card, src: &Sources) {
        let look = self.look;
        let k = self.frame.k;
        let paint = look.paint(c);
        let r = self.frame.rect(layout::rect(c));
        let radius = look.radius * k;
        let bw = look.border_width * k;
        self.pix.fill(&Path::rounded(r.0, r.1, r.2, r.3, radius), paint.border, self.all);
        let inner = (r.0 + bw, r.1 + bw, r.2 - bw, r.3 - bw);
        // The board shows through a group's fill: the background first.
        let hole = Path::rounded(inner.0, inner.1, inner.2, inner.3, (radius - bw).max(0.0));
        if c.kind == "group" {
            self.pix.fill(&hole, look.background, self.all);
        }
        self.pix.fill(&hole, paint.fill, self.all);
        let pad = look.padding * k;
        let text = (inner.0 + pad, inner.1 + pad, inner.2 - pad, inner.3 - pad);
        let clip = (inner.0, inner.1, inner.2, inner.3);
        let size = look.font_size * k;
        match c.kind.as_str() {
            "group" => {
                if let Some(bg) = c.background.as_deref().and_then(|f| (src.picture)(f)) {
                    self.background(&bg, inner, c.background_style.as_deref());
                }
                if let Some(label) = c.label.as_deref().filter(|l| !l.is_empty()) {
                    let gs = look.group_font_size * k;
                    self.regular.draw(&mut self.pix, label, r.0, r.1 - 6.0 * k, gs, paint.text, self.all);
                }
            }
            "file" => {
                let file = c.file.clone().unwrap_or_default();
                let name = file.rsplit('/').next().unwrap_or(&file);
                let name = name.strip_suffix(".md").unwrap_or(name);
                let top = text.1 + self.bold.ascent(size * 1.1);
                self.bold.draw(&mut self.pix, name, text.0, top, size * 1.1, paint.text, clip);
                let below = (text.0, top + size * 0.6, text.2, text.3);
                if let Some(pic) = (src.picture)(&file) {
                    let (iw, ih) = (pic.width() as f32, pic.height() as f32);
                    let fit = ((below.2 - below.0) / iw).min((below.3 - below.1) / ih).max(0.0);
                    let to = (below.0, below.1, below.0 + iw * fit, below.1 + ih * fit);
                    self.pix.picture(&pic, to, clip);
                } else if let Some(note) = (src.note)(&file, c.subpath.as_deref()) {
                    self.lines(body(&note), below, paint.text, clip);
                }
            }
            "link" => {
                let url = c.url.clone().unwrap_or_default();
                self.lines(&url, text, look.link, clip);
            }
            _ => {
                let t = c.text.clone().unwrap_or_default();
                self.lines(&t, text, paint.text, clip);
            }
        }
    }

    /// Markdown text in `area`, wrapped, headings in bold and larger, as much as fits.
    fn lines(&mut self, text: &str, area: Clip, color: Rgba, clip: Clip) {
        let size = self.look.font_size * self.frame.k;
        let mut y = area.1;
        let width = (area.2 - area.0).max(1.0);
        for (n, raw) in text.lines().enumerate() {
            if n >= MAX_LINES || y > area.3 {
                break;
            }
            let (line, heading) = plain(raw);
            let (font, s) = if heading { (&self.bold, size * 1.2) } else { (&self.regular, size) };
            for piece in font.wrap(&line, s, width) {
                y += s * 1.4;
                if y - s > area.3 {
                    break;
                }
                // A line going right to left from the right.
                let rtl = pyrite_model::line::direction(&piece) == Some(pyrite_model::line::Direction::Rtl);
                let x = if rtl { area.2 - font.width(&piece, s) } else { area.0 };
                font.draw(&mut self.pix, &piece, x, y - s * 0.3, s, color, clip);
            }
        }
    }

    /// A group's picture: covering it (`cover`), whole within it (`ratio`), or tiled.
    fn background(&mut self, pic: &image::RgbaImage, area: Clip, style: Option<&str>) {
        let (iw, ih) = (pic.width() as f32, pic.height() as f32);
        let (w, h) = (area.2 - area.0, area.3 - area.1);
        if iw < 1.0 || ih < 1.0 || w < 1.0 || h < 1.0 {
            return;
        }
        match style {
            Some("repeat") => {
                let (tw, th) = (iw * self.frame.k, ih * self.frame.k);
                let (cols, rows) = ((w / tw).ceil() as usize, (h / th).ceil() as usize);
                if cols.saturating_mul(rows) > 4096 {
                    return;
                }
                for row in 0..rows {
                    for col in 0..cols {
                        let (x, y) = (area.0 + col as f32 * tw, area.1 + row as f32 * th);
                        self.pix.picture(pic, (x, y, x + tw, y + th), area);
                    }
                }
            }
            Some("ratio") => {
                let fit = (w / iw).min(h / ih);
                let (dw, dh) = (iw * fit, ih * fit);
                let (x, y) = (area.0 + (w - dw) / 2.0, area.1 + (h - dh) / 2.0);
                self.pix.picture(pic, (x, y, x + dw, y + dh), area);
            }
            _ => {
                let fill = (w / iw).max(h / ih);
                let (dw, dh) = (iw * fill, ih * fill);
                let (x, y) = (area.0 + (w - dw) / 2.0, area.1 + (h - dh) / 2.0);
                self.pix.picture(pic, (x, y, x + dw, y + dh), area);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_reads_without_its_marks() {
        assert_eq!(
            plain("## A **bold** [[Note|alias]] and [site](https://x.org)"),
            ("A bold alias and site".into(), true)
        );
        assert_eq!(plain("#tag `code`"), ("#tag code".into(), false));
        assert_eq!(body("---\na: 1\n---\ntext"), "text");
    }

    #[test]
    fn a_board_becomes_a_picture() {
        let board = Canvas::parse(
            r##"{"nodes":[{"id":"g","type":"group","x":0,"y":0,"width":400,"height":200,"label":"Ideas"},
            {"id":"a","type":"text","x":20,"y":20,"width":150,"height":80,"text":"# Hello\nworld","color":"1"},
            {"id":"b","type":"file","x":220,"y":20,"width":150,"height":80,"file":"N.md","subpath":"#Two"}],
            "edges":[{"id":"e","fromNode":"a","toNode":"b","label":"goes"}]}"##,
        )
        .unwrap();
        let look = Look::of(&crate::appearance::Appearance::default());
        let asked = std::cell::RefCell::new(Vec::new());
        let note = |f: &str, part: Option<&str>| {
            asked.borrow_mut().push((f.to_string(), part.map(String::from)));
            Some("text of the note".to_string())
        };
        let src = Sources { picture: &|_| None, note: &note };
        let (png, w, h) = export(&board, &look, &src, 2.0).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!((w, h), ((400.0 + 2.0 * MARGIN) as u32 * 2, (200.0 + 2.0 * MARGIN) as u32 * 2));
        assert_eq!(asked.borrow().as_slice(), &[("N.md".to_string(), Some("#Two".to_string()))]);
        // A huge board is drawn smaller, within the limit.
        let wide =
            Canvas::parse(r#"{"nodes":[{"id":"x","type":"text","x":0,"y":0,"width":900000,"height":20}]}"#).unwrap();
        let (_, w, _) = export(&wide, &look, &src, 4.0).unwrap();
        assert!(w <= crate::raster::MAX_SIDE);
    }
}
