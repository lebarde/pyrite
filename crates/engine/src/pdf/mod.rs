//! PDF export (`file.exportPdf`): a note laid out on pages, written from the PDF 1.7
//! specification (ISO 32000-1) by hand. The bundled fonts are embedded whole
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

mod draw;
mod fonts;
mod layout;
mod pictures;
#[cfg(test)]
mod tests;
mod theme;

use std::fmt::Write as _;

use pyrite_model::Document;
use pyrite_render::math;
use pyrite_render::{code, footnote};
use ttf_parser::GlyphId;

use crate::CmdError;
use draw::{draw_figure, draw_math, figures};
use fonts::{FontKey, Fonts};
use layout::{LIST_INDENT, Para, Role, Span, break_lines, para_of, span_size};
use pictures::{Picture, picture_embed};

pub use pictures::load_pictures;
pub use theme::Palette;

/// Most pages written (a hostile note can't make an endless file).
pub const MAX_PAGES: usize = 2000;

/// Page sizes in points.
pub const A4: (f32, f32) = (595.28, 841.89);
/// American letter.
pub const LETTER: (f32, f32) = (612.0, 792.0);

/// How the PDF is laid out: the person's choices in Export to PDF.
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
    /// Room around the text, in points ([`MARGIN`] by default; at most a quarter of the page).
    pub margin: f32,
    /// Libertinus Serif for the text, Libertinus Sans for the headings (the default); else
    /// Liberation Sans throughout.
    pub serif: bool,
    /// A paragraph's lines join (Settings › Editor › Strict line breaks): see
    /// [`pyrite_render::joins_next`]. Off: each line is a paragraph of its own.
    pub strict_line_breaks: bool,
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
            margin: MARGIN,
            strict_line_breaks: false,
            serif: true,
        }
    }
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
/// A line of text's height, and its baseline under its top, in ems.
const LINE: f32 = 1.42;
const ABOVE_BASELINE: f32 = 1.05;
const MATH_DISPLAY: f32 = 1.15;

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

/// The note as a PDF file, and its number of pages.
///
/// Four steps: the note becomes paragraphs (`paragraphs`: Reading view's order, pictures,
/// formulas and diagrams in their place, footnotes at the end); the paragraphs are set on
/// pages (`Pager`: each page a content stream); the page numbers are added; then the file is
/// written (`objects`, `file`): the fonts actually used, the pictures, the pages.
pub fn export(doc: &Document, opts: &Options) -> Result<(Vec<u8>, usize), CmdError> {
    let (pw, ph) = opts.page;
    if !(pw.is_finite() && ph.is_finite() && (100.0..=5000.0).contains(&pw) && (100.0..=5000.0).contains(&ph)) {
        return Err(CmdError::Params("the page size is 100 to 5000 points a side".into()));
    }
    let base = opts.font_size.clamp(6.0, 24.0);
    let mut fonts = Fonts::new();
    let paras = paragraphs(doc, opts, base);
    let margin = opts.margin.clamp(0.0, opts.page.0.min(opts.page.1) / 4.0);
    let bottom = if opts.page_numbers { margin.max(FOOT_ROOM) } else { margin };
    let mut pager = Pager::new(opts.page, margin, bottom);
    for p in &paras {
        pager.place(p, &mut fonts, opts, base)?;
    }
    let (mut pages, pictures) = pager.finish();
    if opts.page_numbers {
        number(&mut pages, &mut fonts, opts.page, bottom / 2.0, base, opts.serif);
    }
    let count = pages.len();
    Ok((file(&objects(opts, &fonts, &pictures, &pages)), count))
}

/// Room around the text, in points, by default (some 2 cm); Obsidian's « Small » margin is half.
pub const MARGIN: f32 = 56.0;
/// Room at a page's foot for its number, when the margin is smaller.
const FOOT_ROOM: f32 = 28.0;

/// The note as paragraphs, in the order they print (Reading view's: footnote definitions
/// gathered at the end under a rule), each `$$` block a formula, each Mermaid fence that can
/// be drawn a figure, each picture embedded alone on its line a picture.
fn paragraphs(doc: &Document, opts: &Options, base: f32) -> Vec<Para> {
    let read = Read::new(doc, opts, base);
    let mut paras: Vec<Para> = read.title().into_iter().collect();
    // The block whose paragraph is the last one pushed, while it is a plain line.
    let mut plain_last: Option<usize> = None;
    for (i, b) in doc.blocks.iter().enumerate().filter(|(i, _)| !read.notes.is_def(*i)) {
        let after = plain_last.take();
        match read.apart(i, b) {
            Apart::Whole(p) => paras.push(*p),
            Apart::Within => {}
            Apart::No => {
                let Some(p) = read.para(i, b) else { continue };
                if p.table.is_some() {
                    read.add_row(&mut paras, i, p);
                    continue;
                }
                match paras.last_mut().filter(|_| read.goes_on(i, b, after)) {
                    // Strict line breaks: the line goes on with the paragraph above, after a space.
                    Some(last) => {
                        if let Some(first) = p.spans.first() {
                            let space = Span::plain(" ".into(), first.font, first.color);
                            last.spans.push(Span { strike: first.strike, mark: first.mark, ..space });
                        }
                        last.spans.extend(p.spans);
                    }
                    None => paras.push(p),
                }
                plain_last = Some(i);
            }
        }
    }
    paras.extend(read.footnotes());
    paras
}

