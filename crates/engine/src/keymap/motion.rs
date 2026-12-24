//! Motions: where a key takes the caret, from a position in the note. Shared by the keymaps:
//! Vim moves with them and its operators act up to them, Helix selects with them, Emacs's
//! chords run them.
//!
//! The note is seen as Vim sees it: each line a row of characters, the caret *on* a
//! character (the one after its position), a line's end a newline between two rows. Every
//! function here is pure and total: a motion that cannot go returns where it started.

use pyrite_model::{Document, Pos};

/// A motion, as a keymap names it.
#[allow(missing_docs)] // `big`: a word up to the next blank (`W`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// `h`: a character left, on the line.
    Left,
    /// `l`: a character right, on the line (up to the line's end for an operator).
    Right,
    /// `<BS>`: a character back, the line before's last at a line's start.
    Back,
    /// `<Space>`: a character on, the next line's first at a line's end.
    Forward,
    /// `k`: a line up, keeping the column.
    Up,
    /// `j`: a line down, keeping the column.
    Down,
    /// `+`, `<CR>`: the next line's first character that is not blank.
    NextLineStart,
    /// `-`: the line before's first character that is not blank.
    PrevLineStart,
    /// `w` (`W` when `big`): the next word's start.
    WordStart { big: bool },
    /// `e`, `E`: the end of the word (the next one's when already there).
    WordEnd { big: bool },
    /// `b`, `B`: the start of the word (the one before's when already there).
    WordBack { big: bool },
    /// `ge`, `gE`: the end of the word before.
    WordEndBack { big: bool },
    /// `0`, `<Home>`: the line's first character.
    LineStart,
    /// `^`: the line's first character that is not blank.
    FirstNonBlank,
    /// `$`, `<End>`: the line's last character (a count goes down `count - 1` lines).
    LineEnd,
    /// `gg`: the first line, or line `count`.
    FirstLine,
    /// `G`: the last line, or line `count`.
    LastLine,
    /// `f`, `F`, `t`, `T` and a character: to it, on the line.
    Find(Find),
    /// `;`: the last `f`, `F`, `t` or `T` again; `,` the other way (`reverse`).
    RepeatFind { reverse: bool },
    /// `%`: the bracket matching the one under the caret (or the first one after it on the line).
    MatchBracket,
    /// `{`: back to the blank line before the paragraph.
    ParagraphBack,
    /// `}`: on to the blank line after the paragraph.
    ParagraphForward,
    /// To a place the keymap found itself (a mark, a search's match), by characters or, for
    /// `lines`, as whole lines for an operator (`'a`).
    To { at: Pos, lines: bool },
}

/// `f`, `F`, `t` or `T` with its character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Find {
    /// The character looked for.
    pub ch: char,
    /// `f` and `t` look right, `F` and `T` left.
    pub forward: bool,
    /// `t` and `T` stop one character before it.
    pub till: bool,
}

/// How an operator takes the text up to a motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Up to the motion's place, without the character there (`w`, `h`, `0`).
    Exclusive,
    /// With the character there (`e`, `$`, `f`, `%`).
    Inclusive,
    /// Whole lines, from the caret's to the motion's (`j`, `k`, `gg`, `G`).
    Lines,
}

impl Motion {
    /// How an operator takes the text up to this motion.
    pub fn reach(self) -> Reach {
        use Motion::*;
        match self {
            Up | Down | NextLineStart | PrevLineStart | FirstLine | LastLine | To { lines: true, .. } => Reach::Lines,
            WordEnd { .. } | WordEndBack { .. } | LineEnd | MatchBracket => Reach::Inclusive,
            Find(f) => {
                if f.forward {
                    Reach::Inclusive
                } else {
                    Reach::Exclusive
                }
            }
            RepeatFind { .. } => Reach::Inclusive,
            _ => Reach::Exclusive,
        }
    }

    /// Whether the motion is a jump (`:help jump-motions`): the place it left is remembered
    /// (`''` goes back to it).
    pub fn jumps(self) -> bool {
        use Motion::*;
        matches!(self, FirstLine | LastLine | MatchBracket | ParagraphBack | ParagraphForward | To { .. })
    }

