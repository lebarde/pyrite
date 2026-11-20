//! The bundled fonts: Libertinus Serif for the text and Libertinus Sans for the headings by
//! default (a book's look, after Linux Libertine and Biolinum: owner's request, 2026-11-03),
//! Liberation Sans when asked, Liberation Mono for code, STIX Two Math for formulas. Embedded
//! whole, measured with their own advances, and the glyphs a page uses recorded for the font's
//! width and ToUnicode tables.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use pyrite_render::math;
use ttf_parser::{Face, GlyphId};

use pyrite_render::fonts::{
    ARABIC, ARABIC_BOLD, MONO, MONO_BOLD, SANS, SANS_BOLD, SANS_BOLD_ITALIC, SANS_ITALIC, SERIF, SERIF_BOLD,
    SERIF_BOLD_ITALIC, SERIF_HEADING as HEADING, SERIF_ITALIC,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FontKey {
    Sans,
    SansBold,
    SansItalic,
    SansBoldItalic,
    Mono,
    MonoBold,
    Math,
    Serif,
    SerifBold,
    SerifItalic,
    SerifBoldItalic,
    /// The headings of a serif page (Libertinus Sans Bold).
    Heading,
    /// Arabic letters, which the other faces lack (Noto Sans Arabic).
    Arabic,
    ArabicBold,
}

impl FontKey {
    pub(super) fn of(bold: bool, italic: bool, mono: bool, serif: bool) -> FontKey {
        match (mono, serif, bold, italic) {
            (true, _, true, _) => FontKey::MonoBold,
            (true, _, false, _) => FontKey::Mono,
            (false, true, true, true) => FontKey::SerifBoldItalic,
            (false, true, true, false) => FontKey::SerifBold,
            (false, true, false, true) => FontKey::SerifItalic,
            (false, true, false, false) => FontKey::Serif,
            (false, false, true, true) => FontKey::SansBoldItalic,
            (false, false, true, false) => FontKey::SansBold,
            (false, false, false, true) => FontKey::SansItalic,
            (false, false, false, false) => FontKey::Sans,
        }
    }
    /// The body text's face.
    pub(super) fn text(serif: bool) -> FontKey {
        if serif { FontKey::Serif } else { FontKey::Sans }
    }
    /// A title's or a heading's face.
    pub(super) fn heading(serif: bool) -> FontKey {
        if serif { FontKey::Heading } else { FontKey::SansBold }
    }
    /// Whether the font's outlines are CFF (OpenType `OTTO`), embedded as `FontFile3`.
    pub(super) fn cff(self) -> bool {
        self.data().starts_with(b"OTTO")
    }
    /// The Arabic face for letters this one lacks, of its weight.
    pub(super) fn arabic(self) -> FontKey {
        match self {
            FontKey::SansBold
            | FontKey::SansBoldItalic
            | FontKey::MonoBold
            | FontKey::SerifBold
            | FontKey::SerifBoldItalic
            | FontKey::Heading
            | FontKey::ArabicBold => FontKey::ArabicBold,
            _ => FontKey::Arabic,
        }
    }
    pub(super) fn italic(self) -> bool {
        matches!(self, FontKey::SansItalic | FontKey::SansBoldItalic | FontKey::SerifItalic | FontKey::SerifBoldItalic)
    }
    pub(super) fn data(self) -> &'static [u8] {
        match self {
            FontKey::Sans => SANS,
            FontKey::SansBold => SANS_BOLD,
            FontKey::SansItalic => SANS_ITALIC,
            FontKey::SansBoldItalic => SANS_BOLD_ITALIC,
            FontKey::Mono => MONO,
            FontKey::MonoBold => MONO_BOLD,
            FontKey::Math => math::FONT,
            FontKey::Serif => SERIF,
            FontKey::SerifBold => SERIF_BOLD,
            FontKey::SerifItalic => SERIF_ITALIC,
            FontKey::SerifBoldItalic => SERIF_BOLD_ITALIC,
            FontKey::Heading => HEADING,
            FontKey::Arabic => ARABIC,
            FontKey::ArabicBold => ARABIC_BOLD,
        }
    }
    pub(super) fn base_name(self) -> &'static str {
        match self {
            FontKey::Sans => "LiberationSans",
            FontKey::SansBold => "LiberationSans-Bold",
            FontKey::SansItalic => "LiberationSans-Italic",
            FontKey::SansBoldItalic => "LiberationSans-BoldItalic",
            FontKey::Mono => "LiberationMono",
            FontKey::MonoBold => "LiberationMono-Bold",
            FontKey::Math => "STIXTwoMath-Regular",
            FontKey::Serif => "LibertinusSerif-Regular",
            FontKey::SerifBold => "LibertinusSerif-Bold",
            FontKey::SerifItalic => "LibertinusSerif-Italic",
            FontKey::SerifBoldItalic => "LibertinusSerif-BoldItalic",
            FontKey::Heading => "LibertinusSans-Bold",
            FontKey::Arabic => "NotoSansArabic-Regular",
            FontKey::ArabicBold => "NotoSansArabic-Bold",
        }
    }
    pub(super) fn resource(self) -> usize {
        self as usize
    }
}