/// What stands apart from the text at a block: a picture, a formula, a diagram; a further line
/// of one; or nothing.
enum Apart {
    Whole(Box<Para>),
    Within,
    No,
}

/// The one of `items`, in the note's order and apart from each other, whose blocks hold `i`.
fn holding<T>(items: &[T], i: usize, blocks: impl Fn(&T) -> &std::ops::Range<usize>) -> Option<&T> {
    items.get(items.partition_point(|t| blocks(t).end <= i)).filter(|t| blocks(t).contains(&i))
}

/// A note read for printing: what each of its blocks is.
struct Read<'a> {
    doc: &'a Document,
    opts: &'a Options,
    base: f32,
    roles: Vec<Role>,
    tables: Vec<pyrite_render::table::Table>,
    figures: Vec<(std::ops::Range<usize>, pyrite_render::mermaid::Geometry)>,
    formulas: Vec<math::MathBlock>,
    notes: footnote::Footnotes,
}

impl<'a> Read<'a> {
    fn new(doc: &'a Document, opts: &'a Options, base: f32) -> Read<'a> {
        let mut roles: Vec<Role> = code::lines(doc).into_iter().map(|c| c.map_or(Role::Line, Role::Code)).collect();
        for c in pyrite_render::callout::callouts(doc) {
            for b in c.blocks.clone() {
                if let Some(slot) = roles.get_mut(b) {
                    *slot = Role::Callout(c.kind, b == c.blocks.start);
                }
            }
        }
        let tables = pyrite_render::table::tables(doc);
        for t in &tables {
            for b in t.blocks.clone() {
                if let (Some(slot), Some(r)) = (roles.get_mut(b), t.role(b)) {
                    *slot = Role::Row(r);
                }
            }
        }
        let notes = footnote::footnotes(doc);
        Read { doc, opts, base, roles, tables, figures: figures(doc, base), formulas: math::blocks(doc), notes }
    }

    fn role(&self, i: usize) -> Role {
        self.roles.get(i).copied().unwrap_or(Role::Line)
    }

    /// Block `i`, `b`, as text.
    fn para(&self, i: usize, b: &pyrite_model::Block) -> Option<Para> {
        para_of(b, self.base, self.role(i), &self.notes, &self.opts.palette, self.opts.serif)
    }

    /// The title, unless the note starts with a title of its own.
    fn title(&self) -> Option<Para> {
        let title = self.opts.title.as_ref().filter(|t| !t.trim().is_empty())?;
        let first = self.doc.blocks.iter().find(|b| !b.text.trim().is_empty());
        if first.is_some_and(|b| b.kind.heading_level() == Some(1)) {
            return None;
        }
        let text = Span::plain(title.clone(), FontKey::heading(self.opts.serif), TEXT);
        Some(Para { spans: vec![text], ..Para::empty(self.base * 2.2, 0.0, self.base * 1.2) })
    }

    /// The footnotes, under a rule.
    fn footnotes(&self) -> Vec<Para> {
        if self.notes.notes.is_empty() {
            return Vec::new();
        }
        let (opts, base) = (self.opts, self.base);
        let rule = Para { rule: true, ..Para::empty(base, base * 1.2, base * 0.6) };
        let gathered = self.notes.notes.iter().filter_map(|n| self.doc.block(n.def));
        let set = |b| para_of(b, base * 0.9, Role::Footnote, &self.notes, &opts.palette, opts.serif);
        [rule].into_iter().chain(gathered.filter_map(set)).collect()
    }

    /// Pictures, formulas and figures stand apart: room above and below.
    fn apart(&self, i: usize, b: &pyrite_model::Block) -> Apart {
        let whole = |p: Para| Apart::Whole(Box::new(p));
        let empty = Para::empty(self.base, self.base * 0.4, self.base * 0.8);
        if let Some(found) = picture_embed(&b.text).filter(|(t, _)| self.opts.pictures.contains_key(t)) {
            return whole(Para { picture: Some(found), ..empty });
        }
        // A block's first line is the formula or the figure, the others are part of it.
        if let Some(m) = holding(&self.formulas, i, |m| &m.blocks) {
            if i != m.blocks.start {
                return Apart::Within;
            }
            let mut p = Para { math: Some(math::layout(&m.tex, true)), ..empty };
            // In a quote or a callout, in its frame; under a list item, in the item.
            match self.para(i, b).filter(|f| f.bar.is_some()) {
                Some(frame) => {
                    p.bar = frame.bar;
                    p.background = frame.background;
                    p.indent = frame.indent;
                }
                None if m.indent > 0 => p.indent = LIST_INDENT * ((m.indent / 2).clamp(1, 9) as f32),
                None => {}
            }
            return whole(p);
        }
        match holding(&self.figures, i, |(blocks, _)| blocks) {
            Some((blocks, g)) if blocks.start == i => whole(Para { figure: Some(g.clone()), ..empty }),
            Some(_) => Apart::Within,
            None => Apart::No,
        }
    }

    /// A table's row, `p`, joins its table's paragraph (the first row starts it).
    fn add_row(&self, paras: &mut Vec<Para>, i: usize, mut p: Para) {
        let table = holding(&self.tables, i, |t| &t.blocks);
        let start = table.map_or(i, |t| t.blocks.start);
        let Some(rows) = p.table.as_mut() else { return };
        match paras.last_mut().and_then(|l| l.table.as_mut()).filter(|_| i > start) {
            Some(last) => last.rows.append(&mut rows.rows),
            None => {
                rows.aligns = table.map(|t| t.aligns.clone()).unwrap_or_default();
                p.space_before = self.base * 0.3;
                p.space_after = self.base * 0.8;
                paras.push(p);
            }
        }
    }

    /// Strict line breaks: whether line `i` goes on with the paragraph above, that of the plain
    /// line `after`.
    fn goes_on(&self, i: usize, b: &pyrite_model::Block, after: Option<usize>) -> bool {
        let above = i.checked_sub(1);
        self.opts.strict_line_breaks
            && matches!(self.role(i), Role::Line)
            && after == above
            && above.and_then(|k| self.doc.block(k)).is_some_and(|a| pyrite_render::joins_next(a, b))
    }
}