    /// Whether the motion keeps the column vertical motions go back to (`j`, `k`).
    pub fn keeps_column(self) -> bool {
        matches!(self, Motion::Up | Motion::Down)
    }
}

/// Where a motion lands, and the column vertical motions keep after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    /// The place.
    pub at: Pos,
    /// The column (in characters) `j` and `k` aim at; `usize::MAX` after `$`.
    pub column: usize,
}

/// What a motion needs besides the note and the caret.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    /// How many times (at least 1); `None` when no count was typed (`G` and `gg` differ then).
    pub count: Option<usize>,
    /// The column `j` and `k` aim at.
    pub column: Option<usize>,
    /// The last `f`, `F`, `t` or `T`, for `;` and `,`.
    pub last_find: Option<Find>,
    /// The motion is an operator's (`dl` reaches the line's end, `l` alone stops on the last
    /// character).
    pub operator: bool,
}

/// Where `motion` goes from `from`.
pub fn go(doc: &Document, from: Pos, motion: Motion, cx: Context) -> Landing {
    let n = cx.count.unwrap_or(1).max(1);
    let at = match motion {
        Motion::Up | Motion::Down => {
            let column = cx.column.unwrap_or_else(|| column_of(doc, from));
            let last = doc.blocks.len().saturating_sub(1);
            let line = if motion == Motion::Up {
                from.block.saturating_sub(n)
            } else {
                from.block.saturating_add(n).min(last)
            };
            return Landing { at: at_column(doc, line, column), column };
        }
        Motion::LineEnd => {
            let last = doc.blocks.len().saturating_sub(1);
            let line = from.block.saturating_add(n - 1).min(last);
            let end = if cx.operator { line_len(doc, line) } else { last_char(doc, line) };
            return Landing { at: Pos::new(line, end), column: usize::MAX };
        }
        Motion::Left => Pos::new(from.block, back_on_line(doc, from, n)),
        Motion::Right => {
            let limit = if cx.operator { line_len(doc, from.block) } else { last_char(doc, from.block) };
            Pos::new(from.block, forward_on_line(doc, from, n).min(limit))
        }
        Motion::Back => repeat(n, from, |p| doc.prev(p).map(|q| step_over_line_end(doc, q))),
        Motion::Forward => repeat(n, from, |p| {
            let next = doc.next(p)?;
            Some(if next.off == line_len(doc, next.block) && next.off > 0 { doc.next(next)? } else { next })
        }),
        Motion::NextLineStart => {
            first_non_blank(doc, from.block.saturating_add(n).min(doc.blocks.len().saturating_sub(1)))
        }
        Motion::PrevLineStart => first_non_blank(doc, from.block.saturating_sub(n)),
        Motion::WordStart { big } => repeat(n, from, |p| word_start_after(doc, p, big)),
        Motion::WordEnd { big } => repeat(n, from, |p| word_end_after(doc, p, big)),
        Motion::WordBack { big } => repeat(n, from, |p| word_start_before(doc, p, big)),
        Motion::WordEndBack { big } => repeat(n, from, |p| word_end_before(doc, p, big)),
        Motion::LineStart => Pos::new(from.block, 0),
        Motion::FirstNonBlank => first_non_blank(doc, from.block),
        Motion::FirstLine | Motion::LastLine => {
            let last = doc.blocks.len().saturating_sub(1);
            let line = match cx.count {
                Some(c) => c.saturating_sub(1).min(last),
                None if motion == Motion::FirstLine => 0,
                None => last,
            };
            first_non_blank(doc, line)
        }
        Motion::Find(f) => repeat(n, from, |p| find(doc, p, f)),
        Motion::RepeatFind { reverse } => match cx.last_find {
            Some(f) => {
                let f = if reverse { Find { forward: !f.forward, ..f } } else { f };
                // `;` after `t` steps past the character it stopped before.
                repeat(n, from, |p| find(doc, p, f).filter(|q| *q != p).or_else(|| find(doc, nudge(doc, p, f), f)))
            }
            None => from,
        },
        Motion::MatchBracket => match_bracket(doc, from).unwrap_or(from),
        Motion::ParagraphBack => repeat(n, from, |p| paragraph(doc, p, false)),
        Motion::ParagraphForward => repeat(n, from, |p| paragraph(doc, p, true)),
        Motion::To { at, lines } => {
            let at = doc.clamp(at);
            if lines { first_non_blank(doc, at.block) } else { at }
        }
    };
    Landing { at, column: column_of(doc, at) }
}

