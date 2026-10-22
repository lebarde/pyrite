//! PDF export (`file.exportPdf`): a note laid out on pages, written from the PDF 1.7
//! specification (ISO 32000-1) by hand. The bundled Liberation fonts are embedded whole
//! (TrueType in a CID font, Identity-H, with a ToUnicode map, so text can be searched and
//! copied); the note is read as in Reading view (`pyrite_render::render_line`): headings, bold,
//! italic, code, strikethrough, highlights, links, lists, tasks, quotes, code blocks
//! (highlighted, in the theme's `--code-*` colours), callouts (their colour's bar, tint and
//! title), footnotes (numbered by first reference, gathered at the end), rules, and Mermaid
//! diagrams (vector paths, in the theme's `div.mermaid` colours, light scheme), and math
//! (`$…$` and `$$` blocks, drawn from the same layout as on screen,
//! `pyrite_render::math::layout`, in STIX Two Math, embedded as OpenType/CFF).
//! Pictures embedded alone on their line are drawn (decoded by [`load_pictures`], with their
//! transparency); page numbers on request.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use pyrite_model::{Block, BlockKind, Document, line};
use pyrite_render::math::{self, MathLayout};
use pyrite_render::{Display, Mode, code, footnote, render_code_line, render_line};
use ttf_parser::{Face, GlyphId};

use crate::CmdError;

/// Most pages written (a hostile note can't make an endless file).
pub const MAX_PAGES: usize = 2000;

const SANS: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf");
const SANS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Bold.ttf");
const SANS_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Italic.ttf");
const SANS_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-BoldItalic.ttf");
const MONO: &[u8] = include_bytes!("../../../assets/fonts/LiberationMono-Regular.ttf");
const MONO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/LiberationMono-Bold.ttf");

/// Page sizes in points.
pub const A4: (f32, f32) = (595.28, 841.89);
pub const LETTER: (f32, f32) = (612.0, 792.0);

/// The theme's colours the PDF uses, read from its light scheme (paper is white).
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// Code tokens by class (`code-keyword`…).
    pub code: Vec<(&'static str, Rgb)>,
    /// Callout types by class (`callout-note`…): their colour, and their lines' tint.
    pub callout: Vec<(&'static str, Rgb, Rgb)>,
    /// Mermaid diagrams' colours (`div.mermaid` and its shapes and lines).
    pub mermaid: pyrite_render::mermaid::Look,
}

/// The token classes of a highlighted code line.
const CODE_CLASSES: &[&str] = &[
    "code-keyword",
    "code-string",
    "code-comment",
    "code-number",
    "code-literal",
    "code-type",
    "code-function",
    "code-variable",
    "code-property",
];

/// A colour over white paper.
fn on_paper(c: pyrite_style::Rgba) -> Rgb {
    let a = f32::from(c.a) / 255.0;
    let mix = |v: u8| (f32::from(v) / 255.0) * a + (1.0 - a);
    (mix(c.r), mix(c.g), mix(c.b))
}

impl Palette {
    /// The colours of `a`'s theme, in its light scheme.
    pub fn of(a: &crate::appearance::Appearance) -> Palette {
        let mut light = a.clone();
        light.scheme = pyrite_style::Scheme::Light;
        light.rebuild();
        let color = |path: &str| light.inspect(path).ok().map(|st| on_paper(st.color));
        let code = CODE_CLASSES
            .iter()
            .filter_map(|c| color(&format!("editor > pre > span.{c}")).map(|rgb| (*c, rgb)))
            .collect();
        let callout = pyrite_render::callout::CLASSES
            .iter()
            .filter(|c| !matches!(**c, "callout" | "callout-title"))
            .filter_map(|c| {
                let title = light.inspect(&format!("editor > blockquote.callout.callout-title.{c}")).ok()?;
                let body = light.inspect(&format!("editor > blockquote.callout.{c}")).ok()?;
                Some((*c, on_paper(title.color), on_paper(body.background)))
            })
            .collect();
        let mermaid = crate::mermaid::look(light.theme());
        Palette { code, callout, mermaid }
    }

    fn code(&self, class: &str) -> Option<Rgb> {
        self.code.iter().find(|(c, _)| *c == class).map(|(_, rgb)| *rgb)
    }

    fn callout(&self, class: &str) -> Option<(Rgb, Rgb)> {
        self.callout.iter().find(|(c, _, _)| *c == class).map(|(_, a, b)| (*a, *b))
    }
}

impl Default for Palette {
    /// The built-in theme's.
    fn default() -> Self {
        Palette::of(&crate::appearance::Appearance::default())
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Width and height, in points.
    pub page: (f32, f32),
    /// A title printed first (the note's name), if any.
    pub title: Option<String>,
    /// The body text size, in points.
    pub font_size: f32,
    /// The theme's colours.
    pub palette: Palette,
    /// The pictures embeds name, by their target as written ([`load_pictures`]).
    pub pictures: std::collections::HashMap<String, Picture>,
    /// "n / N" at the foot of each page.
    pub page_numbers: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            page: A4,
            title: None,
            font_size: 11.0,
            palette: Palette::default(),
            pictures: std::collections::HashMap::new(),
            page_numbers: false,
        }
    }
}

/// A decoded picture: 8-bit RGB pixels, row after row, and its alpha if it has any; the
/// width its embed asks for (`![[a.png|300]]`), in pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
}

/// Most pictures drawn in one PDF.
pub const MAX_PICTURES: usize = 64;
/// Longest side a picture keeps (larger ones are scaled down), in pixels.
pub const MAX_PICTURE_SIDE: u32 = 2000;

/// The embed alone on a line (`![[a.png|300]]`, `![alt](a.png)`): its target as written,
/// and the width asked for.
fn picture_embed(line: &str) -> Option<(String, Option<f32>)> {
    let t = line.trim();
    let inner = if let Some(rest) = t.strip_prefix("![[") {
        rest.strip_suffix("]]")?
    } else {
        let rest = t.strip_prefix("![")?;
        let (_, url) = rest.split_once("](")?;
        url.strip_suffix(')')?
    };
    if inner.is_empty() || inner.contains("]]") || inner.contains("![") {
        return None;
    }
    let (_, _, size) = crate::attachments::split_target(inner);
    Some((inner.to_string(), size))
}