/// Paragraphs set on pages, top to bottom: each page's content stream, and where the next
/// thing goes (`y`, from the page's bottom, as PDF counts).
struct Pager {
    page_size: (f32, f32),
    /// Room at the top and the sides, in points.
    margin: f32,
    /// Room at the foot: the margin, or more for the page numbers.
    bottom: f32,
    pages: Vec<String>,
    page: String,
    y: f32,
    /// The last paragraph had a background (a code block): room before the next one.
    after_block: bool,
    /// The pictures drawn, in the order of their first use (`/Im0`, `/Im1`…).
    pictures: Vec<String>,
}

impl Pager {
    fn new(page_size: (f32, f32), margin: f32, bottom: f32) -> Pager {
        Pager {
            page_size,
            margin,
            bottom,
            pages: Vec::new(),
            page: String::new(),
            y: page_size.1 - margin,
            after_block: false,
            pictures: Vec::new(),
        }
    }

    /// The top of a page's text.
    fn top(&self) -> f32 {
        self.page_size.1 - self.margin
    }

    /// The text's width.
    fn width(&self) -> f32 {
        self.page_size.0 - 2.0 * self.margin
    }

    /// A new page when `h` more points don't fit on this one.
    fn room(&mut self, h: f32) -> Result<(), CmdError> {
        if self.y - h < self.bottom {
            self.pages.push(std::mem::take(&mut self.page));
            if self.pages.len() >= MAX_PAGES {
                return Err(CmdError::Failed(format!("the note makes more than {MAX_PAGES} pages")));
            }
            self.y = self.top();
        }
        Ok(())
    }

    /// Set one paragraph: a rule, a formula, a picture, a figure or lines of text.
    fn place(&mut self, p: &Para, fonts: &mut Fonts, opts: &Options, base: f32) -> Result<(), CmdError> {
        // Room after a code block.
        if self.after_block && p.background.is_none() {
            self.y -= base * 0.6;
        }
        self.after_block = p.background.is_some();
        if p.rule {
            self.rule(p)
        } else if let Some(m) = &p.math {
            self.formula(p, m, fonts)
        } else if let Some((target, asked)) = &p.picture
            && let Some(pic) = opts.pictures.get(target)
        {
            self.picture(p, target, *asked, pic)
        } else if let Some(g) = &p.figure {
            self.figure(p, g, fonts, opts)
        } else if let Some(t) = &p.table {
            self.table(p, t, fonts)
        } else if p.spans.is_empty() {
            self.y -= p.space_after;
            Ok(())
        } else {
            self.text(p, fonts)
        }
    }

