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
use layout::{Para, Role, Span, break_lines, para_of, span_size};
use pictures::{Picture, picture_embed};

pub use pictures::load_pictures;
pub use theme::Palette;

/// Most pages written (a hostile note can't make an endless file).
pub const MAX_PAGES: usize = 2000;

/// Page sizes in points.
pub const A4: (f32, f32) = (595.28, 841.89);
pub const LETTER: (f32, f32) = (612.0, 792.0);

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
