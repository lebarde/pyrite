//! The bundled Liberation fonts: embedded whole, measured with their own advances, and the
//! glyphs a page uses recorded for the font's width and ToUnicode tables.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use pyrite_render::math;
use ttf_parser::{Face, GlyphId};

const SANS: &[u8] = include_bytes!("../../../../assets/fonts/LiberationSans-Regular.ttf");
const SANS_BOLD: &[u8] = include_bytes!("../../../../assets/fonts/LiberationSans-Bold.ttf");
const SANS_ITALIC: &[u8] = include_bytes!("../../../../assets/fonts/LiberationSans-Italic.ttf");
const SANS_BOLD_ITALIC: &[u8] = include_bytes!("../../../../assets/fonts/LiberationSans-BoldItalic.ttf");
const MONO: &[u8] = include_bytes!("../../../../assets/fonts/LiberationMono-Regular.ttf");
const MONO_BOLD: &[u8] = include_bytes!("../../../../assets/fonts/LiberationMono-Bold.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FontKey {
    Sans,
    SansBold,
    SansItalic,
    SansBoldItalic,
    Mono,
    MonoBold,
    Math,
}

impl FontKey {
    pub(super) fn of(bold: bool, italic: bool, mono: bool) -> FontKey {
        match (mono, bold, italic) {
            (true, true, _) => FontKey::MonoBold,
            (true, false, _) => FontKey::Mono,
            (false, true, true) => FontKey::SansBoldItalic,
            (false, true, false) => FontKey::SansBold,
            (false, false, true) => FontKey::SansItalic,
            (false, false, false) => FontKey::Sans,
        }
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
        text.chars().map(|c| self.glyph(k, c, size).1).sum()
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