    fn rule(&mut self, p: &Para) -> Result<(), CmdError> {
        self.room(p.space_before + 2.0)?;
        self.y -= p.space_before;
        let (y, right) = (self.y, self.page_size.0 - self.margin);
        let _ = writeln!(self.page, "{} 0.8 w {:.2} {y:.2} m {right:.2} {y:.2} l S", color_op(RULE, true), self.margin);
        self.y -= p.space_after;
        Ok(())
    }

    /// A `$$` block's formula, centred.
    fn formula(&mut self, p: &Para, m: &math::MathLayout, fonts: &mut Fonts) -> Result<(), CmdError> {
        let size = p.size * MATH_DISPLAY;
        let h = (m.ascent + m.descent) * size;
        let width = self.width();
        // In a frame (a quote's bar, a callout's tint), the room around it is the frame's;
        // a callout's next line follows on.
        let (pad, before, after) = match (p.bar, p.background) {
            (None, _) => (0.0, p.space_before, p.space_after),
            (Some(_), None) => (p.size * 0.4, 0.0, p.size * 0.45),
            (Some(_), Some(_)) => (p.size * 0.4, 0.0, 0.0),
        };
        let band = h + 2.0 * pad;
        self.room(before + band)?;
        self.y -= before;
        let (top, x0) = (self.y, self.margin + p.indent);
        if let Some(bg) = p.background {
            let _ = writeln!(
                self.page,
                "{} {:.2} {:.2} {:.2} {band:.2} re f",
                color_op(bg, false),
                x0 - 4.0,
                top - band,
                width - p.indent + 8.0
            );
        }
        if let Some(bar) = p.bar {
            let _ = writeln!(
                self.page,
                "{} {:.2} {:.2} 2.5 {band:.2} re f",
                color_op(bar, false),
                self.margin + 2.0,
                top - band
            );
        }
        let x = x0 + ((width - p.indent - m.width * size) / 2.0).max(0.0);
        draw_math(&mut self.page, fonts, m, x, top - pad - m.ascent * size, size, TEXT);
        self.y = top - band - after;
        Ok(())
    }

    /// A picture at its own size (a pixel is ¾ of a point) or the width asked for; never wider
    /// than the text nor taller than a page.
    fn picture(&mut self, p: &Para, target: &str, asked: Option<f32>, pic: &Picture) -> Result<(), CmdError> {
        let (px_w, px_h) = (pic.width.max(1) as f32, pic.height.max(1) as f32);
        let mut w = asked.unwrap_or(px_w) * 0.75;
        w = w.min(self.width());
        let mut h = w * px_h / px_w;
        let tallest = self.top() - self.bottom;
        if h > tallest {
            h = tallest;
            w = h * px_w / px_h;
        }
        self.room(p.space_before + h)?;
        self.y -= p.space_before;
        let index = match self.pictures.iter().position(|t| t == target) {
            Some(i) => i,
            None => {
                self.pictures.push(target.to_string());
                self.pictures.len() - 1
            }
        };
        let _ = writeln!(self.page, "q {w:.2} 0 0 {h:.2} {:.2} {:.2} cm /Im{index} Do Q", self.margin, self.y - h);
        self.y -= h + p.space_after;
        Ok(())
    }

    /// A Mermaid diagram, scaled to the text's width and to a page's height.
    fn figure(
        &mut self,
        p: &Para,
        g: &pyrite_render::mermaid::Geometry,
        fonts: &mut Fonts,
        opts: &Options,
    ) -> Result<(), CmdError> {
        let width = self.width();
        let scale = (width / g.width.max(1.0)).min((self.top() - self.bottom) / g.height.max(1.0)).min(1.0);
        self.room(p.space_before + g.height * scale)?;
        self.y -= p.space_before;
        let x0 = self.margin + (width - g.width * scale) / 2.0;
        draw_figure(&mut self.page, fonts, g, &opts.palette.mermaid, x0, self.y, scale);
        self.y -= g.height * scale + p.space_after;
        Ok(())
    }

