//! Text set by hand (the PDF export, a canvas's picture) the way the window shows it: a line's
//! pieces in the order Unicode's bidirectional algorithm gives ([`visual_runs`]), right-to-left
//! words shaped (Arabic letters joined, marks placed: [`shape`], by harfrust, the shaper egui
//! uses), and the Arabic font for what a face lacks ([`fonts::ARABIC`](crate::fonts::ARABIC)).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock};

use pyrite_model::line::Direction;
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

/// One glyph of a shaped text, in font units: its id, how far the pen goes after it, how far
/// it is moved from the pen, and the byte (in the text) of the character it comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// The glyph's number in its font.
    pub id: u16,
    /// How far the pen goes after it.
    pub advance: f32,
    /// How far right of the pen it is drawn (an Arabic mark sits on its letter this way).
    pub dx: f32,
    /// How far above the pen.
    pub dy: f32,
    /// The byte of its character in the text: the way back from what is drawn to what is written.
    pub cluster: usize,
}

/// Whether `text` holds a right-to-left character (Hebrew, Arabic…).
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL))
}

/// The shapers made so far, by font (their tables read once).
fn shapers() -> &'static Mutex<HashMap<usize, Arc<harfrust::ShaperData>>> {
    static SHAPERS: OnceLock<Mutex<HashMap<usize, Arc<harfrust::ShaperData>>>> = OnceLock::new();
    SHAPERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `text` shaped in the font `data`, going right to left when `rtl`: its glyphs in the order
/// they are drawn, from the left. `None` when the font can't be read.
pub fn shape(data: &'static [u8], text: &str, rtl: bool) -> Option<Vec<Glyph>> {
    let font = harfrust::FontRef::new(data).ok()?;
    let key = data.as_ptr() as usize;
    let made = shapers().lock().ok().and_then(|m| m.get(&key).cloned());
    let shaper_data = match made {
        Some(d) => d,
        None => {
            let d = Arc::new(harfrust::ShaperData::new(&font));
            if let Ok(mut m) = shapers().lock() {
                m.insert(key, Arc::clone(&d));
            }
            d
        }
    };
    let shaper = shaper_data.shaper(&font).build();
    let mut buffer = harfrust::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    buffer.set_direction(if rtl { harfrust::Direction::RightToLeft } else { harfrust::Direction::LeftToRight });
    let out = shaper.shape(buffer, harfrust::ShapeOptions::new());
    Some(
        out.glyph_infos()
            .iter()
            .zip(out.glyph_positions())
            .map(|(info, pos)| Glyph {
                id: u16::try_from(info.glyph_id).unwrap_or(0),
                advance: pos.x_advance as f32,
                dx: pos.x_offset as f32,
                dy: pos.y_offset as f32,
                cluster: info.cluster as usize,
            })
            .collect(),
    )
}

/// The runs of `line` (a paragraph going `base`, or its first strong character's way when
/// `None`) in the order they show, from the left: each one's bytes and whether it goes right
/// to left.
pub fn visual_runs(line: &str, base: Option<Direction>) -> Vec<(Range<usize>, bool)> {
    if line.is_empty() {
        return Vec::new();
    }
    let level = base.map(|d| if d == Direction::Rtl { Level::rtl() } else { Level::ltr() });
    let info = BidiInfo::new(line, level);
    let Some(para) = info.paragraphs.first() else { return vec![(0..line.len(), false)] };
    let (levels, runs) = info.visual_runs(para, para.range.clone());
    runs.into_iter().map(|r| (r.clone(), levels.get(r.start).is_some_and(|l| l.is_rtl()))).collect()
}

/// The way a paragraph goes: its first strong character's, else `fallback`.
pub fn direction(text: &str, fallback: Direction) -> Direction {
    pyrite_model::line::direction(text).unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hebrew_line_shows_from_the_right_with_its_latin_word_in_place() {
        let line = "שלום Pyrite עולם";
        let runs = visual_runs(line, None);
        let shown: Vec<(&str, bool)> = runs.iter().map(|(r, rtl)| (line.get(r.clone()).unwrap_or(""), *rtl)).collect();
        assert_eq!(shown, [(" עולם", true), ("Pyrite", false), ("שלום ", true)]);
        assert_eq!(runs.first().map(|r| r.1), Some(true), "the paragraph starts at the right");
    }

    #[test]
    fn arabic_letters_take_their_joined_forms() {
        let font = crate::fonts::ARABIC;
        // Two joined "ب" are narrower than two alone (their forms join), and drawn from the
        // left: the last one first.
        let width = |g: &[Glyph]| g.iter().map(|x| x.advance).sum::<f32>();
        let alone = shape(font, "ب", true).unwrap_or_default();
        let joined = shape(font, "بب", true).unwrap_or_default();
        assert!(width(&joined) < 2.0 * width(&alone) - 1.0, "{alone:?} {joined:?}");
        assert_eq!(joined.first().map(|g| g.cluster), Some("ب".len()));
        assert!(has_rtl("abc ب") && !has_rtl("abc 123"));
    }
}
