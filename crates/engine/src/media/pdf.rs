//! A PDF read for showing (`hayro`): its pages counted and measured, a page rasterized at a
//! scale, a page's text with where each letter is (to find words on it, and for agents).
//!
//! `hayro` is new and a PDF can be anything: each call into it runs behind `catch_unwind`, so a
//! file it can't handle shows an error instead of closing the window.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::hayro_syntax::Pdf;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
    InterpreterSettings, SoftMask, interpret_page,
};
use hayro::kurbo::{Affine, BezPath, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

/// Largest PDF read, in bytes.
pub const MAX_BYTES: usize = 256 * 1024 * 1024;
/// Most pixels of one rendered page (a 4K screen's, twice): beyond, the scale is lowered.
pub const MAX_PIXELS: f32 = 16_000_000.0;
/// Most letters kept of one page's text.
pub const MAX_CHARS: usize = 200_000;
/// A gap between two letters wider than this share of the letter's height is a space.
const SPACE_GAP: f64 = 0.25;
/// Most entries of an outline read, and how deep it goes.
pub const MAX_OUTLINE: usize = 5_000;
const MAX_DEPTH: usize = 32;
/// Most nodes of a names tree walked to find a named destination.
const MAX_NAME_NODES: usize = 10_000;
/// Units of an em in hayro's glyph space (`hayro_font::UNITS_PER_EM`, which it doesn't export).
const GLYPH_UNITS: f64 = 1000.0;
/// Two letters whose baselines are closer than this share of their height are on one line.
const SAME_LINE: f64 = 0.5;

/// Why a PDF can't be shown (a window translates these).
pub const NOT_A_PDF: &str = "This file isn't a PDF Pyrite can read.";
/// It needs a password.
pub const PROTECTED: &str = "This PDF is protected by a password.";
/// It needs another one.
pub const WRONG_PASSWORD: &str = "This password doesn't open this PDF.";
/// There is nothing to show.
pub const NO_PAGES: &str = "This PDF has no pages.";
/// The file is damaged, or beyond what the reader knows.
pub const UNREADABLE: &str = "This PDF couldn't be read.";

/// A PDF, read.
#[derive(Clone)]
pub struct PdfFile {
    pdf: Arc<Pdf>,
}

impl std::fmt::Debug for PdfFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfFile").field("pages", &self.pages()).finish()
    }
}

/// A page rasterized: premultiplied RGBA, row after row.
pub struct Raster {
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Four bytes a pixel.
    pub rgba: Vec<u8>,
}

/// A letter of a page's text and its box, in points from the page's top left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    /// The letter; several characters for a ligature.
    pub text: String,
    /// Left, top, right, bottom.
    pub rect: [f32; 4],
}

/// A page's text: its letters in reading order (spaces and line ends added between them).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    /// In reading order.
    pub letters: Vec<Letter>,
}

/// An entry of a PDF's outline (its bookmarks): a title, the page it leads to (from 0; `None`
/// when it leads elsewhere), how deep it is (0 at the top).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct OutlineEntry {
    /// What it says.
    pub title: String,
    /// The page it leads to.
    pub page: Option<usize>,
    /// How deep it is.
    pub depth: usize,
}

impl PageText {
    /// The page's text, to search or copy.
    pub fn text(&self) -> String {
        self.letters.iter().map(|l| l.text.as_str()).collect()
    }