    /// Lines of text: broken to the width, each with its background or bar, then its spans
    /// (highlight under, text, strikethrough over; inline formulas drawn).
    fn text(&mut self, p: &Para, fonts: &mut Fonts) -> Result<(), CmdError> {
        let width = self.width();
        self.y -= p.space_before;
        // A right-to-left paragraph has its indent and its bar on the right (its lines are set
        // against the right of the measure).
        let rtl = layout::goes_rtl(&p.spans);
        let (x0, bar_x) = if rtl {
            (self.margin, self.page_size.0 - self.margin - 4.5)
        } else {
            (self.margin + p.indent, self.margin + 2.0)
        };
        for l in &break_lines(fonts, p, width - p.indent) {
            // A tall inline formula (a matrix) makes its line taller, above and below the text.
            let (above, below) =
                l.pieces.iter().filter_map(|(_, s, _)| s.math.as_deref()).fold((0.0f32, 0.0f32), |(a, b), m| {
                    let size = p.size * MATH_INLINE;
                    (
                        a.max(m.ascent * size - p.size * ABOVE_BASELINE),
                        b.max(m.descent * size - p.size * (LINE - ABOVE_BASELINE)),
                    )
                });
            let line_h = p.size * LINE + above + below;
            self.room(line_h)?;
            let (y, page) = (self.y, &mut self.page);
            let baseline = y - p.size * ABOVE_BASELINE - above;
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
                let _ =
                    writeln!(page, "{} {:.2} {:.2} 2.5 {:.2} re f", color_op(bar, false), bar_x, y - line_h, line_h);
            }
            draw_pieces(page, fonts, p, l, x0, baseline, y - line_h, line_h);
            self.y -= line_h;
        }
        self.y -= p.space_after;
        Ok(())
    }

    /// A table: its columns as wide as their widest cell, narrowed together to the text's
    /// width when they don't fit (their cells' text wraps), each row as tall as its tallest
    /// cell, on a grid of the rule's colour; the header row bold on the code's tint.
    fn table(&mut self, p: &Para, t: &layout::TableRows, fonts: &mut Fonts) -> Result<(), CmdError> {
        use pyrite_render::table::Align;
        let (size, line_h) = (p.size, p.size * LINE);
        let (pad_x, pad_y) = (size * 0.5, size * 0.25);
        let n = t.rows.iter().map(|(_, cells)| cells.len()).max().unwrap_or(0);
        if n == 0 {
            return Ok(());
        }
        let cell_para = |spans: &[Span]| Para { spans: spans.to_vec(), ..Para::empty(size, 0.0, 0.0) };
        // Each column's natural width: its widest cell on one line.
        let mut natural = vec![0.0f32; n];
        for (_, cells) in &t.rows {
            for (k, cell) in cells.iter().enumerate() {
                let one = break_lines(fonts, &cell_para(cell), f32::INFINITY);
                let w = one.iter().flat_map(|l| l.pieces.last().map(|(x, _, w)| x + w)).fold(0.0, f32::max);
                if let Some(c) = natural.get_mut(k) {
                    *c = c.max(w);
                }
            }
        }
        let room = (self.width() - p.indent).max(size * 4.0);
        let wanted: Vec<f32> = natural.iter().map(|w| w + 2.0 * pad_x).collect();
        // A table goes the way of its first header cell (as the editor shows it).
        let rtl = t.rows.first().and_then(|(_, cells)| cells.first()).is_some_and(|c| layout::goes_rtl(c));
        let cols = fit_columns(&wanted, room);
        self.room(p.space_before)?;
        self.y -= p.space_before;
        for (head, cells) in &t.rows {
            let lines: Vec<Vec<layout::PlacedLine>> = (0..n)
                .map(|k| {
                    // (A hundredth of a point more: the column was made as wide as its widest
                    // word, and the padding taken off again may round it a hair short.)
                    let w = cols.get(k).map_or(0.0, |c| (c - 2.0 * pad_x).max(size) + 0.01);
                    cells.get(k).map_or_else(Vec::new, |c| break_lines(fonts, &cell_para(c), w))
                })
                .collect();
            let rows = lines.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let row_h = rows as f32 * line_h + 2.0 * pad_y;
            self.room(row_h)?;
            // Left to right, from the indent; right to left, from the measure's right.
            let mut x = if rtl { self.margin + self.width() } else { self.margin + p.indent };
            let (top, page) = (self.y, &mut self.page);
            for (k, cell) in lines.iter().enumerate() {
                let w = cols.get(k).copied().unwrap_or(0.0);
                if rtl {
                    x -= w;
                }
                if *head {
                    let _ =
                        writeln!(page, "{} {x:.2} {:.2} {w:.2} {row_h:.2} re f", color_op(CODE_BG, false), top - row_h);
                }
                for (li, l) in cell.iter().enumerate() {
                    // (A wrapped line's last space doesn't count.)
                    let used = l.pieces.last().map_or(0.0, |(px, sp, pw)| {
                        if sp.glyph.is_some() || sp.math.is_some() {
                            px + pw
                        } else {
                            px + fonts.width(sp.font, sp.text.trim_end(), span_size(p, sp))
                        }
                    });
                    // A right-to-left cell's line was set against its right: its text starts
                    // at `first`.
                    let first = l.pieces.first().map_or(0.0, |(px, _, _)| *px);
                    let free = (w - 2.0 * pad_x - (used - first)).max(0.0);
                    let shift = match t.aligns.get(k) {
                        Some(Align::Center) => free / 2.0 - first,
                        Some(Align::Right) => free - first,
                        Some(Align::Left) => -first,
                        // Where the text starts: the left, or the right of a right-to-left cell.
                        Some(Align::Start) | None => 0.0,
                    };
                    let line_top = top - pad_y - li as f32 * line_h;
                    let baseline = line_top - size * ABOVE_BASELINE;
                    draw_pieces(page, fonts, p, l, x + pad_x + shift, baseline, line_top - line_h, line_h);
                }
                let _ =
                    writeln!(page, "{} 0.6 w {x:.2} {:.2} {w:.2} {row_h:.2} re S", color_op(RULE, true), top - row_h);
                if !rtl {
                    x += w;
                }
            }
            self.y -= row_h;
        }
        self.y -= p.space_after;
        Ok(())
    }

    /// The pages' content streams, and the pictures they draw.
    fn finish(mut self) -> (Vec<String>, Vec<String>) {
        self.pages.push(self.page);
        (self.pages, self.pictures)
    }
}