/// The pictures the note embeds alone on a line, decoded (those that can't be read or
/// decoded are left out: their embed prints as text).
pub fn load_pictures(s: &crate::Session, doc: &Document) -> std::collections::HashMap<String, Picture> {
    let mut out = std::collections::HashMap::new();
    for b in &doc.blocks {
        if out.len() >= MAX_PICTURES {
            break;
        }
        let Some((target, _)) = picture_embed(&b.text) else { continue };
        if out.contains_key(&target) {
            continue;
        }
        let Some(crate::attachments::Embedded::Image(path)) = crate::attachments::resolve(s, &target) else { continue };
        let Ok(bytes) = crate::attachments::read(s, &path) else { continue };
        let Ok(img) = image::load_from_memory(&bytes) else { continue };
        let img = if img.width().max(img.height()) > MAX_PICTURE_SIDE {
            img.thumbnail(MAX_PICTURE_SIDE, MAX_PICTURE_SIDE)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        let raw = rgba.into_raw();
        let mut rgb = Vec::with_capacity(raw.len() / 4 * 3);
        let mut alpha = Vec::with_capacity(raw.len() / 4);
        for &[r, g, b, a] in raw.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[r, g, b]);
            alpha.push(a);
        }
        let alpha = alpha.iter().any(|a| *a < 255).then_some(alpha);
        out.insert(target, Picture { width, height, rgb, alpha });
    }
    out
}

/// A colour: red, green, blue from 0 to 1.
pub type Rgb = (f32, f32, f32);
const TEXT: Rgb = (0.12, 0.12, 0.11);
const MUTED: Rgb = (0.40, 0.39, 0.37);
const LINK: Rgb = (0.18, 0.44, 0.37);
const CODE_BG: Rgb = (0.94, 0.94, 0.92);
const MARK_BG: Rgb = (1.0, 0.90, 0.55);
const RULE: Rgb = (0.80, 0.80, 0.78);
const ERROR: Rgb = (0.70, 0.22, 0.18);
/// Math is set a little larger than the text around it (as on screen).
const MATH_INLINE: f32 = 1.1;
const MATH_DISPLAY: f32 = 1.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum FontKey {
    Sans,
    SansBold,
    SansItalic,
    SansBoldItalic,
    Mono,
    MonoBold,
    Math,
}

impl FontKey {
    fn of(bold: bool, italic: bool, mono: bool) -> FontKey {
        match (mono, bold, italic) {
            (true, true, _) => FontKey::MonoBold,
            (true, false, _) => FontKey::Mono,
            (false, true, true) => FontKey::SansBoldItalic,
            (false, true, false) => FontKey::SansBold,
            (false, false, true) => FontKey::SansItalic,
            (false, false, false) => FontKey::Sans,
        }
    }
    fn data(self) -> &'static [u8] {
        match self {
            FontKey::Sans => SANS,
            FontKey::SansBold => SANS_BOLD,
            FontKey::SansItalic => SANS_ITALIC,
            FontKey::SansBoldItalic => SANS_BOLD_ITALIC,
            FontKey::Mono => MONO,
            FontKey::MonoBold => MONO_BOLD,
            FontKey::Math => math::FONT,
        }
    }
    fn base_name(self) -> &'static str {
        match self {
            FontKey::Sans => "LiberationSans",
            FontKey::SansBold => "LiberationSans-Bold",
            FontKey::SansItalic => "LiberationSans-Italic",
            FontKey::SansBoldItalic => "LiberationSans-BoldItalic",
            FontKey::Mono => "LiberationMono",
            FontKey::MonoBold => "LiberationMono-Bold",
            FontKey::Math => "STIXTwoMath-Regular",
        }
    }
    fn resource(self) -> usize {
        self as usize
    }
}

/// A font in use: its parsed face and the glyphs the document used (for the widths and the
/// ToUnicode map).
struct Font {
    face: Face<'static>,
    used: BTreeMap<u16, char>,
}

struct Fonts {
    fonts: BTreeMap<FontKey, Font>,
}

impl Fonts {
    fn new() -> Fonts {
        Fonts { fonts: BTreeMap::new() }
    }

    fn get(&mut self, k: FontKey) -> Option<&mut Font> {
        if let std::collections::btree_map::Entry::Vacant(e) = self.fonts.entry(k) {
            let face = Face::parse(k.data(), 0).ok()?;
            e.insert(Font { face, used: BTreeMap::new() });
        }
        self.fonts.get_mut(&k)
    }

    /// The glyph for `c` (with a stand-in for what the font lacks) and its advance in points.
    fn glyph(&mut self, k: FontKey, c: char, size: f32) -> (u16, f32) {
        let Some(f) = self.get(k) else { return (0, 0.0) };
        let gid = f.face.glyph_index(c).or_else(|| f.face.glyph_index('?')).unwrap_or(GlyphId(0));
        let em = f32::from(f.face.units_per_em().max(1));
        let adv = f32::from(f.face.glyph_hor_advance(gid).unwrap_or(0)) * size / em;
        (gid.0, adv)
    }

    fn width(&mut self, k: FontKey, text: &str, size: f32) -> f32 {
        text.chars().map(|c| self.glyph(k, c, size).1).sum()
    }

    /// The hex string of `text`'s glyphs, recording them as used.
    fn encode(&mut self, k: FontKey, text: &str) -> String {
        let mut out = String::with_capacity(text.len() * 4);
        for c in text.chars() {
            let (gid, _) = self.glyph(k, c, 1.0);
            if let Some(f) = self.fonts.get_mut(&k) {
                f.used.entry(gid).or_insert(c);
            }
            let _ = write!(out, "{gid:04X}");
        }
        out
    }
}

/// A piece of text with one look.
#[derive(Clone, Debug)]
struct Span {
    text: String,
    font: FontKey,
    color: Rgb,
    strike: bool,
    mark: bool,
    /// Raised and smaller (a footnote's number).
    rise: bool,
    /// Inline math: drawn from its layout (the span's text is its linear form).
    math: Option<std::sync::Arc<MathLayout>>,
}

/// How a block is laid out.
#[derive(Clone, Debug)]
struct Para {
    spans: Vec<Span>,
    size: f32,
    /// Left indent, in points.
    indent: f32,
    space_before: f32,
    space_after: f32,
    /// A bar on the left (quotes; a callout's in its colour).
    bar: Option<Rgb>,
    /// A background behind each line (code blocks).
    background: Option<Rgb>,
    /// A horizontal rule instead of text.
    rule: bool,
    /// A Mermaid diagram instead of text.
    figure: Option<pyrite_render::mermaid::Geometry>,
    /// A `$$` block's formula instead of text, centred.
    math: Option<MathLayout>,
    /// A picture instead of text: its target, and the width asked for (pixels).
    picture: Option<(String, Option<f32>)>,
}

/// Characters a font may lack, as text it has.
fn stand_in(c: char) -> Option<&'static str> {
    match c {
        '☐' => Some("[ ] "),
        '☑' => Some("[x] "),
        _ => None,
    }
}