    /// The boxes of each place `needle` is found (case aside), in points.
    pub fn find(&self, needle: &str) -> Vec<[f32; 4]> {
        let needle: Vec<char> = needle.to_lowercase().chars().collect();
        if needle.is_empty() {
            return Vec::new();
        }
        // One entry per char of the lower-cased text, with the letter it comes from.
        let mut chars: Vec<(char, usize)> = Vec::new();
        for (i, l) in self.letters.iter().enumerate() {
            for c in l.text.to_lowercase().chars() {
                chars.push((c, i));
            }
        }
        let mut out = Vec::new();
        let mut at = 0;
        while at + needle.len() <= chars.len() {
            let hit =
                chars.get(at..at + needle.len()).is_some_and(|w| w.iter().map(|(c, _)| *c).eq(needle.iter().copied()));
            if !hit {
                at += 1;
                continue;
            }
            let first = chars.get(at).map_or(0, |c| c.1);
            let last = chars.get(at + needle.len() - 1).map_or(first, |c| c.1);
            let rect = self
                .letters
                .get(first..=last)
                .unwrap_or_default()
                .iter()
                .filter(|l| l.rect[2] > l.rect[0])
                .fold(None, |acc: Option<[f32; 4]>, l| {
                    Some(match acc {
                        None => l.rect,
                        Some(a) => [a[0].min(l.rect[0]), a[1].min(l.rect[1]), a[2].max(l.rect[2]), a[3].max(l.rect[3])],
                    })
                });
            out.extend(rect);
            at += needle.len();
        }
        out
    }
}

fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| UNREADABLE.to_string())
}

impl PdfFile {
    /// Read a PDF without a password.
    pub fn read(bytes: Vec<u8>) -> Result<PdfFile, String> {
        PdfFile::read_with(bytes, "")
    }

    /// A PDF opened with a password ("" for none): [`PROTECTED`] when it needs one and gets
    /// none, [`WRONG_PASSWORD`] when the one given doesn't open it.
    pub fn read_with(bytes: Vec<u8>, password: &str) -> Result<PdfFile, String> {
        use hayro::hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError};
        let pdf = guarded(|| Pdf::new_with_password(bytes, password))?.map_err(|e| match e {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) if password.is_empty() => {
                PROTECTED.to_string()
            }
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => WRONG_PASSWORD.to_string(),
            LoadPdfError::Decryption(_) => UNREADABLE.to_string(),
            LoadPdfError::Invalid => NOT_A_PDF.to_string(),
        })?;
        if pdf.pages().is_empty() {
            return Err(NO_PAGES.into());
        }
        Ok(PdfFile { pdf: Arc::new(pdf) })
    }

    /// How many pages.
    pub fn pages(&self) -> usize {
        self.pdf.pages().len()
    }

    /// A page's size in points (1/72 inch), turned as it's shown; `None` past the last page.
    pub fn page_size(&self, page: usize) -> Option<(f32, f32)> {
        let p = self.pdf.pages().get(page)?;
        guarded(|| p.render_dimensions()).ok()
    }

    /// The page at `scale` pixels per point (lowered to keep within [`MAX_PIXELS`]), on white.
    pub fn render(&self, page: usize, scale: f32) -> Result<Raster, String> {
        let p = self.pdf.pages().get(page).ok_or("no such page")?;
        let (w, h) = guarded(|| p.render_dimensions())?;
        let area = (w * h).max(1.0);
        let max = (MAX_PIXELS / area).sqrt();
        let max = max.min(f32::from(u16::MAX) / w.max(h).max(1.0));
        let scale = scale.clamp(0.05, max.max(0.05));
        let pixmap = guarded(|| {
            let cache = RenderCache::new();
            let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
            hayro::render(p, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &settings)
        })?;
        Ok(Raster {
            width: u32::from(pixmap.width()),
            height: u32::from(pixmap.height()),
            rgba: pixmap.data_as_u8_slice().to_vec(),
        })
    }

    /// The PDF's outline (bookmarks), in order, each entry with its depth; empty when it has
    /// none. At most [`MAX_OUTLINE`] entries, 32 deep; a loop is walked once.
    pub fn outline(&self) -> Vec<OutlineEntry> {
        guarded(|| outline::read(&self.pdf)).unwrap_or_default()
    }

    /// A page's text, in reading order: its letters gathered into lines, top to bottom, each
    /// line left to right.
    pub fn text(&self, page: usize) -> Result<PageText, String> {
        let p = self.pdf.pages().get(page).ok_or("no such page")?;
        let glyphs = guarded(|| {
            let cache = InterpreterCache::new();
            let (w, h) = p.render_dimensions();
            let transform = Affine::new(p.initial_transform(true).as_coeffs());
            let mut ctx = Context::new(
                transform,
                Rect::new(0.0, 0.0, f64::from(w), f64::from(h)),
                &cache,
                p.xref(),
                InterpreterSettings::default(),
            );
            let mut device = Letters::default();
            interpret_page(p, &mut ctx, &mut device);
            device.glyphs
        })?;
        Ok(lines(glyphs))
    }
}