/// Columns that fit `room`: as wide as they want when they all fit; otherwise those that
/// want no more than an equal share of what is left keep their width, and the others share
/// the rest equally (their text wraps), as a browser sets an automatic table.
fn fit_columns(wanted: &[f32], room: f32) -> Vec<f32> {
    if wanted.iter().sum::<f32>() <= room {
        return wanted.to_vec();
    }
    let mut fixed = vec![false; wanted.len()];
    loop {
        let open = fixed.iter().filter(|f| !**f).count().max(1);
        let left = room - wanted.iter().zip(&fixed).filter(|(_, f)| **f).map(|(w, _)| w).sum::<f32>();
        let share = (left / open as f32).max(0.0);
        let mut changed = false;
        for (w, f) in wanted.iter().zip(fixed.iter_mut()) {
            if !*f && *w <= share {
                *f = true;
                changed = true;
            }
        }
        if !changed {
            return wanted.iter().zip(&fixed).map(|(w, f)| if *f { *w } else { share }).collect();
        }
    }
}

/// A placed line's spans from `x0`, on `baseline`, in a line `line_h` high whose bottom is
/// `bottom`: highlight under, text, strikethrough over; formulas and glyphs drawn.
fn draw_pieces(
    page: &mut String,
    fonts: &mut Fonts,
    p: &Para,
    l: &layout::PlacedLine,
    x0: f32,
    baseline: f32,
    bottom: f32,
    line_h: f32,
) {
    for (x, span, w) in &l.pieces {
        let x = x0 + x;
        if let Some(g) = span.glyph {
            draw_glyph(page, g, x, baseline, span_size(p, span), span.color);
            continue;
        }
        let text = span.text.trim_end_matches('\n');
        if text.is_empty() {
            continue;
        }
        if let Some(m) = &span.math {
            draw_math(page, fonts, m, x, baseline, p.size * MATH_INLINE, span.color);
            continue;
        }
        if span.mark {
            let _ = writeln!(
                page,
                "{} {x:.2} {:.2} {w:.2} {:.2} re f",
                color_op(MARK_BG, false),
                bottom + 1.0,
                line_h - 2.0
            );
        }
        let shown = fonts.show(span.font, text);
        let rise = if span.rise { p.size * 0.35 } else { 0.0 };
        let _ = writeln!(
            page,
            "BT /F{} {:.2} Tf {} {rise:.2} Ts {x:.2} {baseline:.2} Td {shown} ET",
            span.font.resource(),
            span_size(p, span),
            color_op(span.color, false)
        );
        if span.strike {
            let sy = baseline + p.size * 0.3;
            let _ = writeln!(page, "{} 0.7 w {x:.2} {sy:.2} m {:.2} {sy:.2} l S", color_op(span.color, true), x + w);
        }
    }
}