/// `step` applied `n` times, stopping where it can't go on.
fn repeat(n: usize, from: Pos, mut step: impl FnMut(Pos) -> Option<Pos>) -> Pos {
    let mut at = from;
    for _ in 0..n {
        match step(at) {
            Some(next) if next != at => at = next,
            _ => break,
        }
    }
    at
}

/// The text of line `b` (empty past the end).
pub fn line(doc: &Document, b: usize) -> &str {
    doc.block(b).map_or("", |blk| blk.text.as_str())
}

/// The length of line `b`, in bytes.
pub fn line_len(doc: &Document, b: usize) -> usize {
    line(doc, b).len()
}

/// Where line `b`'s last character starts (0 on an empty line): where the caret of normal
/// mode stops at the line's end.
pub fn last_char(doc: &Document, b: usize) -> usize {
    let text = line(doc, b);
    text.char_indices().next_back().map_or(0, |(i, _)| i)
}

/// The character the caret is on, if the line has one there.
pub fn char_at(doc: &Document, p: Pos) -> Option<char> {
    line(doc, p.block).get(p.off..)?.chars().next()
}

/// The position after the character at `p` (`p` at the line's end stays).
pub fn after_char(doc: &Document, p: Pos) -> Pos {
    Pos::new(p.block, p.off.saturating_add(char_at(doc, p).map_or(0, char::len_utf8)))
}

/// The line's first character that is not blank; on a blank line its last character, where
/// the caret of normal mode stops.
pub fn first_non_blank(doc: &Document, b: usize) -> Pos {
    let text = line(doc, b);
    let off = text.char_indices().find(|(_, c)| !c.is_whitespace()).map_or_else(|| last_char(doc, b), |(i, _)| i);
    Pos::new(b, off)
}

/// The caret's column, in characters from the line's start.
pub fn column_of(doc: &Document, p: Pos) -> usize {
    line(doc, p.block).get(..p.off).map_or(0, |s| s.chars().count())
}

/// The position at `column` characters on line `b`, or its last character.
pub fn at_column(doc: &Document, b: usize, column: usize) -> Pos {
    let text = line(doc, b);
    let off = text.char_indices().nth(column).map_or_else(|| last_char(doc, b), |(i, _)| i);
    Pos::new(b, off)
}

/// `n` characters left of `p` on its line.
fn back_on_line(doc: &Document, p: Pos, n: usize) -> usize {
    let before = line(doc, p.block).get(..p.off).unwrap_or("");
    before.char_indices().rev().take(n).last().map_or(p.off, |(i, _)| i)
}

/// `n` characters right of `p` on its line (up to its end).
fn forward_on_line(doc: &Document, p: Pos, n: usize) -> usize {
    let after = line(doc, p.block).get(p.off..).unwrap_or("");
    let moved: usize = after.chars().take(n).map(char::len_utf8).sum();
    p.off.saturating_add(moved)
}

/// A line's end, where `<BS>` lands, is no character: step to the last one.
fn step_over_line_end(doc: &Document, p: Pos) -> Pos {
    if p.off > 0 && p.off == line_len(doc, p.block) { Pos::new(p.block, last_char(doc, p.block)) } else { p }
}

/// What a character is, for words: Vim's small words are runs of letters, digits and `_`, or
/// runs of other marks; its big words are runs of anything but blanks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A space, a tab.
    Blank,
    /// A letter, a digit or `_`; anything but a blank, for big words.
    Word,
    /// Any other mark.
    Punct,
    /// An empty line: a word of its own for `w` and `b`.
    EmptyLine,
}