mod outline {
    use std::collections::{HashMap, HashSet};

    use hayro::hayro_interpret::hayro_syntax::Pdf;
    use hayro::hayro_interpret::hayro_syntax::object::{
        Array, Dict, MaybeRef, Object, ObjectIdentifier, String as PdfString,
    };

    use super::{MAX_DEPTH, MAX_NAME_NODES, MAX_OUTLINE, OutlineEntry};

    pub(super) fn read(pdf: &Pdf) -> Vec<OutlineEntry> {
        let xref = pdf.xref();
        let Some(root) = xref.get::<Dict<'_>>(xref.root_id()) else { return Vec::new() };
        let pages: HashMap<ObjectIdentifier, usize> =
            pdf.pages().iter().enumerate().filter_map(|(i, p)| Some((p.raw().obj_id()?, i))).collect();
        let Some(first) = root.get::<Dict<'_>>(b"Outlines").and_then(|o| o.get::<Dict<'_>>(b"First")) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        walk(&root, &pages, first, 0, &mut seen, &mut out);
        out
    }

    fn walk<'a>(
        root: &Dict<'a>,
        pages: &HashMap<ObjectIdentifier, usize>,
        first: Dict<'a>,
        depth: usize,
        seen: &mut HashSet<ObjectIdentifier>,
        out: &mut Vec<OutlineEntry>,
    ) {
        let mut item = Some(first);
        while let Some(node) = item {
            if out.len() >= MAX_OUTLINE || depth > MAX_DEPTH {
                return;
            }
            // An item reached twice is a loop: stop there.
            if let Some(id) = node.obj_id()
                && !seen.insert(id)
            {
                return;
            }
            let title = node.get::<PdfString<'_>>(b"Title").map(|t| text_string(t.as_bytes())).unwrap_or_default();
            let target = node
                .get::<Object<'_>>(b"Dest")
                .or_else(|| node.get::<Dict<'_>>(b"A").and_then(|a| a.get::<Object<'_>>(b"D")));
            let page = target.and_then(|t| destination_page(root, pages, t, 0));
            out.push(OutlineEntry { title: title.trim().to_string(), page, depth });
            if let Some(child) = node.get::<Dict<'_>>(b"First") {
                walk(root, pages, child, depth + 1, seen, out);
            }
            item = node.get::<Dict<'_>>(b"Next");
        }
    }

    /// The page a destination leads to: an array whose first item is the page, a dictionary
    /// with one under `D`, or a name looked up in the document's named destinations.
    fn destination_page<'a>(
        root: &Dict<'a>,
        pages: &HashMap<ObjectIdentifier, usize>,
        dest: Object<'a>,
        hops: u8,
    ) -> Option<usize> {
        if hops > 3 {
            return None;
        }
        match dest {
            Object::Array(a) => match a.raw_iter().next()? {
                MaybeRef::Ref(r) => pages.get(&r.into()).copied(),
                // A page number (a destination of another file, or a lax writer's).
                MaybeRef::NotRef(o) => o.into_number().map(|n| n.as_f64()).filter(|n| *n >= 0.0).map(|n| n as usize),
            },
            Object::Dict(d) => destination_page(root, pages, d.get::<Object<'_>>(b"D")?, hops + 1),
            Object::Name(n) => destination_page(root, pages, named(root, n.as_ref())?, hops + 1),
            Object::String(s) => destination_page(root, pages, named(root, s.as_bytes())?, hops + 1),
            _ => None,
        }
    }

    /// A named destination: in the catalog's `Dests` (PDF 1.1), else its `Names` › `Dests` tree.
    fn named<'a>(root: &Dict<'a>, name: &[u8]) -> Option<Object<'a>> {
        if let Some(found) = root.get::<Dict<'_>>(b"Dests").and_then(|d| d.get::<Object<'_>>(name)) {
            return Some(found);
        }
        let tree = root.get::<Dict<'_>>(b"Names")?.get::<Dict<'_>>(b"Dests")?;
        let mut stack = vec![tree];
        let mut walked = 0;
        while let Some(node) = stack.pop() {
            walked += 1;
            if walked > MAX_NAME_NODES {
                return None;
            }
            if let Some(names) = node.get::<Array<'_>>(b"Names") {
                let mut it = names.flex_iter();
                while let Some(key) = it.next::<PdfString<'_>>() {
                    let value = it.next::<Object<'_>>()?;
                    if key.as_bytes() == name {
                        return Some(value);
                    }
                }
            }
            if let Some(kids) = node.get::<Array<'_>>(b"Kids") {
                stack.extend(kids.iter::<Dict<'_>>());
            }
        }
        None
    }

    /// A PDF text string: UTF-16 (big or little endian) or UTF-8 after their marks, else
    /// PDFDocEncoding.
    pub(super) fn text_string(bytes: &[u8]) -> String {
        let utf16 = |rest: &[u8], big: bool| {
            let units = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) });
            char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect()
        };
        match bytes {
            [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
            [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
            [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
            _ => bytes.iter().map(|b| doc_char(*b)).collect(),
        }
    }

    /// PDFDocEncoding: Latin-1, but for 0x18–0x1F and 0x80–0xA0.
    fn doc_char(b: u8) -> char {
        const LOW: [char; 8] = ['˘', 'ˇ', 'ˆ', '˙', '˝', '˛', '˚', '˜'];
        const HIGH: [char; 33] = [
            '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚', '™', 'ﬁ', 'ﬂ',
            'Ł', 'Œ', 'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž', '\u{FFFD}', '€',
        ];
        match b {
            0x18..=0x1F => LOW.get(usize::from(b - 0x18)).copied().unwrap_or('\u{FFFD}'),
            0x80..=0xA0 => HIGH.get(usize::from(b - 0x80)).copied().unwrap_or('\u{FFFD}'),
            _ => char::from(b),
        }
    }
}

/// A glyph as drawn: its text, its baseline's start, its height and where it ends.
#[derive(Clone, Debug)]
struct Glyph {
    text: String,
    x: f64,
    y: f64,
    size: f64,
    end: f64,
}

/// A device that draws nothing, but keeps each glyph's text and place.
#[derive(Default)]
struct Letters {
    glyphs: Vec<Glyph>,
}

impl<'a> Device<'a> for Letters {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let origin = |g: &hayro::hayro_interpret::font::PositionedGlyph<'_>| {
            (props.transform * g.transform()) * hayro::kurbo::Point::new(0.0, 0.0)
        };
        let all = run.glyphs();
        for (i, g) in all.iter().enumerate() {
            if self.glyphs.len() >= MAX_CHARS {
                return;
            }
            let Some(text) = g.as_unicode() else { continue };
            let text = match text {
                hayro::hayro_interpret::hayro_cmap::BfString::Char(c) => c.to_string(),
                hayro::hayro_interpret::hayro_cmap::BfString::String(s) => s,
            };
            // Glyph space is an em of `GLYPH_UNITS` units: its height on the page is the size.
            let t = props.transform * g.transform();
            let at = origin(g);
            let top = t * hayro::kurbo::Point::new(0.0, GLYPH_UNITS);
            let size = (at - top).hypot().max(0.1);
            // A letter ends at its advance (in glyph units); else where the next one starts,
            // else half an em on.
            let advance = match &**g {
                hayro::hayro_interpret::font::Glyph::Outline(o) => o.advance_width(),
                hayro::hayro_interpret::font::Glyph::Type3(t3) => t3.advance_width(),
            };
            let end = match advance.filter(|a| a.is_finite() && *a > 0.0) {
                Some(a) => (t * hayro::kurbo::Point::new(f64::from(a), 0.0)).x,
                None => all.get(i + 1).map(origin).map_or(at.x + size * 0.5, |n| n.x),
            };
            self.glyphs.push(Glyph { text, x: at.x, y: at.y, size, end });
        }
    }
}

