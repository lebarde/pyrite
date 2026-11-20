//! The order a line's characters are given to egui in, so that it shows them as Unicode's
//! bidirectional algorithm (UAX #9) places them.
//!
//! egui shapes text (harfrust joins Arabic letters) but doesn't reorder it: it puts the pieces
//! it is given one after the other from the left, and a piece in a right-to-left script comes
//! out turned around (harfrust shapes it right to left). So a line is given in [`Unit`]s, in
//! their order on screen from the left: a word of Arabic or Hebrew letters as it is written
//! (egui turns it), anything else between right-to-left words one cluster at a time, mirrored
//! (`(` shows as `)`), and Arabic digits inside left-to-right text turned in advance (egui
//! turns them back). No egui type here: this is the algorithm, tested on its own.

use std::ops::Range;

use pyrite_engine::model::line::Direction;
use unicode_bidi::{BidiClass, Level, ParagraphBidiInfo, bidi_class};

/// One piece of a line given to egui as a section of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    /// Its characters (indices in the paragraph), in the order given to egui.
    pub(crate) chars: Vec<usize>,
    /// egui shows it right to left (harfrust shapes a right-to-left script's run turned
    /// around): the first character given comes out rightmost.
    pub(crate) turned: bool,
}

/// The right-to-left scripts harfrust tells apart: a run of one is shaped as a whole; letters
/// of two of them side by side are two runs (two fonts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Hebrew,
    Arabic,
    /// Syriac, Thaana, N'Ko and the historic scripts.
    Other,
}

/// The right-to-left script of a character, by its Unicode block: harfrust guesses a run's
/// direction from the first character of a script (not a common one: punctuation, digits).
fn script(c: char) -> Option<Script> {
    match u32::from(c) {
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => Some(Script::Hebrew),
        // Common to several scripts though in the Arabic blocks: the comma, the semicolon, the
        // letter mark, the question mark, the tatweel, the end of ayah, the zero-width no-break
        // space.
        0x060C | 0x061B | 0x061C | 0x061F | 0x0640 | 0x06DD | 0x08E2 | 0xFEFF => None,
        0x0600..=0x06FF
        | 0x0750..=0x077F
        | 0x0870..=0x08FF
        | 0xFB50..=0xFDFF
        | 0xFE70..=0xFEFE
        | 0x10E60..=0x10E7F
        | 0x1EE00..=0x1EEFF => Some(Script::Arabic),
        0x0700..=0x074F | 0x0780..=0x086F | 0x10800..=0x10FFF | 0x1E800..=0x1EDFF | 0x1EF00..=0x1EFFF => {
            Some(Script::Other)
        }
        _ => None,
    }
}

/// Whether text has a character written right to left: only such text needs reordering.
pub(crate) fn has_rtl(text: &str) -> bool {
    // Every right-to-left character is at U+0590 or after: its first byte is 0xD6 or more.
    text.bytes().any(|b| b >= 0xD6) && text.chars().any(|c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL))
}

/// A character that belongs to the one before it: a combining mark (vowel points, Arabic
/// harakat), a joiner.
pub(crate) fn is_mark(c: char) -> bool {
    matches!(bidi_class(c), BidiClass::NSM | BidiClass::BN)
}

/// Shaped right to left with the right-to-left letters around it: a letter, or a sign of
/// those scripts (the Arabic question mark, the tatweel).
pub(super) fn joins(c: char) -> bool {
    script(c).is_some() || matches!(bidi_class(c), BidiClass::R | BidiClass::AL)
}

/// One paragraph (no line break inside) and its characters' embedding levels.
pub(crate) struct Paragraph<'a> {
    text: &'a str,
    info: ParagraphBidiInfo<'a>,
    /// Each character's byte offset in `text`.
    starts: Vec<usize>,
}