/// The class of the place `p`: its character's, a line's end is a blank (the newline), an
/// empty line its own.
pub fn class_at(doc: &Document, p: Pos, big: bool) -> Class {
    match char_at(doc, p) {
        Some(c) => class_of(c, big),
        None if line_len(doc, p.block) == 0 => Class::EmptyLine,
        None => Class::Blank,
    }
}

/// The class of `c`, for small words or `big` ones.
pub fn class_of(c: char, big: bool) -> Class {
    if c.is_whitespace() {
        Class::Blank
    } else if big || c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

/// `w`: past the rest of this word, then past blanks, to the next word's start (an empty
/// line is one). At the note's end, its last character.
fn word_start_after(doc: &Document, p: Pos, big: bool) -> Option<Pos> {
    let start = class_at(doc, p, big);
    let mut at = p;
    if matches!(start, Class::Word | Class::Punct) {
        while class_at(doc, at, big) == start {
            at = doc.next(at)?;
        }
    } else {
        at = doc.next(at)?;
    }
    while class_at(doc, at, big) == Class::Blank {
        match doc.next(at) {
            Some(next) => at = next,
            // The note ends in blanks: stop on its last character.
            None => return Some(Pos::new(at.block, last_char(doc, at.block))),
        }
    }
    Some(at)
}

/// `e`: at least one character on, past blanks (and empty lines), to the end of the word there.
fn word_end_after(doc: &Document, p: Pos, big: bool) -> Option<Pos> {
    let mut at = doc.next(p)?;
    while matches!(class_at(doc, at, big), Class::Blank | Class::EmptyLine) {
        at = doc.next(at)?;
    }
    let class = class_at(doc, at, big);
    while let Some(next) = doc.next(at).filter(|n| class_at(doc, *n, big) == class && n.block == at.block) {
        at = next;
    }
    Some(at)
}

/// `b`: at least one character back, past blanks (an empty line stops it), to the start of
/// the word there.
fn word_start_before(doc: &Document, p: Pos, big: bool) -> Option<Pos> {
    let mut at = doc.prev(p)?;
    while class_at(doc, at, big) == Class::Blank {
        at = doc.prev(at)?;
    }
    let class = class_at(doc, at, big);
    if class == Class::EmptyLine {
        return Some(at);
    }
    while let Some(prev) = doc.prev(at).filter(|q| class_at(doc, *q, big) == class && q.block == at.block) {
        at = prev;
    }
    Some(at)
}

/// `ge`: back out of this word, past blanks, to the end of the word before.
fn word_end_before(doc: &Document, p: Pos, big: bool) -> Option<Pos> {
    let class = class_at(doc, p, big);
    let mut at = p;
    if matches!(class, Class::Word | Class::Punct) {
        while class_at(doc, at, big) == class {
            at = doc.prev(at)?;
        }
    } else {
        at = doc.prev(at)?;
    }
    while class_at(doc, at, big) == Class::Blank {
        at = doc.prev(at)?;
    }
    Some(at)
}

/// The next `f`/`t` of `f.ch` on the line, from `p` (the character under the caret is not
/// looked at).
fn find(doc: &Document, p: Pos, f: Find) -> Option<Pos> {
    let text = line(doc, p.block);
    if f.forward {
        let start = p.off.saturating_add(char_at(doc, p).map_or(0, char::len_utf8));
        let (i, _) = text.get(start..)?.char_indices().find(|(_, c)| *c == f.ch)?;
        let hit = start.saturating_add(i);
        Some(if f.till {
            Pos::new(p.block, back_on_line(doc, Pos::new(p.block, hit), 1))
        } else {
            Pos::new(p.block, hit)
        })
    } else {
        let (i, c) = text.get(..p.off)?.char_indices().rev().find(|(_, c)| *c == f.ch)?;
        Some(if f.till { Pos::new(p.block, i.saturating_add(c.len_utf8())) } else { Pos::new(p.block, i) })
    }
}

/// `;` after `t`: the caret is just before the character; look from one further.
fn nudge(doc: &Document, p: Pos, f: Find) -> Pos {
    if !f.till {
        return p;
    }
    if f.forward { after_char(doc, p) } else { Pos::new(p.block, back_on_line(doc, p, 1)) }
}

const PAIRS: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}')];