/// How a block is read: a plain line, a callout's (type, first line), a highlighted code
/// line, a footnote gathered at the end.
#[derive(Clone, Copy, Debug)]
enum Role {
    Line,
    Callout(pyrite_render::callout::CalloutType, bool),
    Code(code::CodeLine),
    Footnote,
}

/// A block as a paragraph.
fn para_of(block: &Block, base: f32, role: Role, notes: &footnote::Footnotes, palette: &Palette) -> Option<Para> {
    let text = block.text.as_str();
    let trimmed = text.trim();
    let mut p = Para {
        spans: Vec::new(),
        size: base,
        indent: 0.0,
        space_before: 0.0,
        space_after: base * 0.45,
        bar: None,
        background: None,
        rule: false,
        figure: None,
        math: None,
        picture: None,
    };
    if block.kind == BlockKind::Normal && matches!(trimmed, "---" | "***" | "___") {
        p.rule = true;
        p.space_before = base * 0.4;
        p.space_after = base * 0.8;
        return Some(p);
    }
    let mut rl = match role {
        Role::Callout(kind, title) => pyrite_render::render_callout_line(block, kind, title, Mode::Reading, false),
        Role::Code(c) => render_code_line(block, c),
        Role::Footnote => footnote::render_footnote(block, notes),
        Role::Line => render_line(block, Mode::Reading, false),
    };
    footnote::renumber(&mut rl, text, notes);
    let heading = block.kind.heading_level();
    let (mut bold_line, mut mono_line, mut color_line) = (false, false, TEXT);
    if let Some(level) = heading {
        p.size =
            base * [2.0, 1.6, 1.35, 1.18, 1.05, 1.0].get(usize::from(level).saturating_sub(1)).copied().unwrap_or(1.0);
        p.space_before = p.size * 0.7;
        p.space_after = p.size * 0.35;
        bold_line = true;
    }
    match rl.elem.tag {
        "blockquote" => {
            p.bar = Some(RULE);
            p.indent = 14.0;
            color_line = MUTED;
            // A callout: its colour's bar and tint, its title bold in its colour.
            let title = rl.elem.classes.contains(&"callout-title");
            bold_line = title;
            if let Some((c, tint)) = rl.elem.classes.iter().find_map(|c| palette.callout(c)) {
                p.bar = Some(c);
                p.background = Some(tint);
                p.space_after = 0.0;
                color_line = if title { c } else { TEXT };
            }
        }
        "pre" => {
            if rl.elem.classes.contains(&"fence") {
                return None;
            }
            mono_line = true;
            p.size = base * 0.88;
            p.background = Some(CODE_BG);
            p.indent = 6.0;
            p.space_after = 0.0;
        }
        "li" => {
            let info = line::classify(text);
            let depth = text
                .get(..info.indent)
                .map_or(0, |s| s.chars().map(|c| if c == '\t' { 2 } else { 1 }).sum::<usize>() / 2);
            p.indent = 14.0 * (depth.min(8) as f32 + 1.0);
            p.space_after = base * 0.2;
            if rl.elem.classes.contains(&"done") {
                color_line = MUTED;
            }
        }
        _ => {}
    }
    for r in &rl.runs {
        // The icons the screen draws in code (a callout's, its chevron, a footnote's way back).
        let icon = ["callout-icon", "callout-fold", "footnote-backref"];
        if r.nodes.iter().any(|n| n.classes.first().is_some_and(|c| icon.contains(c))) {
            continue;
        }
        let piece = match r.display {
            Display::Hidden => continue,
            Display::Text => text.get(r.range.clone()).unwrap_or("").to_string(),
            Display::Replace(s) => {
                s.chars().map(|c| stand_in(c).map_or_else(|| c.to_string(), str::to_string)).collect()
            }
            Display::Math => {
                let tex = text.get(r.range.clone()).unwrap_or("");
                let layout = math::layout(tex, math::display_inline(text, &r.range));
                p.spans.push(Span {
                    text: math::linear(tex),
                    font: FontKey::Math,
                    color: color_line,
                    strike: false,
                    mark: false,
                    rise: false,
                    math: Some(std::sync::Arc::new(layout)),
                });
                continue;
            }
        };
        if piece.is_empty() {
            continue;
        }
        let (mut bold, mut italic, mut mono, mut color, mut strike, mut mark, mut rise) =
            (bold_line, false, mono_line, color_line, false, false, false);
        for n in &r.nodes {
            match n.tag {
                "strong" => bold = true,
                "em" => italic = true,
                "code" => mono = true,
                "del" => strike = true,
                "mark" => mark = true,
                "a" => color = LINK,
                "span" if n.classes.contains(&"tag") => color = LINK,
                "span" if n.classes.contains(&"comment") => continue,
                "span" if n.classes.contains(&"footnote") => {
                    color = LINK;
                    rise = rl.elem.classes != ["footnote-def"];
                }
                "span" => {
                    if let Some(c) = n.classes.first().and_then(|c| palette.code(c)) {
                        color = c;
                    }
                    italic |= n.classes.contains(&"code-comment");
                }
                _ => {}
            }
        }
        // Liberation Mono has no italic: a code comment stays upright there.
        let italic = italic && !mono;
        p.spans.push(Span {
            text: piece,
            font: FontKey::of(bold, italic, mono),
            color,
            strike,
            mark,
            rise,
            math: None,
        });
    }
    if p.spans.iter().all(|s| s.text.trim().is_empty()) && p.background.is_none() {
        // An empty line: a little space.
        p.spans.clear();
        p.space_after = base * 0.5;
    }
    Some(p)
}

/// A span's text size (a raised footnote number is smaller).
fn span_size(p: &Para, s: &Span) -> f32 {
    if s.rise { p.size * 0.7 } else { p.size }
}

/// One placed line of a paragraph: its pieces (x from the indent, span) and height.
struct PlacedLine {
    pieces: Vec<(f32, Span, f32)>,
}