impl<'a> Paragraph<'a> {
    /// `text`, its direction taken from its first strong character, else `fallback`.
    #[cfg(test)]
    pub(crate) fn auto(text: &'a str, fallback: Direction) -> Paragraph<'a> {
        Paragraph::new(text, pyrite_engine::model::line::direction(text).unwrap_or(fallback))
    }

    /// `text`, going `way`.
    pub(crate) fn new(text: &'a str, way: Direction) -> Paragraph<'a> {
        let level = match way {
            Direction::Ltr => Level::ltr(),
            Direction::Rtl => Level::rtl(),
        };
        Paragraph {
            text,
            info: ParagraphBidiInfo::new(text, Some(level)),
            starts: text.char_indices().map(|(i, _)| i).collect(),
        }
    }

    /// The paragraph goes right to left (its rows start at the right).
    pub(crate) fn rtl(&self) -> bool {
        self.info.paragraph_level.is_rtl()
    }

    /// Its number of characters.
    pub(crate) fn len(&self) -> usize {
        self.starts.len()
    }

    /// Character `i`.
    pub(crate) fn char(&self, i: usize) -> char {
        self.byte(i).and_then(|b| self.text.get(b..)).and_then(|t| t.chars().next()).unwrap_or(' ')
    }

    fn byte(&self, i: usize) -> Option<usize> {
        if i == self.starts.len() { Some(self.text.len()) } else { self.starts.get(i).copied() }
    }

    /// The character at byte `b` (the one it is in).
    fn char_at(&self, b: usize) -> usize {
        self.starts.partition_point(|s| *s <= b).saturating_sub(1)
    }

    /// The units of the paragraph's characters `chars` shown as one line, from the left; and
    /// whether each of them is shown right to left (its level, the line's trailing spaces at
    /// the paragraph's).
    pub(crate) fn line(&self, chars: Range<usize>) -> (Vec<Unit>, Vec<bool>) {
        let (Some(a), Some(b)) = (self.byte(chars.start), self.byte(chars.end)) else {
            return (Vec::new(), Vec::new());
        };
        if a >= b {
            return (Vec::new(), Vec::new());
        }
        let (levels, runs) = self.info.visual_runs(a..b);
        let rtl = chars.clone().map(|i| self.byte(i).and_then(|b| levels.get(b)).is_some_and(|l| l.is_rtl())).collect();
        let mut units = Vec::new();
        for run in runs {
            let odd = levels.get(run.start).is_some_and(|l| l.is_rtl());
            let first = self.char_at(run.start);
            let end = if run.end >= self.text.len() { self.len() } else { self.char_at(run.end) };
            units.extend(self.units(first..end, odd));
        }
        (units, rtl)
    }

    /// Characters `chars` (one level run) cut into clusters: a character and the marks after it.
    fn clusters(&self, chars: Range<usize>) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for i in chars {
            match out.last_mut() {
                Some(last) if is_mark(self.char(i)) => last.end = i.saturating_add(1),
                _ => out.push(i..i.saturating_add(1)),
            }
        }
        out
    }

    /// The units of one level run, from the left: `odd`, it goes right to left.
    fn units(&self, chars: Range<usize>, odd: bool) -> Vec<Unit> {
        let clusters = self.clusters(chars);
        let base = |k: usize| clusters.get(k).map_or(' ', |r| self.char(r.start));
        let mut out = Vec::new();
        let mut i = 0;
        while i < clusters.len() {
            let first = base(i);
            let mut j = i.saturating_add(1);
            if joins(first) {
                // Right-to-left letters shaped together: a word, as long as the script stays.
                let mut kind = script(first);
                while j < clusters.len()
                    && joins(base(j))
                    && script(base(j)).is_none_or(|s| kind.is_none_or(|k| k == s))
                {
                    kind = kind.or(script(base(j)));
                    j = j.saturating_add(1);
                }
            } else if !odd {
                // Left-to-right text: as egui lays it out.
                while j < clusters.len() && !joins(base(j)) {
                    j = j.saturating_add(1);
                }
            }
            // Between right-to-left words, a cluster at a time.
            let part = clusters.get(i..j).unwrap_or(&[]);
            let turned = part.iter().flat_map(Clone::clone).any(|k| script(self.char(k)).is_some());
            // egui turns the unit around or not; the unit is given so that it comes out the
            // way its level says.
            let chars: Vec<usize> = if turned == odd {
                part.iter().flat_map(Clone::clone).collect()
            } else {
                part.iter().rev().flat_map(Clone::clone).collect()
            };
            out.push(Unit { chars, turned });
            i = j;
        }
        if odd {
            out.reverse();
        }
        out
    }

    /// Character `i` as given to egui: mirrored when it is shown right to left in a unit egui
    /// doesn't turn (harfrust mirrors those it turns itself).
    pub(crate) fn given(&self, i: usize, rtl: bool, turned: bool) -> char {
        let c = self.char(i);
        if rtl && !turned { unicode_bidi_mirroring::get_mirrored(c).unwrap_or(c) } else { c }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line as egui shows it, from the left: each unit's characters given, turned around
    /// when egui turns it, mirrored as given.
    fn shown(text: &str, fallback: Direction) -> String {
        let p = Paragraph::auto(text, fallback);
        let (units, rtl) = p.line(0..p.len());
        let mut out = String::new();
        for u in units {
            let mut s: Vec<char> =
                u.chars.iter().map(|i| p.given(*i, rtl.get(*i).copied().unwrap_or(false), u.turned)).collect();
            if u.turned {
                s.reverse();
            }
            out.extend(s);
        }
        out
    }

    #[test]
    fn left_to_right_text_is_given_as_it_is() {
        assert_eq!(shown("Hello, world", Direction::Ltr), "Hello, world");
        assert!(!has_rtl("Hello, world") && !has_rtl("Ελληνικά, Кириллица, 日本語"));
        assert!(has_rtl("a שלום") && has_rtl("مرحبا"));
    }

    #[test]
    fn hebrew_words_go_from_the_right() {
        // Letters stand for themselves: "אב גד" is written א, ב, space, ג, ד; on screen the first
        // word is at the right, each word read from the right.
        assert_eq!(shown("אב גד", Direction::Ltr), "דג בא");
        let p = Paragraph::auto("אב גד", Direction::Ltr);
        assert!(p.rtl());
        let (units, _) = p.line(0..p.len());
        // The second word first (leftmost), given as written and turned by egui.
        assert_eq!(units.first(), Some(&Unit { chars: vec![3, 4], turned: true }));
    }

    #[test]
    fn left_to_right_words_keep_their_order_inside_right_to_left_text() {
        assert_eq!(shown("אב Pyrite 2 גד", Direction::Ltr), "דג Pyrite 2 בא");
        assert_eq!(shown("Pyrite אב גד!", Direction::Ltr), "Pyrite דג בא!");
    }

    #[test]
    fn brackets_are_mirrored_in_right_to_left_text() {
        // The bracket opens on the right: it shows as `)` there.
        assert_eq!(shown("אב (גד)", Direction::Ltr), "(דג) בא");
    }

    #[test]
    fn arabic_digits_keep_their_order() {
        // Arabic-Indic digits are in Arabic's script: egui would turn them around.
        assert_eq!(shown("عدد ١٢٣", Direction::Ltr), "١٢٣ ددع");
        let p = Paragraph::auto("x ١٢٣", Direction::Ltr);
        let (units, _) = p.line(0..p.len());
        assert_eq!(units.last(), Some(&Unit { chars: vec![4, 3, 2], turned: true }), "given turned, turned back");
    }

    #[test]
    fn marks_stay_with_their_letter() {
        // A vowel point (U+05B8) after its letter.
        let p = Paragraph::auto("אָב", Direction::Ltr);
        let (units, _) = p.line(0..p.len());
        assert_eq!(units, vec![Unit { chars: vec![0, 1, 2], turned: true }]);
    }

    #[test]
    fn a_line_without_strong_characters_takes_the_fallback() {
        let p = Paragraph::auto("123 ...", Direction::Rtl);
        assert!(p.rtl());
        assert!(!Paragraph::auto("123 ...", Direction::Ltr).rtl());
    }

    #[test]
    fn lines_of_a_paragraph_are_ordered_each_on_its_own() {
        let p = Paragraph::auto("אב גד הו", Direction::Ltr);
        let (units, rtl) = p.line(3..p.len());
        assert_eq!(rtl, vec![true; 5]);
        let first: Vec<usize> = units.first().map(|u| u.chars.clone()).unwrap_or_default();
        assert_eq!(first, vec![6, 7], "the line's last word on its left");
    }
}