/// Glyphs gathered into lines and reading order, with spaces and line ends where there are gaps.
fn lines(mut glyphs: Vec<Glyph>) -> PageText {
    glyphs.retain(|g| g.x.is_finite() && g.y.is_finite() && g.size.is_finite());
    // Lines by baseline, in the order they come (a PDF usually draws them in reading order).
    let mut rows: Vec<Vec<Glyph>> = Vec::new();
    for g in glyphs {
        let row = rows
            .iter_mut()
            .rev()
            .take(8)
            .find(|r| r.first().is_some_and(|f| (f.y - g.y).abs() < SAME_LINE * f.size.max(g.size)));
        match row {
            Some(r) => r.push(g),
            None => rows.push(vec![g]),
        }
    }
    rows.sort_by(|a, b| {
        let ya = a.first().map_or(0.0, |g| g.y);
        let yb = b.first().map_or(0.0, |g| g.y);
        ya.total_cmp(&yb)
    });
    let mut letters: Vec<Letter> = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut last_end: Option<f64> = None;
        for g in row {
            let width = (g.end - g.x).max(g.size * 0.2);
            if let Some(end) = last_end
                && g.x - end > SPACE_GAP * g.size
                && !letters.last().is_some_and(|l| l.text == " ")
            {
                letters.push(Letter { text: " ".into(), rect: [0.0; 4] });
            }
            let rect = [g.x as f32, (g.y - g.size * 0.8) as f32, (g.x + width) as f32, (g.y + g.size * 0.2) as f32];
            last_end = Some(g.x + width);
            letters.push(Letter { text: g.text, rect });
        }
        letters.push(Letter { text: "\n".into(), rect: [0.0; 4] });
    }
    if letters.last().is_some_and(|l| l.text == "\n") {
        letters.pop();
    }
    PageText { letters }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exported(text: &str) -> PdfFile {
        let doc = pyrite_model::Document::from_text(text).unwrap();
        let (bytes, _) = crate::pdf::export(&doc, &crate::pdf::Options::default()).unwrap();
        PdfFile::read(bytes).unwrap()
    }

    #[test]
    fn a_pdf_is_counted_measured_drawn_and_read() {
        let pdf = exported("# Solaris\nThe ocean thinks. Été.\n\nSecond paragraph here.");
        assert_eq!(pdf.pages(), 1);
        let (w, h) = pdf.page_size(0).unwrap();
        assert!((w - 595.0).abs() < 2.0 && (h - 842.0).abs() < 2.0, "A4: {w}×{h}");
        assert!(pdf.page_size(1).is_none());
        let r = pdf.render(0, 0.5).unwrap();
        assert_eq!((r.width, r.height), ((w * 0.5) as u32, (h * 0.5) as u32));
        assert_eq!(r.rgba.len(), (r.width * r.height * 4) as usize);
        // Ink on white: some pixels are dark.
        assert!(r.rgba.chunks(4).any(|p| p.first().is_some_and(|c| *c < 100)));
        // A huge scale is lowered to stay within the budget.
        let big = pdf.render(0, 100.0).unwrap();
        assert!((big.width * big.height) as f32 <= MAX_PIXELS * 1.01);
        let text = pdf.text(0).unwrap();
        let all = text.text();
        assert!(all.contains("Solaris"), "{all:?}");
        assert!(all.contains("The ocean thinks. Été."), "{all:?}");
        assert!(all.find("Solaris") < all.find("Second"), "reading order: {all:?}");
        let hits = text.find("ocean");
        assert_eq!(hits.len(), 1);
        let [x0, y0, x1, y1] = *hits.first().unwrap();
        assert!(x1 > x0 && y1 > y0 && x0 > 0.0 && y1 < h, "{hits:?}");
        assert!(text.find("OCEAN").len() == 1, "case aside");
        assert!(text.find("absent").is_empty());
    }

    #[test]
    fn what_isnt_a_pdf_is_an_error() {
        assert!(PdfFile::read(b"not a pdf".to_vec()).is_err());
        assert!(PdfFile::read(Vec::new()).is_err());
        let mut cut = {
            let doc = pyrite_model::Document::from_text("x").unwrap();
            crate::pdf::export(&doc, &crate::pdf::Options::default()).unwrap().0
        };
        cut.truncate(cut.len() / 3);
        // Cut short: read or refused, never a crash.
        if let Ok(p) = PdfFile::read(cut) {
            let _ = p.render(0, 1.0);
            let _ = p.text(0);
        }
    }

    /// Two pages; an outline: "Intro" (page 1) holding "Été" (a named destination, page 2), then
    /// "Fin…" (PDFDocEncoding) leading nowhere.
    const OUTLINED: &[u8] = include_bytes!("testdata/outline.pdf");
    /// The same, encrypted (AES-128) with the password "sesame" (made with `pdftk`).
    const LOCKED: &[u8] = include_bytes!("testdata/locked.pdf");

    fn entry(title: &str, page: Option<usize>, depth: usize) -> OutlineEntry {
        OutlineEntry { title: title.into(), page, depth }
    }

    #[test]
    fn an_outline_is_read_with_its_pages_and_depths() {
        let pdf = PdfFile::read(OUTLINED.to_vec()).unwrap();
        let want = vec![entry("Intro", Some(0), 0), entry("Été", Some(1), 1), entry("Fin…", None, 0)];
        assert_eq!(pdf.outline(), want);
        // A loop (the last entry's next is the first) is walked once.
        let looped: Vec<u8> = OUTLINED
            .windows(11)
            .position(|w| w == b"/Prev 6 0 R")
            .map(|at| {
                let mut b = OUTLINED.to_vec();
                b.splice(at..at + 11, b"/Next 6 0 R".iter().copied());
                b
            })
            .unwrap();
        assert_eq!(PdfFile::read(looped).unwrap().outline(), want);
        // A PDF without one.
        let plain = exported("# Title");
        assert!(plain.outline().is_empty());
    }

    #[test]
    fn a_locked_pdf_opens_with_its_password() {
        assert_eq!(PdfFile::read(LOCKED.to_vec()).unwrap_err(), PROTECTED);
        assert_eq!(PdfFile::read_with(LOCKED.to_vec(), "wrong").unwrap_err(), WRONG_PASSWORD);
        let pdf = PdfFile::read_with(LOCKED.to_vec(), "sesame").unwrap();
        assert_eq!(pdf.pages(), 2);
        // Its strings are decrypted.
        assert_eq!(pdf.outline().first().map(|e| e.title.as_str()), Some("Intro"));
        // A password given to a PDF without one is ignored.
        assert_eq!(PdfFile::read_with(OUTLINED.to_vec(), "x").unwrap().pages(), 2);
    }

    #[test]
    fn text_strings_are_decoded() {
        assert_eq!(outline::text_string(b"Plain"), "Plain");
        assert_eq!(outline::text_string(&[0xFE, 0xFF, 0x00, 0x41, 0x26, 0x3A]), "A☺");
        assert_eq!(outline::text_string(&[0xFF, 0xFE, 0x41, 0x00]), "A");
        assert_eq!(outline::text_string(&[0xEF, 0xBB, 0xBF, 0xC3, 0xA9]), "é");
        assert_eq!(outline::text_string(&[0x8D, b'q', 0x8E, 0xE9, 0xA0, 0x93]), "“q”é€ﬁ");
    }

    #[test]
    fn an_embed_fragment_gives_the_page_and_height() {
        assert_eq!(super::super::pdf_fragment("page=3"), (Some(3), None));
        assert_eq!(super::super::pdf_fragment("page=2&height=400"), (Some(2), Some(400.0)));
        assert_eq!(super::super::pdf_fragment("page=0&height=-1"), (None, None));
        assert_eq!(super::super::pdf_fragment("Heading"), (None, None));
    }
}