/// `%`: the bracket under the caret, or the first after it on the line, and its match.
fn match_bracket(doc: &Document, from: Pos) -> Option<Pos> {
    let text = line(doc, from.block);
    let (i, c) = text.get(from.off..)?.char_indices().find(|(_, c)| PAIRS.iter().any(|(o, cl)| c == o || c == cl))?;
    let at = Pos::new(from.block, from.off.saturating_add(i));
    let (open, close) = PAIRS.iter().copied().find(|(o, cl)| c == *o || c == *cl)?;
    if c == open { scan_to(doc, at, open, close, true) } else { scan_to(doc, at, close, open, false) }
}

/// The most characters a bracket's match is looked for across (a big note answers at once).
const MAX_SCAN: usize = 1_000_000;

/// From the bracket `this` at `at`, the matching `other`, counting nested pairs.
pub(crate) fn scan_to(doc: &Document, at: Pos, this: char, other: char, forward: bool) -> Option<Pos> {
    let mut depth = 0usize;
    let mut p = at;
    for _ in 0..MAX_SCAN {
        p = if forward { doc.next(p)? } else { doc.prev(p)? };
        match char_at(doc, p) {
            Some(c) if c == this => depth = depth.saturating_add(1),
            Some(c) if c == other => {
                if depth == 0 {
                    return Some(p);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn blank_line(doc: &Document, b: usize) -> bool {
    line(doc, b).trim().is_empty()
}

/// `}` (`forward`) or `{`: past the blank lines here, past the paragraph, to the blank line
/// after (before) it, or the note's end (start).
fn paragraph(doc: &Document, p: Pos, forward: bool) -> Option<Pos> {
    let last = doc.blocks.len().saturating_sub(1);
    let mut b = p.block;
    let step = |b: usize| if forward { (b < last).then(|| b + 1) } else { b.checked_sub(1) };
    while blank_line(doc, b) {
        match step(b) {
            Some(n) => b = n,
            None => return Some(if forward { doc.end() } else { doc.start() }),
        }
    }
    while !blank_line(doc, b) {
        match step(b) {
            Some(n) => b = n,
            None => return Some(if forward { Pos::new(last, last_char(doc, last)) } else { doc.start() }),
        }
    }
    Some(Pos::new(b, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        Document::from_text(text).unwrap()
    }

    fn at(d: &Document, from: Pos, m: Motion, count: Option<usize>) -> Pos {
        go(d, from, m, Context { count, ..Context::default() }).at
    }

    #[test]
    fn words_small_and_big() {
        let d = doc("foo.bar baz  qux\n\n  end");
        let w = Motion::WordStart { big: false };
        let big = Motion::WordStart { big: true };
        assert_eq!(at(&d, Pos::new(0, 0), w, None), Pos::new(0, 3), "the dot is a word of its own");
        assert_eq!(at(&d, Pos::new(0, 0), big, None), Pos::new(0, 8));
        assert_eq!(at(&d, Pos::new(0, 8), w, Some(2)), Pos::new(1, 0), "an empty line is a word");
        assert_eq!(at(&d, Pos::new(1, 0), w, None), Pos::new(2, 2));
        assert_eq!(at(&d, Pos::new(2, 2), w, None), Pos::new(2, 4), "the note's last character");
        let e = Motion::WordEnd { big: false };
        assert_eq!(at(&d, Pos::new(0, 0), e, None), Pos::new(0, 2));
        assert_eq!(at(&d, Pos::new(0, 2), e, None), Pos::new(0, 3));
        assert_eq!(at(&d, Pos::new(0, 13), e, None), Pos::new(0, 15));
        assert_eq!(at(&d, Pos::new(0, 15), e, None), Pos::new(2, 4), "past the empty line");
        let b = Motion::WordBack { big: false };
        assert_eq!(at(&d, Pos::new(0, 9), b, None), Pos::new(0, 8));
        assert_eq!(at(&d, Pos::new(0, 8), b, None), Pos::new(0, 4));
        assert_eq!(at(&d, Pos::new(2, 2), b, None), Pos::new(1, 0));
        let ge = Motion::WordEndBack { big: false };
        assert_eq!(at(&d, Pos::new(0, 8), ge, None), Pos::new(0, 6));
    }

    #[test]
    fn lines_columns_and_ends() {
        let d = doc("  héllo\nab\n\nlonger line");
        let down = go(&d, Pos::new(0, 6), Motion::Down, Context::default());
        assert_eq!(down.at, Pos::new(1, 1), "the column is past the short line: its last character");
        assert_eq!(down.column, 5);
        let cx = Context { column: Some(down.column), ..Context::default() };
        assert_eq!(go(&d, down.at, Motion::Down, Context { count: Some(2), ..cx }).at, Pos::new(3, 5));
        assert_eq!(at(&d, Pos::new(0, 5), Motion::FirstNonBlank, None), Pos::new(0, 2));
        assert_eq!(at(&d, Pos::new(0, 0), Motion::LineEnd, None), Pos::new(0, 7));
        let op = Context { operator: true, ..Context::default() };
        assert_eq!(go(&d, Pos::new(0, 0), Motion::LineEnd, op).at, Pos::new(0, 8), "an operator reaches the end");
        assert_eq!(at(&d, Pos::new(1, 0), Motion::Right, Some(5)), Pos::new(1, 1));
        assert_eq!(at(&d, Pos::new(0, 5), Motion::Left, Some(9)), Pos::new(0, 0));
        assert_eq!(at(&d, Pos::new(3, 4), Motion::FirstLine, None), Pos::new(0, 2));
        assert_eq!(at(&d, Pos::new(0, 4), Motion::LastLine, None), Pos::new(3, 0));
        assert_eq!(at(&d, Pos::new(0, 4), Motion::LastLine, Some(2)), Pos::new(1, 0));
        assert_eq!(at(&d, Pos::new(1, 1), Motion::Forward, None), Pos::new(2, 0));
        assert_eq!(at(&d, Pos::new(2, 0), Motion::Back, None), Pos::new(1, 1));
    }

    #[test]
    fn finds_brackets_and_paragraphs() {
        let d = doc("a(b[c]d)e f\n\npara\ngraph\n\nlast");
        let f = |ch, forward, till| Motion::Find(Find { ch, forward, till });
        assert_eq!(at(&d, Pos::new(0, 0), f('d', true, false), None), Pos::new(0, 6));
        assert_eq!(at(&d, Pos::new(0, 0), f('d', true, true), None), Pos::new(0, 5));
        assert_eq!(at(&d, Pos::new(0, 6), f('b', false, false), None), Pos::new(0, 2));
        assert_eq!(at(&d, Pos::new(0, 6), f('b', false, true), None), Pos::new(0, 3));
        assert_eq!(at(&d, Pos::new(0, 0), f('z', true, false), None), Pos::new(0, 0), "not on the line: no move");
        let cx = Context { last_find: Some(Find { ch: ' ', forward: true, till: true }), ..Context::default() };
        let first = go(&d, Pos::new(0, 0), f(' ', true, true), cx).at;
        assert_eq!(first, Pos::new(0, 8));
        assert_eq!(go(&d, first, Motion::RepeatFind { reverse: false }, cx).at, Pos::new(0, 8), "one space only");
        assert_eq!(at(&d, Pos::new(0, 0), Motion::MatchBracket, None), Pos::new(0, 7));
        assert_eq!(at(&d, Pos::new(0, 7), Motion::MatchBracket, None), Pos::new(0, 1));
        assert_eq!(at(&d, Pos::new(0, 3), Motion::MatchBracket, None), Pos::new(0, 5));
        assert_eq!(at(&d, Pos::new(2, 1), Motion::ParagraphForward, None), Pos::new(4, 0));
        assert_eq!(at(&d, Pos::new(4, 0), Motion::ParagraphForward, None), Pos::new(5, 3));
        assert_eq!(at(&d, Pos::new(3, 2), Motion::ParagraphBack, None), Pos::new(1, 0));
        assert_eq!(at(&d, Pos::new(0, 3), Motion::ParagraphBack, None), Pos::new(0, 0));
    }
}