/// A glyph at `x` on the baseline, `size` its text's size: a task's box (filled and ticked
/// when done), a bullet, or an icon's outline, centred on the capitals.
fn draw_glyph(page: &mut String, g: layout::Glyph, x: f32, baseline: f32, size: f32, color: Rgb) {
    let side = size * 0.8;
    let (left, bottom) = (x + size * 0.05, baseline + size * 0.36 - side / 2.0);
    // (Its colours and line widths stay inside it.)
    page.push_str("q\n");
    match g {
        layout::Glyph::Task(done) => {
            let w = (size / 14.0).max(0.6);
            let box_color = LINK;
            let _ = writeln!(page, "{} {} {w:.2} w", color_op(box_color, false), color_op(box_color, true));
            if done {
                let _ = writeln!(page, "{left:.2} {bottom:.2} {side:.2} {side:.2} re f");
                let p = |fx: f32, fy: f32| (left + fx * side, bottom + (1.0 - fy) * side);
                let ((ax, ay), (bx, by), (cx, cy)) = (p(0.22, 0.52), p(0.42, 0.72), p(0.78, 0.30));
                let _ = writeln!(
                    page,
                    "1 1 1 RG {:.2} w 1 J 1 j {ax:.2} {ay:.2} m {bx:.2} {by:.2} l {cx:.2} {cy:.2} l S",
                    (size / 9.0).max(0.8)
                );
            } else {
                let _ = writeln!(page, "{left:.2} {bottom:.2} {side:.2} {side:.2} re S");
            }
        }
        layout::Glyph::Bullet => {
            // A dot at the middle of the lowercase letters, under the box's centre.
            let (cx, cy, r) = (left + side / 2.0, baseline + size * 0.27, (size * 0.16).max(1.0));
            let k = r * 0.5523;
            let _ = writeln!(
                page,
                "{} {:.2} {cy:.2} m {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c \
                 {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c f",
                color_op(LINK, false),
                cx + r,
                cx + r,
                cy + k,
                cx + k,
                cy + r,
                cy + r,
                cx - k,
                cy + r,
                cx - r,
                cy + k,
                cx - r,
                cx - r,
                cy - k,
                cx - k,
                cy - r,
                cy - r,
                cx + k,
                cy - r,
                cx + r,
                cy - k,
                cx + r,
            );
        }
        layout::Glyph::Icon(name) => {
            let d = crate::icons::path(name).unwrap_or("");
            let scale = side / 24.0;
            let _ = writeln!(page, "{} {:.2} w 1 J 1 j", color_op(color, true), (2.2 * scale).max(0.6));
            for (pts, closed) in crate::icons::outline(d) {
                // The grid's y goes down, the page's up.
                let at = |q: &crate::icons::Pt| (left + q.x * scale, bottom + side - q.y * scale);
                for (k, q) in pts.iter().enumerate() {
                    let (px, py) = at(q);
                    let _ = write!(page, "{px:.2} {py:.2} {} ", if k == 0 { "m" } else { "l" });
                }
                let _ = writeln!(page, "{}", if closed { "s" } else { "S" });
            }
        }
    }
    page.push_str("Q\n");
}

/// Each page's number, "n / N", centred `y` points over its foot.
fn number(pages: &mut [String], fonts: &mut Fonts, (pw, _): (f32, f32), y: f32, base: f32, serif: bool) {
    let n = pages.len();
    let face = FontKey::text(serif);
    for (i, page) in pages.iter_mut().enumerate() {
        let label = format!("{} / {n}", i + 1);
        let size = (base * 0.8).max(6.0);
        let w = fonts.width(face, &label, size);
        let hex = fonts.encode(face, &label);
        let _ = writeln!(
            page,
            "BT /F{} {size:.2} Tf {} 0 Ts {:.2} {:.2} Td <{hex}> Tj ET",
            face.resource(),
            color_op(MUTED, false),
            (pw - w) / 2.0,
            y
        );
    }
}

/// A stream object: `dict` (without its `/Length`) and the data deflated.
fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let packed = deflate(data);
    let mut obj = format!("<< /Length {} {dict}>>\nstream\n", packed.len()).into_bytes();
    obj.extend_from_slice(&packed);
    obj.extend_from_slice(b"\nendstream");
    obj
}