/// Break a paragraph into lines no wider than `width` (words stay whole unless longer).
fn break_lines(fonts: &mut Fonts, p: &Para, width: f32) -> Vec<PlacedLine> {
    let mut lines: Vec<PlacedLine> = Vec::new();
    let mut cur: Vec<(f32, Span, f32)> = Vec::new();
    let mut x = 0.0f32;
    for span in &p.spans {
        let size = span_size(p, span);
        if let Some(m) = &span.math {
            // A formula is one word.
            let w = m.width * size * MATH_INLINE;
            if x + w > width && x > 0.0 {
                lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                x = 0.0;
            }
            cur.push((x, span.clone(), w));
            x += w;
            continue;
        }
        // Words with the spaces that follow them.
        let mut word = String::new();
        let mut words: Vec<String> = Vec::new();
        for c in span.text.chars() {
            word.push(c);
            if c == ' ' {
                words.push(std::mem::take(&mut word));
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
        for w in words {
            let ww = fonts.width(span.font, &w, size);
            let visible = fonts.width(span.font, w.trim_end(), size);
            if x + visible > width && x > 0.0 {
                lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                x = 0.0;
                if w.trim().is_empty() {
                    continue;
                }
            }
            if visible > width {
                // A word longer than the line: cut it by characters.
                let mut piece = String::new();
                let mut pw = 0.0;
                for c in w.chars() {
                    let cw = fonts.glyph(span.font, c, size).1;
                    if x + pw + cw > width && !piece.is_empty() {
                        cur.push((x, Span { text: std::mem::take(&mut piece), ..span.clone() }, pw));
                        lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                        x = 0.0;
                        pw = 0.0;
                    }
                    piece.push(c);
                    pw += cw;
                }
                cur.push((x, Span { text: piece, ..span.clone() }, pw));
                x += pw;
                continue;
            }
            cur.push((x, Span { text: w, ..span.clone() }, ww));
            x += ww;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(PlacedLine { pieces: cur });
    }
    lines
}

fn color_op(c: Rgb, stroke: bool) -> String {
    format!("{:.3} {:.3} {:.3} {}", c.0, c.1, c.2, if stroke { "RG" } else { "rg" })
}

fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

/// A PDF text string: UTF-16BE with its byte order mark, in hex.
fn pdf_text(s: &str) -> String {
    let mut out = String::from("<FEFF");
    for u in s.encode_utf16() {
        let _ = write!(out, "{u:04X}");
    }
    out.push('>');
    out
}

/// The note's Mermaid diagrams that can be drawn: their blocks and their geometry (in
/// points, measured with the bundled fonts).
fn figures(doc: &Document, base: f32) -> Vec<(std::ops::Range<usize>, pyrite_render::mermaid::Geometry)> {
    use pyrite_render::mermaid;
    let fonts = std::cell::RefCell::new(Fonts::new());
    let size = base * 0.9;
    let measure = |t: &str| fonts.borrow_mut().width(FontKey::Sans, t, size);
    let m = mermaid::Metrics { font_size: size, line_height: 1.35, measure: &measure };
    mermaid::fences(doc)
        .into_iter()
        .take(crate::mermaid::MAX_DIAGRAMS)
        .filter_map(|f| mermaid::render(&f.source(doc), &m).ok().map(|g| (f.blocks, g)))
        .collect()
}

/// A colour of the theme on white paper (PDF colours here have no transparency).
fn paper(c: [u8; 4]) -> Rgb {
    let a = f32::from(c[3]) / 255.0;
    let mix = |v: u8| f32::from(v) / 255.0 * a + (1.0 - a);
    (mix(c[0]), mix(c[1]), mix(c[2]))
}

fn path_ops(points: &[pyrite_render::mermaid::Point], x0: f32, y0: f32, scale: f32) -> String {
    let mut out = String::new();
    for (i, p) in points.iter().enumerate() {
        let (x, y) = (x0 + p.x * scale, y0 - p.y * scale);
        if x.is_finite() && y.is_finite() {
            let _ = write!(out, "{x:.2} {y:.2} {} ", if i == 0 { "m" } else { "l" });
        }
    }
    out
}

/// Draw a diagram with its top left at (`x0`, `y0`), scaled.
fn draw_figure(
    page: &mut String,
    fonts: &mut Fonts,
    g: &pyrite_render::mermaid::Geometry,
    look: &pyrite_render::mermaid::Look,
    x0: f32,
    y0: f32,
    scale: f32,
) {
    use pyrite_render::mermaid::{Anchor, Item};
    for it in &g.items {
        match it {
            Item::Shape(s) => {
                let p = look.paint(s.role);
                let path = path_ops(&s.polygon(), x0, y0, scale);
                let (fill, stroke) = (p.fill[3] > 0, p.stroke[3] > 0 && p.stroke_width > 0.0);
                let op = match (fill, stroke) {
                    (true, true) => "h B",
                    (true, false) => "h f",
                    (false, true) => "h S",
                    (false, false) => continue,
                };
                let _ = writeln!(
                    page,
                    "{} {} {:.2} w {path}{op}",
                    color_op(paper(p.fill), false),
                    color_op(paper(p.stroke), true),
                    p.stroke_width * scale
                );
                for d in s.details() {
                    let _ = writeln!(page, "{}S", path_ops(&d, x0, y0, scale));
                }
            }
            Item::Line(l) => {
                let p = look.paint(l.role);
                let dash = if l.dashed { format!("[{0:.2} {0:.2}] 0 d ", 3.0 * scale) } else { String::new() };
                let _ = writeln!(
                    page,
                    "{} {:.2} w 1 j {dash}{}S [] 0 d",
                    color_op(paper(p.stroke), true),
                    p.stroke_width * scale,
                    path_ops(&l.points, x0, y0, scale)
                );
            }
            Item::Head(h) => {
                let p = look.paint(h.role);
                let _ =
                    writeln!(page, "{} {}h f", color_op(paper(p.stroke), false), path_ops(&h.points, x0, y0, scale));
            }
            Item::Text(t) => {
                let p = look.paint(t.role);
                let size = g.font_size * t.size * scale;
                let step = g.font_size * g.line_height * t.size * scale;
                let font = if t.bold { FontKey::SansBold } else { FontKey::Sans };
                let cy = y0 - t.at.y * scale;
                let first = cy + step * (t.lines.len().saturating_sub(1) as f32) / 2.0;
                for (i, line) in t.lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let w = fonts.width(font, line, size);
                    let x = x0 + t.at.x * scale - if t.anchor == Anchor::Middle { w / 2.0 } else { 0.0 };
                    let baseline = first - step * i as f32 - size * 0.35;
                    let hex = fonts.encode(font, line);
                    let _ = writeln!(
                        page,
                        "BT /F{} {size:.2} Tf {} {x:.2} {baseline:.2} Td <{hex}> Tj ET",
                        font.resource(),
                        color_op(paper(p.text), false)
                    );
                }
            }
        }
    }
}

/// Draw a formula whose baseline starts at `(x, baseline)` (PDF coordinates, y up), its em
/// `size` points.
fn draw_math(page: &mut String, fonts: &mut Fonts, m: &MathLayout, x: f32, baseline: f32, size: f32, color: Rgb) {
    let px = |v: f32| x + v * size;
    let py = |v: f32| baseline - v * size;
    for item in &m.items {
        match item {
            math::Item::Glyph { x: gx, y: gy, size: gs, text, error } => {
                let hex = fonts.encode(FontKey::Math, text);
                let c = if *error { ERROR } else { color };
                let _ = writeln!(
                    page,
                    "BT /F{} {:.2} Tf {} 0 Ts {:.2} {:.2} Td <{hex}> Tj ET",
                    FontKey::Math.resource(),
                    gs * size,
                    color_op(c, false),
                    px(*gx),
                    py(*gy)
                );
            }
            math::Item::Rule { x: rx, y: ry, w, h } => {
                let _ = writeln!(
                    page,
                    "{} {:.2} {:.2} {:.2} {:.2} re f",
                    color_op(color, false),
                    px(*rx),
                    py(ry + h),
                    w * size,
                    (h * size).max(0.3)
                );
            }
            math::Item::Path { points, width } => {
                let mut ops = format!("{} {:.2} w 1 J 1 j", color_op(color, true), (width * size).max(0.3));
                for (k, (a, b)) in points.iter().enumerate() {
                    let _ = write!(ops, " {:.2} {:.2} {}", px(*a), py(*b), if k == 0 { "m" } else { "l" });
                }
                let _ = writeln!(page, "{ops} S");
            }
        }
    }
}

/// The note as a PDF file, and its number of pages.
pub fn export(doc: &Document, opts: &Options) -> Result<(Vec<u8>, usize), CmdError> {
    let (pw, ph) = opts.page;
    if !(pw.is_finite() && ph.is_finite() && (100.0..=5000.0).contains(&pw) && (100.0..=5000.0).contains(&ph)) {
        return Err(CmdError::Params("the page size is 100 to 5000 points a side".into()));
    }
    let base = opts.font_size.clamp(6.0, 24.0);
    let margin = 56.0f32;
    let width = pw - 2.0 * margin;
    let mut fonts = Fonts::new();
    let mut paras: Vec<Para> = Vec::new();
    if let Some(t) = opts.title.as_ref().filter(|t| !t.trim().is_empty()) {
        // The title, unless the note starts with a title of its own.
        let first = doc.blocks.iter().find(|b| !b.text.trim().is_empty());
        let same = first.is_some_and(|b| b.kind.heading_level() == Some(1));
        if !same {
            paras.push(Para {
                spans: vec![Span {
                    text: t.clone(),
                    font: FontKey::SansBold,
                    color: TEXT,
                    strike: false,
                    mark: false,
                    rise: false,
                    math: None,
                }],
                size: base * 2.2,
                indent: 0.0,
                space_before: 0.0,
                space_after: base * 1.2,
                bar: None,
                background: None,
                rule: false,
                figure: None,
                math: None,
                picture: None,
            });
        }
    }
    let mut role_of: Vec<Role> = code::lines(doc).into_iter().map(|c| c.map_or(Role::Line, Role::Code)).collect();
    for c in pyrite_render::callout::callouts(doc) {
        for b in c.blocks.clone() {
            if let Some(slot) = role_of.get_mut(b) {
                *slot = Role::Callout(c.kind, b == c.blocks.start);
            }
        }
    }
    // Footnotes as in Reading view: numbered, their definitions gathered at the end.
    // Mermaid diagrams that can be drawn take their code block's place.
    let notes = footnote::footnotes(doc);
    let pal = &opts.palette;
    let role = |i: usize| role_of.get(i).copied().unwrap_or(Role::Line);
    let figures = figures(doc, base);
    // `$$` blocks: the first line is the formula, the others are part of it.
    let mut math_of: Vec<Option<Option<String>>> = vec![None; doc.blocks.len()];
    for mb in math::blocks(doc) {
        for b in mb.blocks.clone() {
            if let Some(slot) = math_of.get_mut(b) {
                *slot = Some((b == mb.blocks.start).then(|| mb.tex.clone()));
            }
        }
    }
    for (i, b) in doc.blocks.iter().enumerate().filter(|(i, _)| !notes.is_def(*i)) {
        if let Some((target, size)) = picture_embed(&b.text).filter(|(t, _)| opts.pictures.contains_key(t)) {
            paras.push(Para {
                spans: Vec::new(),
                size: base,
                indent: 0.0,
                space_before: base * 0.4,
                space_after: base * 0.8,
                bar: None,
                background: None,
                rule: false,
                figure: None,
                math: None,
                picture: Some((target, size)),
            });
            continue;
        }
        match math_of.get(i).cloned().flatten() {
            Some(Some(tex)) => {
                paras.push(Para {
                    spans: Vec::new(),
                    size: base,
                    indent: 0.0,
                    space_before: base * 0.4,
                    space_after: base * 0.8,
                    bar: None,
                    background: None,
                    rule: false,
                    figure: None,
                    math: Some(math::layout(&tex, true)),
                    picture: None,
                });
                continue;
            }
            Some(None) => continue,
            None => {}
        }
        match figures.iter().find(|(blocks, _)| blocks.contains(&i)) {
            Some((blocks, g)) if blocks.start == i => paras.push(Para {
                spans: Vec::new(),
                size: base,
                indent: 0.0,
                space_before: base * 0.4,
                space_after: base * 0.8,
                bar: None,
                background: None,
                rule: false,
                figure: Some(g.clone()),
                math: None,
                picture: None,
            }),
            Some(_) => {}
            None => paras.extend(para_of(b, base, role(i), &notes, pal)),
        }
    }
    if !notes.notes.is_empty() {
        paras.push(Para {
            spans: Vec::new(),
            size: base,
            indent: 0.0,
            space_before: base * 1.2,
            space_after: base * 0.6,
            bar: None,
            background: None,
            rule: true,
            figure: None,
            math: None,
            picture: None,
        });
        let gathered = notes.notes.iter().filter_map(|n| doc.block(n.def));
        paras.extend(gathered.filter_map(|b| para_of(b, base * 0.9, Role::Footnote, &notes, pal)));
    }

    // Lay out on pages: each page's content stream.
    let mut pages: Vec<String> = Vec::new();
    let mut page = String::new();
    let top = ph - margin;
    let mut y = top;
    let mut after_block = false;
    let mut used_pictures: Vec<String> = Vec::new();
    for p in &paras {
        // Room after a code block.
        if after_block && p.background.is_none() {
            y -= base * 0.6;
        }
        after_block = p.background.is_some();
        let line_h = p.size * 1.42;
        if p.rule {
            if y - p.space_before - 2.0 < margin {
                pages.push(std::mem::take(&mut page));
                y = top;
            }
            y -= p.space_before;
            let _ = writeln!(page, "{} 0.8 w {margin:.2} {y:.2} m {:.2} {y:.2} l S", color_op(RULE, true), pw - margin);
            y -= p.space_after;
            continue;
        }
        if let Some(m) = &p.math {
            let size = p.size * MATH_DISPLAY;
            let h = (m.ascent + m.descent) * size;
            if y - p.space_before - h < margin {
                pages.push(std::mem::take(&mut page));
                if pages.len() >= MAX_PAGES {
                    return Err(CmdError::Failed(format!("the note makes more than {MAX_PAGES} pages")));
                }
                y = top;
            }
            y -= p.space_before;
            let x = margin + ((width - m.width * size) / 2.0).max(0.0);
            draw_math(&mut page, &mut fonts, m, x, y - m.ascent * size, size, TEXT);
            y -= h + p.space_after;
            continue;
        }
        if let Some((target, asked)) = &p.picture
            && let Some(pic) = opts.pictures.get(target)
        {
            // Its own size (a pixel is ¾ of a point), or the width asked for; never wider than
            // the text nor taller than a page.
            let (px_w, px_h) = (pic.width.max(1) as f32, pic.height.max(1) as f32);
            let mut w = asked.unwrap_or(px_w) * 0.75;
            w = w.min(width);
            let mut h = w * px_h / px_w;
            if h > top - margin {
                h = top - margin;
                w = h * px_w / px_h;
            }
            if y - p.space_before - h < margin {
                pages.push(std::mem::take(&mut page));
                if pages.len() >= MAX_PAGES {
                    return Err(CmdError::Failed(format!("the note makes more than {MAX_PAGES} pages")));
                }
                y = top;
            }
            y -= p.space_before;
            let index = match used_pictures.iter().position(|t| t == target) {
                Some(i) => i,
                None => {
                    used_pictures.push(target.clone());
                    used_pictures.len() - 1
                }
            };
            let _ = writeln!(page, "q {w:.2} 0 0 {h:.2} {margin:.2} {:.2} cm /Im{index} Do Q", y - h);
            y -= h + p.space_after;
            continue;
        }
        if let Some(g) = &p.figure {
            // Scaled to the text's width, and to a page's height.
            let scale = (width / g.width.max(1.0)).min((top - margin) / g.height.max(1.0)).min(1.0);
            if y - p.space_before - g.height * scale < margin {
                pages.push(std::mem::take(&mut page));
                if pages.len() >= MAX_PAGES {
                    return Err(CmdError::Failed(format!("the note makes more than {MAX_PAGES} pages")));
                }
                y = top;
            }
            y -= p.space_before;
            let x0 = margin + (width - g.width * scale) / 2.0;
            draw_figure(&mut page, &mut fonts, g, &opts.palette.mermaid, x0, y, scale);
            y -= g.height * scale + p.space_after;
            continue;
        }
        if p.spans.is_empty() {
            y -= p.space_after;
            continue;
        }
        y -= p.space_before;
        let lines = break_lines(&mut fonts, p, width - p.indent);
        for l in &lines {
            if y - line_h < margin {
                pages.push(std::mem::take(&mut page));
                if pages.len() >= MAX_PAGES {
                    return Err(CmdError::Failed(format!("the note makes more than {MAX_PAGES} pages")));
                }
                y = top;
            }
            let x0 = margin + p.indent;
            let baseline = y - p.size * 1.05;
            if let Some(bg) = p.background {
                let _ = writeln!(
                    page,
                    "{} {:.2} {:.2} {:.2} {:.2} re f",
                    color_op(bg, false),
                    x0 - 4.0,
                    y - line_h,
                    width - p.indent + 8.0,
                    line_h
                );
            }
            if let Some(bar) = p.bar {
                let _ = writeln!(
                    page,
                    "{} {:.2} {:.2} 2.5 {:.2} re f",
                    color_op(bar, false),
                    margin + 2.0,
                    y - line_h,
                    line_h
                );
            }
            for (x, span, w) in &l.pieces {
                let text = span.text.trim_end_matches('\n');
                if text.is_empty() {
                    continue;
                }
                let x = x0 + x;
                if let Some(m) = &span.math {
                    draw_math(&mut page, &mut fonts, m, x, baseline, p.size * MATH_INLINE, span.color);
                    continue;
                }
                if span.mark {
                    let _ = writeln!(
                        page,
                        "{} {x:.2} {:.2} {w:.2} {:.2} re f",
                        color_op(MARK_BG, false),
                        y - line_h + 1.0,
                        line_h - 2.0
                    );
                }
                let hex = fonts.encode(span.font, text);
                let rise = if span.rise { p.size * 0.35 } else { 0.0 };
                let _ = writeln!(
                    page,
                    "BT /F{} {:.2} Tf {} {rise:.2} Ts {x:.2} {baseline:.2} Td <{hex}> Tj ET",
                    span.font.resource(),
                    span_size(p, span),
                    color_op(span.color, false)
                );
                if span.strike {
                    let sy = baseline + p.size * 0.3;
                    let _ = writeln!(
                        page,
                        "{} 0.7 w {x:.2} {sy:.2} m {:.2} {sy:.2} l S",
                        color_op(span.color, true),
                        x + w
                    );
                }
            }
            y -= line_h;
        }
        y -= p.space_after;
    }
    pages.push(page);
    if opts.page_numbers {
        let n = pages.len();
        for (i, page) in pages.iter_mut().enumerate() {
            let label = format!("{} / {n}", i + 1);
            let size = (base * 0.8).max(6.0);
            let w = fonts.width(FontKey::Sans, &label, size);
            let hex = fonts.encode(FontKey::Sans, &label);
            let _ = writeln!(
                page,
                "BT /F{} {size:.2} Tf {} 0 Ts {:.2} {:.2} Td <{hex}> Tj ET",
                FontKey::Sans.resource(),
                color_op(MUTED, false),
                (pw - w) / 2.0,
                margin / 2.0
            );
        }
    }

    // The objects: 1 catalog, 2 page tree, 3 info, then fonts, then pages and their contents.
    let mut objects: Vec<Vec<u8>> = vec![Vec::new(), Vec::new(), Vec::new()];
    let title = opts.title.clone().unwrap_or_default();
    if let Some(info) = objects.get_mut(2) {
        *info = format!("<< /Title {} /Producer (Pyrite) /Creator (Pyrite) >>", pdf_text(&title)).into_bytes();
    }
    let mut font_refs: Vec<(usize, usize)> = Vec::new();
    for (key, font) in &fonts.fonts {
        let face = &font.face;
        let em = f32::from(face.units_per_em().max(1));
        let scale = |v: f32| (v * 1000.0 / em).round() as i64;
        let bbox = face.global_bounding_box();
        let data = key.data();
        let packed = deflate(data);
        let file_id = objects.len() + 1;
        let cff = *key == FontKey::Math;
        let mut file = if cff {
            format!("<< /Length {} /Subtype /OpenType /Filter /FlateDecode >>\nstream\n", packed.len())
        } else {
            format!("<< /Length {} /Length1 {} /Filter /FlateDecode >>\nstream\n", packed.len(), data.len())
        }
        .into_bytes();
        file.extend_from_slice(&packed);
        file.extend_from_slice(b"\nendstream");
        objects.push(file);
        let flags = match key {
            FontKey::Mono | FontKey::MonoBold => 1 + 32,
            FontKey::Math => 4,
            _ => 32,
        };
        let file_key = if cff { "FontFile3" } else { "FontFile2" };
        let italic = if matches!(key, FontKey::SansItalic | FontKey::SansBoldItalic) { -12 } else { 0 };
        let desc_id = objects.len() + 1;
        objects.push(
            format!(
                "<< /Type /FontDescriptor /FontName /{} /Flags {flags} /FontBBox [{} {} {} {}] /ItalicAngle {italic} /Ascent {} /Descent {} /CapHeight {} /StemV 80 /{file_key} {file_id} 0 R >>",
                key.base_name(),
                scale(f32::from(bbox.x_min)),
                scale(f32::from(bbox.y_min)),
                scale(f32::from(bbox.x_max)),
                scale(f32::from(bbox.y_max)),
                scale(f32::from(face.ascender())),
                scale(f32::from(face.descender())),
                scale(f32::from(face.capital_height().unwrap_or(face.ascender())))
            )
            .into_bytes(),
        );
        let mut widths = String::new();
        for gid in font.used.keys() {
            let adv = f32::from(face.glyph_hor_advance(GlyphId(*gid)).unwrap_or(0));
            let _ = write!(widths, "{gid} [{}] ", scale(adv));
        }
        let cid_id = objects.len() + 1;
        objects.push(
            format!(
                "<< /Type /Font /Subtype /{} /BaseFont /{} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {desc_id} 0 R /DW 0 /W [{widths}]{} >>",
                // A CFF font's glyphs are its CIDs; a TrueType one maps them.
                if cff { "CIDFontType0" } else { "CIDFontType2" },
                key.base_name(),
                if cff { "" } else { " /CIDToGIDMap /Identity" }
            )
            .into_bytes(),
        );
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let used: Vec<(&u16, &char)> = font.used.iter().collect();
        for chunk in used.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for (gid, c) in chunk {
                let mut utf16 = String::new();
                for u in c.encode_utf16(&mut [0u16; 2]) {
                    let _ = write!(utf16, "{u:04X}");
                }
                let _ = writeln!(cmap, "<{gid:04X}> <{utf16}>");
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let packed = deflate(cmap.as_bytes());
        let cmap_id = objects.len() + 1;
        let mut obj = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", packed.len()).into_bytes();
        obj.extend_from_slice(&packed);
        obj.extend_from_slice(b"\nendstream");
        objects.push(obj);
        let font_id = objects.len() + 1;
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H /DescendantFonts [{cid_id} 0 R] /ToUnicode {cmap_id} 0 R >>",
                key.base_name()
            )
            .into_bytes(),
        );
        font_refs.push((key.resource(), font_id));
    }
    // The pictures: an RGB image each, its alpha as a soft mask.
    let mut picture_refs: Vec<(usize, usize)> = Vec::new();
    for (i, target) in used_pictures.iter().enumerate() {
        let Some(pic) = opts.pictures.get(target) else { continue };
        let mut smask = String::new();
        if let Some(alpha) = &pic.alpha {
            let packed = deflate(alpha);
            let id = objects.len() + 1;
            let mut obj = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                pic.width,
                pic.height,
                packed.len()
            )
            .into_bytes();
            obj.extend_from_slice(&packed);
            obj.extend_from_slice(b"\nendstream");
            objects.push(obj);
            smask = format!(" /SMask {id} 0 R");
        }
        let packed = deflate(&pic.rgb);
        let id = objects.len() + 1;
        let mut obj = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode{smask} /Length {} >>\nstream\n",
            pic.width,
            pic.height,
            packed.len()
        )
        .into_bytes();
        obj.extend_from_slice(&packed);
        obj.extend_from_slice(b"\nendstream");
        objects.push(obj);
        picture_refs.push((i, id));
    }
    let resources = {
        let mut r = String::from("<< /Font << ");
        for (res, id) in &font_refs {
            let _ = write!(r, "/F{res} {id} 0 R ");
        }
        r.push_str(">> ");
        if !picture_refs.is_empty() {
            r.push_str("/XObject << ");
            for (i, id) in &picture_refs {
                let _ = write!(r, "/Im{i} {id} 0 R ");
            }
            r.push_str(">> ");
        }
        r.push_str(">>");
        r
    };
    let mut kids = Vec::new();
    for content in &pages {
        let packed = deflate(content.as_bytes());
        let content_id = objects.len() + 1;
        let mut obj = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", packed.len()).into_bytes();
        obj.extend_from_slice(&packed);
        obj.extend_from_slice(b"\nendstream");
        objects.push(obj);
        let page_id = objects.len() + 1;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources {resources} /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        kids.push(page_id);
    }
    let kid_list: Vec<String> = kids.iter().map(|k| format!("{k} 0 R")).collect();
    if let Some(catalog) = objects.get_mut(0) {
        *catalog = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    }
    if let Some(tree) = objects.get_mut(1) {
        *tree = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kid_list.join(" "), kids.len()).into_bytes();
    }

    // The file: header, objects, cross-reference table, trailer.
    let mut out: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in &offsets {
        let _ = writeln!(table, "{o:010} 00000 n ");
    }
    let _ =
        write!(table, "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    out.extend_from_slice(table.as_bytes());
    Ok((out, kids.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_xref(pdf: &[u8]) -> usize {
        let tail = String::from_utf8_lossy(pdf.get(pdf.len().saturating_sub(40)..).unwrap_or(&[])).to_string();
        tail.split("startxref").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap()
    }

    #[test]
    fn a_note_becomes_a_valid_pdf() {
        let doc = Document::from_text(
            "# Title\nSome **bold**, *italic*, `code`, ~~gone~~, ==marked== and [[link]]. Été ✓ 漢\n- [ ] task\n- item\n> quote\n---\n```\nlet x = 1;\n```",
        )
        .unwrap();
        let (pdf, pages) = export(&doc, &Options { title: Some("My note".into()), ..Options::default() }).unwrap();
        assert_eq!(pages, 1);
        assert!(pdf.starts_with(b"%PDF-1.7"));
        let xref = read_xref(&pdf);
        assert_eq!(pdf.get(xref..xref + 4), Some(&b"xref"[..]));
        let text = String::from_utf8_lossy(&pdf);
        for needle in
            ["/Type /Catalog", "/Count 1", "/LiberationSans-Bold", "/LiberationMono", "/ToUnicode", "/Identity-H"]
        {
            assert!(text.contains(needle), "{needle}");
        }
        // Every object's offset in the table is where the object starts.
        let table = text.split("xref\n").last().unwrap();
        for (i, line) in table.lines().skip(2).take_while(|l| l.ends_with(" n ")).enumerate() {
            let off: usize = line.get(..10).unwrap().parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {}", i + 1);
        }
    }

    /// Every content stream of a PDF, inflated.
    fn contents(pdf: &[u8]) -> String {
        let mut out = String::new();
        let mut at = 0;
        while let Some(i) = pdf[at..].windows(10).position(|w| w == b">>\nstream\n") {
            let start = at + i + 10;
            let Some(len) = pdf[start..].windows(10).position(|w| w == b"\nendstream") else { break };
            if let Ok(d) = miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[start..start + len]) {
                out.push_str(&String::from_utf8_lossy(&d));
            }
            at = start + len;
        }
        out
    }

    /// #18: code blocks in the theme's `--code-*` colours, callouts in their colour (bar and
    /// title), footnotes numbered and gathered at the end as in Reading view.
    #[test]
    fn code_callouts_and_footnotes_are_printed_in_colour() {
        let doc = Document::from_text(
            "```rust\nfn main() { let x = 1; }\n```\n> [!warning] Careful\n> body\nClaim[^src].\n[^src]: Second\nend",
        )
        .unwrap();
        let opts = Options::default();
        let (pdf, _) = export(&doc, &opts).unwrap();
        let c = contents(&pdf);
        let pal = &opts.palette;
        let keyword = pal.code("code-keyword").unwrap();
        assert_ne!(keyword, TEXT);
        assert!(c.contains(&color_op(keyword, false)), "keywords in --code-keyword");
        assert!(c.contains(&color_op(pal.code("code-number").unwrap(), false)));
        let (warning, _) = pal.callout("callout-warning").unwrap();
        assert!(c.contains(&format!("{} {:.2}", color_op(warning, false), 56.0 + 2.0)), "the bar in its colour");
        assert!(c.matches(&color_op(warning, false)).count() >= 2, "the bar and the title");
        // The footnote's number is raised; its definition comes after the note's last line.
        assert!(c.contains(&format!("{:.2} Ts", 11.0 * 0.35)));
        let mut f = Fonts::new();
        let (end, second) = (f.encode(FontKey::Sans, "end"), f.encode(FontKey::Sans, "Second"));
        let (e, s) = (c.find(&format!("<{end}>")).unwrap(), c.find(&format!("<{second}>")).unwrap());
        assert!(e < s, "gathered at the end");
        // A dark theme prints its light colours.
        let mut dark = crate::appearance::Appearance::default();
        dark.scheme = pyrite_style::Scheme::Dark;
        dark.rebuild();
        assert_eq!(Palette::of(&dark), *pal);
    }

    /// #13: a picture alone on its line is drawn at the width asked for (a pixel is ¾ point),
    /// never wider than the text; an embed inside text stays text; page numbers at the foot.
    #[test]
    fn pictures_and_page_numbers() {
        let doc = Document::from_text("![[a.png|200]]\nsee ![[a.png]] here\n![[big.png]]").unwrap();
        let mut opts = Options { page_numbers: true, ..Options::default() };
        let pic = |w: u32, h: u32| Picture { width: w, height: h, rgb: vec![9; (w * h * 3) as usize], alpha: None };
        opts.pictures.insert("a.png|200".into(), pic(10, 5));
        opts.pictures.insert("big.png".into(), pic(4000, 1000));
        let (pdf, pages) = export(&doc, &opts).unwrap();
        assert_eq!(pages, 1);
        let c = contents(&pdf);
        assert!(c.contains("q 150.00 0 0 75.00 56.00"), "200 px asked: 150 pt wide");
        let width = A4.0 - 112.0;
        assert!(c.contains(&format!("q {width:.2} 0 0 {:.2} 56.00", width / 4.0)), "too wide: the text's width");
        assert_eq!(c.matches(" Do Q").count(), 2);
        assert!(c.contains(" 28.00 Td"), "the page number at the foot");
        assert!(!String::from_utf8_lossy(&pdf).contains("/SMask"));
        for junk in ["![[", "![[]]", "![]()", "![a](b", "![[a]] ![[b]]", "![x](![y](z))"] {
            let _ = picture_embed(junk);
        }
    }

    /// Mermaid diagrams are drawn (paths and their labels); one that can't be drawn stays code.
    #[test]
    fn mermaid_diagrams_are_drawn() {
        let doc = Document::from_text("```mermaid\ngraph TD\nStart-->Finish\n```\n```mermaid\ngraph TD\nA[oops\n```")
            .unwrap();
        assert_eq!(figures(&doc, 11.0).len(), 1);
        let mut fonts = Fonts::new();
        let mut page = String::new();
        let (_, g) = figures(&doc, 11.0).into_iter().next().unwrap();
        draw_figure(&mut page, &mut fonts, &g, &Palette::default().mermaid, 56.0, 700.0, 1.0);
        assert!(page.contains(" B") && page.contains(" Tj ET"), "{page}");
        let (pdf, pages) = export(&doc, &Options::default()).unwrap();
        assert_eq!(pages, 1);
        assert!(pdf.starts_with(b"%PDF"));
    }

    /// Math (#18) is drawn from its layout in the embedded math font.
    #[test]
    fn math_is_drawn() {
        let doc = Document::from_text("Euler: $e^{i\\pi} + 1 = 0$\n$$\n\\sum_{k=1}^n k = \\frac{n(n+1)}{2}\n$$\nafter")
            .unwrap();
        let (pdf, pages) = export(&doc, &Options::default()).unwrap();
        assert_eq!(pages, 1);
        let text = String::from_utf8_lossy(&pdf);
        for needle in ["/STIXTwoMath-Regular", "/CIDFontType0", "/FontFile3", "/Subtype /OpenType"] {
            assert!(text.contains(needle), "{needle}");
        }
        assert!(text.contains("/F6 "), "the math font is a page resource");
    }

    #[test]
    fn long_notes_take_pages_and_long_words_are_cut() {
        let text = format!("{}\n{}", "word ".repeat(4000), "x".repeat(3000));
        let doc = Document::from_text(&text).unwrap();
        let (_, pages) = export(&doc, &Options::default()).unwrap();
        assert!(pages > 2, "{pages}");
        assert!(export(&doc, &Options { page: (1.0, f32::NAN), ..Options::default() }).is_err());
        let (_, pages) = export(&Document::new(), &Options::default()).unwrap();
        assert_eq!(pages, 1);
    }
}
