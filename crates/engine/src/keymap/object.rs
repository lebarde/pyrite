//! Text objects: the range of a word, a quoted string, a bracketed group or a paragraph around
//! the caret, inside it or around it. Vim's operators take them (`diw`, `ca(`), its visual
//! mode selects them; Helix's `mi` and `ma` will be the same.

use pyrite_model::{Document, Pos};

use super::Span;
use super::motion::{self, Class, after_char, char_at, class_at, line, line_len};

/// What the object is.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    /// `w`, `W`: a word (big: up to blanks).
    Word { big: bool },
    /// `"`, `'`, `` ` ``: a quoted string, on the line.
    Quote(char),
    /// `(`, `[`, `{`, `<` (and `b`, `B`): a bracketed group, across lines.
    Bracket { open: char, close: char },
    /// `p`: a paragraph, by lines.
    Paragraph,
}

impl Object {
    /// The object a key names after `i` or `a`.
    pub fn named(c: char) -> Option<Object> {
        Some(match c {
            'w' => Object::Word { big: false },
            'W' => Object::Word { big: true },
            '"' | '\'' | '`' => Object::Quote(c),
            '(' | ')' | 'b' => Object::Bracket { open: '(', close: ')' },
            '[' | ']' => Object::Bracket { open: '[', close: ']' },
            '{' | '}' | 'B' => Object::Bracket { open: '{', close: '}' },
            '<' | '>' => Object::Bracket { open: '<', close: '>' },
            'p' => Object::Paragraph,
            _ => return None,
        })
    }
}

/// The object around `at`: `inner` (`i`) or with what surrounds it (`a`: the quotes, the
/// brackets, the blanks after a word or the blank lines after a paragraph). `None` when there
/// is none (no quotes on the line, no bracket around).
pub fn span(doc: &Document, at: Pos, object: Object, inner: bool) -> Option<Span> {
    match object {
        Object::Word { big } => Some(word(doc, at, big, inner)),
        Object::Quote(q) => quote(doc, at, q, inner),
        Object::Bracket { open, close } => bracket(doc, at, open, close, inner),
        Object::Paragraph => Some(paragraph(doc, at, inner)),
    }
}

/// The run of characters of the same class as the one under the caret, on its line.
fn run(doc: &Document, at: Pos, big: bool) -> (usize, usize) {
    let text = line(doc, at.block);
    let class = class_at(doc, at, big);
    let mut start = at.off;
    for (i, c) in text.get(..at.off).unwrap_or("").char_indices().rev() {
        if motion::class_of(c, big) != class {
            break;
        }
        start = i;
    }
    let mut end = at.off;
    for (i, c) in text.get(at.off..).unwrap_or("").char_indices() {
        if motion::class_of(c, big) != class {
            break;
        }
        end = at.off.saturating_add(i).saturating_add(c.len_utf8());
    }
    (start, end)
}

/// `iw`: the word (or the blanks) under the caret. `aw`: with the blanks after it, or, when
/// there are none, the blanks before it.
fn word(doc: &Document, at: Pos, big: bool, inner: bool) -> Span {
    let b = at.block;
    let (start, end) = run(doc, at, big);
    let span = |s, e| Span { start: Pos::new(b, s), end: Pos::new(b, e), lines: false };
    if inner || char_at(doc, at).is_none() {
        return span(start, end);
    }
    if class_at(doc, at, big) == Class::Blank {
        // On blanks, `aw` is the blanks and the word after them.
        let after = Pos::new(b, end);
        return if end < line_len(doc, b) { span(start, run(doc, after, big).1) } else { span(start, end) };
    }
    let after = Pos::new(b, end);
    if class_at(doc, after, big) == Class::Blank && end < line_len(doc, b) {
        return span(start, run(doc, after, big).1);
    }
    let before = line(doc, b).get(..start).unwrap_or("");
    let blank = before.len() - before.trim_end().len();
    span(start.saturating_sub(blank), end)
}

/// The quotes on the line pair up from its start; the pair around the caret (or the first
/// after it). `a"` takes the quotes and the blanks after them.
fn quote(doc: &Document, at: Pos, q: char, inner: bool) -> Option<Span> {
    let text = line(doc, at.block);
    let mut marks = Vec::new();
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if c == q && !escaped {
            marks.push(i);
        }
        escaped = c == '\\' && !escaped;
    }
    let pairs: Vec<(usize, usize)> = marks.as_chunks::<2>().0.iter().map(|[o, c]| (*o, *c)).collect();
    let (open, close) = pairs
        .iter()
        .copied()
        .find(|(o, c)| *o <= at.off && at.off <= *c)
        .or_else(|| pairs.iter().copied().find(|(o, _)| *o > at.off))?;
    let b = at.block;
    let quote_len = q.len_utf8();
    if inner {
        return Some(Span { start: Pos::new(b, open + quote_len), end: Pos::new(b, close), lines: false });
    }
    let end = close + quote_len;
    let rest = text.get(end..).unwrap_or("");
    let trailing = rest.len() - rest.trim_start().len();
    Some(Span { start: Pos::new(b, open), end: Pos::new(b, end + trailing), lines: false })
}