/// The file's objects, numbered from 1 in order: 1 the catalog, 2 the page tree, 3 the
/// document's information, then each font used (its file, descriptor, CID font, Unicode map
/// and Type 0 font), each picture (its alpha as a soft mask), each page and its content.
fn objects(opts: &Options, fonts: &Fonts, pictures: &[String], pages: &[String]) -> Vec<Vec<u8>> {
    let mut objects: Vec<Vec<u8>> = vec![Vec::new(), Vec::new(), Vec::new()];
    let title = opts.title.clone().unwrap_or_default();
    if let Some(info) = objects.get_mut(2) {
        *info = format!("<< /Title {} /Producer (Pyrite) /Creator (Pyrite) >>", pdf_text(&title)).into_bytes();
    }
    let font_refs: Vec<(usize, usize)> =
        fonts.fonts.iter().map(|(key, font)| (key.resource(), font_objects(&mut objects, *key, font))).collect();
    // The pictures: an RGB image each, its alpha as a soft mask.
    let mut picture_refs: Vec<(usize, usize)> = Vec::new();
    for (i, target) in pictures.iter().enumerate() {
        let Some(pic) = opts.pictures.get(target) else { continue };
        let image = |space: &str, extra: &str| {
            format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{space} /BitsPerComponent 8 /Filter /FlateDecode{extra} ",
                pic.width, pic.height
            )
        };
        let mut smask = String::new();
        if let Some(alpha) = &pic.alpha {
            objects.push(stream_last(&image("DeviceGray", ""), alpha));
            smask = format!(" /SMask {} 0 R", objects.len());
        }
        objects.push(stream_last(&image("DeviceRGB", &smask), &pic.rgb));
        picture_refs.push((i, objects.len()));
    }
    let mut resources = String::from("<< /Font << ");
    for (res, id) in &font_refs {
        let _ = write!(resources, "/F{res} {id} 0 R ");
    }
    resources.push_str(">> ");
    if !picture_refs.is_empty() {
        resources.push_str("/XObject << ");
        for (i, id) in &picture_refs {
            let _ = write!(resources, "/Im{i} {id} 0 R ");
        }
        resources.push_str(">> ");
    }
    resources.push_str(">>");
    let (pw, ph) = opts.page;
    let mut kids = Vec::new();
    for content in pages {
        objects.push(stream("/Filter /FlateDecode ", content.as_bytes()));
        let content_id = objects.len();
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources {resources} /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        kids.push(format!("{} 0 R", objects.len()));
    }
    if let Some(catalog) = objects.get_mut(0) {
        *catalog = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    }
    if let Some(tree) = objects.get_mut(1) {
        *tree = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    }
    objects
}

/// A stream object whose `/Length` comes last in its dictionary (the pictures' order).
fn stream_last(dict: &str, data: &[u8]) -> Vec<u8> {
    let packed = deflate(data);
    let mut obj = format!("<< {dict}/Length {} >>\nstream\n", packed.len()).into_bytes();
    obj.extend_from_slice(&packed);
    obj.extend_from_slice(b"\nendstream");
    obj
}

/// One font's objects: the font file (embedded whole), its descriptor, the CID font with the
/// widths of the glyphs used, the map back to Unicode (so text can be searched and copied),
/// and the Type 0 font the pages name. Returns the Type 0 font's object number.
fn font_objects(objects: &mut Vec<Vec<u8>>, key: FontKey, font: &fonts::Font) -> usize {
    let face = &font.face;
    let em = f32::from(face.units_per_em().max(1));
    let scale = |v: f32| (v * 1000.0 / em).round() as i64;
    let bbox = face.global_bounding_box();
    let data = key.data();
    let cff = key.cff();
    objects.push(if cff {
        stream("/Subtype /OpenType /Filter /FlateDecode ", data)
    } else {
        stream(&format!("/Length1 {} /Filter /FlateDecode ", data.len()), data)
    });
    let file_id = objects.len();
    // FixedPitch 1, Serif 2, Symbolic 4, Nonsymbolic 32, Italic 64.
    let flags = match key {
        FontKey::Mono | FontKey::MonoBold => 1 + 32,
        FontKey::Math => 4,
        FontKey::Serif | FontKey::SerifBold | FontKey::SerifItalic | FontKey::SerifBoldItalic => 2 + 32,
        _ => 32,
    } + if key.italic() { 64 } else { 0 };
    let file_key = if cff { "FontFile3" } else { "FontFile2" };
    let italic = if key.italic() { -12 } else { 0 };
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
    let desc_id = objects.len();
    let mut widths = String::new();
    for gid in font.used.keys() {
        let adv = f32::from(face.glyph_hor_advance(GlyphId(*gid)).unwrap_or(0));
        let _ = write!(widths, "{gid} [{}] ", scale(adv));
    }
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
    let cid_id = objects.len();
    objects.push(stream("/Filter /FlateDecode ", to_unicode(font).as_bytes()));
    let cmap_id = objects.len();
    objects.push(
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H /DescendantFonts [{cid_id} 0 R] /ToUnicode {cmap_id} 0 R >>",
            key.base_name()
        )
        .into_bytes(),
    );
    objects.len()
}

/// A font's ToUnicode map: each glyph used, the character it stands for.
fn to_unicode(font: &fonts::Font) -> String {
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
    cmap
}

/// The file: header, the objects, the cross-reference table (each object's offset), trailer.
fn file(objects: &[Vec<u8>]) -> Vec<u8> {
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
    out
}