/// A font in use: its parsed face and the glyphs the document used (for the widths and the
/// ToUnicode map).
pub(super) struct Font {
    pub(super) face: Face<'static>,
    pub(super) used: BTreeMap<u16, char>,
}

pub(super) struct Fonts {
    pub(super) fonts: BTreeMap<FontKey, Font>,
}

impl Fonts {
    pub(super) fn new() -> Fonts {
        Fonts { fonts: BTreeMap::new() }
    }

    pub(super) fn get(&mut self, k: FontKey) -> Option<&mut Font> {
        if let std::collections::btree_map::Entry::Vacant(e) = self.fonts.entry(k) {
            let face = Face::parse(k.data(), 0).ok()?;
            e.insert(Font { face, used: BTreeMap::new() });
        }
        self.fonts.get_mut(&k)
    }

    /// The glyph for `c` (with a stand-in for what the font lacks) and its advance in points.
    pub(super) fn glyph(&mut self, k: FontKey, c: char, size: f32) -> (u16, f32) {
        let Some(f) = self.get(k) else { return (0, 0.0) };
        let gid = f.face.glyph_index(c).or_else(|| f.face.glyph_index('?')).unwrap_or(GlyphId(0));
        let em = f32::from(f.face.units_per_em().max(1));
        let adv = f32::from(f.face.glyph_hor_advance(gid).unwrap_or(0)) * size / em;
        (gid.0, adv)
    }

    pub(super) fn width(&mut self, k: FontKey, text: &str, size: f32) -> f32 {
        match self.shaped(k, text) {
            Some((glyphs, em)) => glyphs.iter().map(|g| g.advance).sum::<f32>() * size / em,
            None => text.chars().map(|c| self.glyph(k, c, size).1).sum(),
        }
    }

    /// Whether face `k` draws `c`.
    fn has(&mut self, k: FontKey, c: char) -> bool {
        self.get(k).is_some_and(|f| f.face.glyph_index(c).is_some())
    }

    /// The face that draws `c` in a span set in `k`: `k`, else the Arabic face when it has it.
    pub(super) fn face_for(&mut self, k: FontKey, c: char) -> FontKey {
        if self.has(k, c) || !self.has(k.arabic(), c) { k } else { k.arabic() }
    }

    /// `text` in `k` shaped right to left, when it holds right-to-left letters (joined Arabic
    /// forms, marks placed; drawn from the left), with the face's units per em.
    fn shaped(&mut self, k: FontKey, text: &str) -> Option<(Vec<pyrite_render::shape::Glyph>, f32)> {
        if !pyrite_render::shape::has_rtl(text) {
            return None;
        }
        let em = f32::from(self.get(k)?.face.units_per_em().max(1));
        Some((pyrite_render::shape::shape(k.data(), text, true)?, em))
    }

    /// What writes `text` in `k`: `<…> Tj`, or for right-to-left text its shaped glyphs with
    /// their moves, `[…] TJ` (a glyph's shaped advance and offset differ from its own width).
    pub(super) fn show(&mut self, k: FontKey, text: &str) -> String {
        let Some((glyphs, em)) = self.shaped(k, text) else { return format!("<{}> Tj", self.encode(k, text)) };
        let mut out = String::from("[");
        for g in &glyphs {
            let ch = text.get(g.cluster..).and_then(|t| t.chars().next()).unwrap_or(' ');
            let own = match self.fonts.get_mut(&k) {
                Some(f) => {
                    f.used.entry(g.id).or_insert(ch);
                    f32::from(f.face.glyph_hor_advance(GlyphId(g.id)).unwrap_or(0))
                }
                None => 0.0,
            };
            // TJ's numbers move back by a thousandth of the size each: to the offset, then
            // from it to where the shaped advance ends.
            let before = -g.dx * 1000.0 / em;
            let after = -(g.advance - own - g.dx) * 1000.0 / em;
            if before.abs() > 0.01 {
                let _ = write!(out, "{before:.1} ");
            }
            let _ = write!(out, "<{:04X}> ", g.id);
            if after.abs() > 0.01 {
                let _ = write!(out, "{after:.1} ");
            }
        }
        out.push_str("] TJ");
        out
    }

    /// The hex string of `text`'s glyphs, recording them as used.
    pub(super) fn encode(&mut self, k: FontKey, text: &str) -> String {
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