/// The innermost `open … close` around the caret (the caret on either bracket counts).
fn bracket(doc: &Document, at: Pos, open: char, close: char, inner: bool) -> Option<Span> {
    let start = match char_at(doc, at) {
        Some(c) if c == open => at,
        Some(c) if c == close => motion::scan_to(doc, at, close, open, false)?,
        _ => motion::scan_to(doc, at, close, open, false)?,
    };
    let end = motion::scan_to(doc, start, open, close, true)?;
    if inner {
        let mut from = after_char(doc, start);
        // A group whose brackets end and start lines takes the lines between, as Vim's does.
        if from.off == line_len(doc, from.block) && end.block > from.block {
            from = Pos::new(from.block + 1, 0);
        }
        Some(Span { start: from, end, lines: false })
    } else {
        Some(Span { start, end: after_char(doc, end), lines: false })
    }
}

/// `ip`: the lines of the paragraph (or of the blank lines) around the caret. `ap`: with the
/// blank lines after it, or before it at the note's end.
fn paragraph(doc: &Document, at: Pos, inner: bool) -> Span {
    let blank = |b: usize| line(doc, b).trim().is_empty();
    let last = doc.blocks.len().saturating_sub(1);
    let kind = blank(at.block);
    let mut first = at.block;
    while first > 0 && blank(first - 1) == kind {
        first -= 1;
    }
    let mut end = at.block;
    while end < last && blank(end + 1) == kind {
        end += 1;
    }
    if !inner {
        if end < last {
            end += 1;
            while end < last && blank(end + 1) != kind {
                end += 1;
            }
        } else {
            while first > 0 && blank(first - 1) != kind {
                first -= 1;
            }
        }
    }
    Span { start: Pos::new(first, 0), end: Pos::new(end, line_len(doc, end)), lines: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(doc: &Document, s: Span) -> String {
        doc.text_range(s.start, s.end).unwrap()
    }

    fn of(src: &str, at: Pos, key: char, inner: bool) -> Option<String> {
        let d = Document::from_text(src).unwrap();
        span(&d, at, Object::named(key).unwrap(), inner).map(|s| text(&d, s))
    }

    #[test]
    fn words_inner_and_around() {
        let src = "one two.three  four";
        assert_eq!(of(src, Pos::new(0, 5), 'w', true).as_deref(), Some("two"));
        assert_eq!(of(src, Pos::new(0, 5), 'w', false).as_deref(), Some(" two"), "a dot after: the blank before");
        assert_eq!(of(src, Pos::new(0, 1), 'w', false).as_deref(), Some("one "));
        assert_eq!(of(src, Pos::new(0, 5), 'W', true).as_deref(), Some("two.three"));
        assert_eq!(of(src, Pos::new(0, 5), 'W', false).as_deref(), Some("two.three  "));
        assert_eq!(
            of(src, Pos::new(0, 16), 'w', false).as_deref(),
            Some("  four"),
            "the last word takes the blanks before"
        );
        assert_eq!(of(src, Pos::new(0, 13), 'w', true).as_deref(), Some("  "));
    }

    #[test]
    fn quotes_and_brackets() {
        let src = r#"say "hi \"you\"" and 'x'"#;
        assert_eq!(of(src, Pos::new(0, 6), '"', true).as_deref(), Some(r#"hi \"you\""#));
        assert_eq!(of(src, Pos::new(0, 0), '"', false).as_deref(), Some(r#""hi \"you\"" "#), "the first pair after");
        assert_eq!(of(src, Pos::new(0, 0), '`', true), None);
        let src = "f(a, [b], (c))\n{\n  x\n}";
        assert_eq!(of(src, Pos::new(0, 3), '(', true).as_deref(), Some("a, [b], (c)"));
        assert_eq!(of(src, Pos::new(0, 11), 'b', false).as_deref(), Some("(c)"));
        assert_eq!(of(src, Pos::new(0, 1), ')', false).as_deref(), Some("(a, [b], (c))"), "on the bracket itself");
        assert_eq!(of(src, Pos::new(0, 6), '[', true).as_deref(), Some("b"));
        assert_eq!(of(src, Pos::new(2, 2), '{', true).as_deref(), Some("  x\n"));
        assert_eq!(of(src, Pos::new(0, 0), '{', true), None, "no group around");
    }

    #[test]
    fn paragraphs_by_lines() {
        let src = "a\nb\n\n\nc\nd";
        let d = Document::from_text(src).unwrap();
        let ip = span(&d, Pos::new(1, 0), Object::Paragraph, true).unwrap();
        assert_eq!((ip.start.block, ip.end.block, ip.lines), (0, 1, true));
        let ap = span(&d, Pos::new(1, 0), Object::Paragraph, false).unwrap();
        assert_eq!((ap.start.block, ap.end.block), (0, 3));
        let last = span(&d, Pos::new(5, 0), Object::Paragraph, false).unwrap();
        assert_eq!((last.start.block, last.end.block), (2, 5), "at the end: the blank lines before");
    }
}
