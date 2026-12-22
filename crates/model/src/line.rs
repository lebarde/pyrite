//! What a Markdown source line is: its block kind and the length of its prefix (indent, list
//! marker, checkbox, heading hashes, quote mark).
//!
//! A block's text is its source line, verbatim (prefix included): the kind is *derived* from it
//! by [`classify`], and code fences by [`Document::reclassify`](crate::Document::reclassify),
//! which needs the lines before. Nothing here allocates or panics: lines come from files.

use crate::BlockKind;

/// The block kind of one line and where its content starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineInfo {
    /// What the line is.
    pub kind: BlockKind,
    /// Bytes of leading spaces and tabs.
    pub indent: usize,
    /// Bytes before the content: indent, marker and the single space after it.
    pub prefix_len: usize,
}

impl LineInfo {
    const fn normal() -> Self {
        LineInfo { kind: BlockKind::Normal, indent: 0, prefix_len: 0 }
    }
}

/// The direction a line is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right: Latin, Greek, Cyrillic, CJK…
    Ltr,
    /// Right to left: Arabic, Hebrew…
    Rtl,
}

/// The direction of a line, from its first strong character (Unicode's bidirectional
/// algorithm, rules P2 and P3, as a browser's `dir="auto"`); `None` when it has none (empty,
/// spaces, digits, punctuation): it goes the way of the line before ([`carried`]).
pub fn direction(line: &str) -> Option<Direction> {
    match unicode_bidi::get_base_direction(line) {
        unicode_bidi::Direction::Ltr => Some(Direction::Ltr),
        unicode_bidi::Direction::Rtl => Some(Direction::Rtl),
        unicode_bidi::Direction::Mixed => None,
    }
}

/// The way each of `lines` goes, from the first (Obsidian 1.15.1, observed): its own
/// ([`direction`]); a line without a strong character the way of the line before it, the
/// note's first ones left to right.
pub fn carried<'a>(lines: impl IntoIterator<Item = &'a str>) -> impl Iterator<Item = Direction> {
    lines.into_iter().scan(Direction::Ltr, |way, line| {
        if let Some(d) = direction(line) {
            *way = d;
        }
        Some(*way)
    })
}

/// Columns a tab counts for when indents are compared.
pub const TAB_COLUMNS: usize = 4;

/// Spaces and tabs at the start of `line`, in bytes.
pub fn indent_len(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ' || *b == b'\t').count()
}

/// The width of the indent at the start of `line`: a tab counts as [`TAB_COLUMNS`] spaces.
pub fn indent_columns(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ' || *b == b'\t').map(|b| if b == b'\t' { TAB_COLUMNS } else { 1 }).sum()
}

/// `true` if the byte at `i` is a space, a tab, or the end of the line.
fn space_or_end(b: &[u8], i: usize) -> bool {
    matches!(b.get(i), None | Some(b' ' | b'\t'))
}

/// The kind of a line outside a code fence (see [`fence_open`] for fences).
///
/// - Headings: up to three spaces, 1–6 `#`, then a space (`#tag` is not a heading).
/// - Quotes: `>` and an optional space.
/// - Lists, at any indent: `-`, `*` or `+`, or 1–9 digits and `.` or `)`, then a space; a
///   to-do item adds `[ ]`, `[x]` or `[X]` and a space (or the end of the line).
pub fn classify(line: &str) -> LineInfo {
    let b = line.as_bytes();
    let indent = indent_len(line);
    let at = |i: usize| b.get(indent.saturating_add(i)).copied();

    match at(0) {
        Some(b'#') if indent <= 3 => {
            let hashes = b.iter().skip(indent).take_while(|c| **c == b'#').count();
            let after = indent.saturating_add(hashes);
            if (1..=6).contains(&hashes) && matches!(b.get(after), Some(b' ' | b'\t')) {
                let kind = match hashes {
                    1 => BlockKind::Heading1,
                    2 => BlockKind::Heading2,
                    3 => BlockKind::Heading3,
                    4 => BlockKind::Heading4,
                    5 => BlockKind::Heading5,
                    _ => BlockKind::Heading6,
                };
                return LineInfo { kind, indent, prefix_len: after.saturating_add(1) };
            }
            LineInfo::normal()
        }
        Some(b'>') => {
            let mut len = indent.saturating_add(1);
            if matches!(b.get(len), Some(b' ')) {
                len = len.saturating_add(1);
            }
            LineInfo { kind: BlockKind::Quote, indent, prefix_len: len }
        }
        Some(b'-' | b'*' | b'+') if matches!(at(1), Some(b' ' | b'\t')) => {
            list_item(b, indent, indent.saturating_add(2), BlockKind::ListBullet)
        }
        Some(c) if c.is_ascii_digit() => {
            let digits = b.iter().skip(indent).take_while(|c| c.is_ascii_digit()).count();
            let after = indent.saturating_add(digits);
            if digits <= 9
                && matches!(b.get(after), Some(b'.' | b')'))
                && matches!(b.get(after.saturating_add(1)), Some(b' ' | b'\t'))
            {
                return list_item(b, indent, after.saturating_add(2), BlockKind::ListNumbered);
            }
            LineInfo::normal()
        }
        _ => LineInfo::normal(),
    }
}

/// A list item whose marker ends at `content`: a to-do item if a checkbox follows.
fn list_item(b: &[u8], indent: usize, content: usize, plain: BlockKind) -> LineInfo {
    let checkbox = (b.get(content), b.get(content.saturating_add(1)), b.get(content.saturating_add(2)));
    if let (Some(b'['), Some(mark), Some(b']')) = checkbox
        && space_or_end(b, content.saturating_add(3))
    {
        let checked = match mark {
            b' ' => Some(false),
            b'x' | b'X' => Some(true),
            _ => None,
        };
        if let Some(checked) = checked {
            let len = content.saturating_add(3).saturating_add(usize::from(b.len() > content.saturating_add(3)));
            return LineInfo { kind: BlockKind::ListTask { checked }, indent, prefix_len: len };
        }
    }
    LineInfo { kind: plain, indent, prefix_len: content }
}

/// An opening code fence: up to three spaces, then 3+ backticks or tildes. Returns the fence
/// character and its length (a closing fence needs the same character, at least as many).
pub fn fence_open(line: &str) -> Option<(u8, usize)> {
    let indent = indent_len(line);
    if indent > 3 {
        return None;
    }
    let b = line.as_bytes();
    let c = *b.get(indent)?;
    if c != b'`' && c != b'~' {
        return None;
    }
    let n = b.iter().skip(indent).take_while(|x| **x == c).count();
    if n < 3 {
        return None;
    }
    // A backtick fence's info string may not contain a backtick (CommonMark).
    let info = line.get(indent.saturating_add(n)..).unwrap_or("");
    if c == b'`' && info.contains('`') {
        return None;
    }
    Some((c, n))
}

/// Whether `line` closes a fence opened with `open`.
pub fn fence_closes(line: &str, open: (u8, usize)) -> bool {
    let indent = indent_len(line);
    if indent > 3 {
        return false;
    }
    let b = line.as_bytes();
    let n = b.iter().skip(indent).take_while(|x| **x == open.0).count();
    n >= open.1 && line.get(indent.saturating_add(n)..).is_some_and(|rest| rest.trim().is_empty())
}

/// A fenced code block: its lines from the opening fence to the closing one included (to the
/// end of the note when it is never closed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fence {
    /// The fence's lines, as block indices.
    pub lines: std::ops::Range<usize>,
    /// It has a closing fence (its last line).
    pub closed: bool,
}

impl Fence {
    /// The opening line.
    pub fn open(&self) -> usize {
        self.lines.start
    }

    /// The closing line, if any.
    pub fn close(&self) -> Option<usize> {
        self.closed.then(|| self.lines.end.saturating_sub(1))
    }

    /// The code: the lines between the fences.
    pub fn body(&self) -> std::ops::Range<usize> {
        let end = if self.closed { self.lines.end.saturating_sub(1) } else { self.lines.end };
        self.lines.start.saturating_add(1)..end.max(self.lines.start.saturating_add(1))
    }
}

/// The fenced code blocks of a note's lines, in order: the one place where an opening fence
/// is paired with the line that closes it ([`fence_open`], [`fence_closes`]). Every line of
/// a fence, both fences included, is a `CodeBlock` (`Document::reclassify`).
pub fn fences<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<Fence> {
    let mut out = Vec::new();
    let mut open: Option<(usize, (u8, usize))> = None;
    let mut n = 0usize;
    for (i, text) in lines.into_iter().enumerate() {
        n = i.saturating_add(1);
        match open {
            Some((start, fence)) => {
                if fence_closes(text, fence) {
                    out.push(Fence { lines: start..n, closed: true });
                    open = None;
                }
            }
            None => open = fence_open(text).map(|f| (i, f)),
        }
    }
    if let Some((start, _)) = open {
        out.push(Fence { lines: start..n, closed: false });
    }
    out
}

/// The canonical prefix of `kind` (what a command writes when it changes a line's kind).
/// `None` for a code block, which is delimited by fences instead.
pub const fn canonical_prefix(kind: BlockKind) -> Option<&'static str> {
    Some(match kind {
        BlockKind::Normal => "",
        BlockKind::Heading1 => "# ",
        BlockKind::Heading2 => "## ",
        BlockKind::Heading3 => "### ",
        BlockKind::Heading4 => "#### ",
        BlockKind::Heading5 => "##### ",
        BlockKind::Heading6 => "###### ",
        BlockKind::Quote => "> ",
        BlockKind::ListBullet => "- ",
        BlockKind::ListNumbered => "1. ",
        BlockKind::ListTask { checked: false } => "- [ ] ",
        BlockKind::ListTask { checked: true } => "- [x] ",
        BlockKind::CodeBlock => return None,
    })
}

/// Where the first word of `line` starts, past its Markdown marks: the indent, then every
/// prefix [`classify`] finds, nested ones included (`> - [ ] `: a to-do item in a quote), a
/// callout's `[!type]` and its fold sign, and the spaces after them. A line of a code fence
/// is not classified: see [`indent_len`]. A line of marks only gives its length.
pub fn text_start(line: &str) -> usize {
    let mut start = 0usize;
    // Each turn strips one prefix, at least a byte: the loop ends within the line's length.
    while let Some(rest) = line.get(start..) {
        let info = classify(rest);
        let mut step = info.prefix_len;
        if info.kind == BlockKind::Quote {
            step = step.saturating_add(rest.get(step..).map_or(0, callout_mark_len));
        }
        if step == 0 {
            break;
        }
        start = start.saturating_add(step);
    }
    let rest = line.get(start..).unwrap_or("");
    start.saturating_add(rest.len().saturating_sub(rest.trim_start().len()))
}

/// The length of a callout's mark at the start of a quote's content: `[!type]`, then `+` or
/// `-` (folded or not); 0 if it doesn't start one.
fn callout_mark_len(content: &str) -> usize {
    let Some(after) = content.strip_prefix("[!") else { return 0 };
    let Some(close) = after.find(']').filter(|i| *i > 0) else { return 0 };
    let mark = "[!".len().saturating_add(close).saturating_add(1);
    let fold = content.get(mark..).is_some_and(|r| r.starts_with(['+', '-']));
    mark.saturating_add(usize::from(fold))
}

/// The text of a heading's content: without closing `#`s or the spaces around it.
pub fn heading_title(content: &str) -> &str {
    content.trim().trim_end_matches('#').trim_end()
}

/// The headings of a note's text, outside code fences and its frontmatter.
pub fn heading_titles(text: &str) -> Vec<String> {
    let mut lines = text.lines().peekable();
    if lines.next_if(|l| l.trim_end() == "---").is_some() {
        lines.find(|l| l.trim_end() == "---");
    }
    let mut titles = Vec::new();
    let mut fence = None;
    for line in lines {
        match fence {
            Some(open) => {
                if fence_closes(line, open) {
                    fence = None;
                }
            }
            None => {
                fence = fence_open(line);
                let info = classify(line);
                if fence.is_none() && info.kind.heading_level().is_some() {
                    titles.push(heading_title(line.get(info.prefix_len..).unwrap_or("")).to_string());
                }
            }
        }
    }
    titles
}

/// A line cut after its quote marks: `> > - a` is `> > ` and `- a`. Four spaces before a `>`
/// make it code, not a quote.
pub fn split_quotes(line: &str) -> (&str, &str) {
    let mut at = 0usize;
    // Each turn takes a mark, at least a byte.
    while let Some(rest) = line.get(at..) {
        let info = classify(rest);
        if info.kind != BlockKind::Quote || info.indent > 3 {
            break;
        }
        at = at.saturating_add(info.prefix_len);
    }
    line.split_at_checked(at).unwrap_or(("", line))
}

/// Quote marks ([`split_quotes`]'s) without the innermost: `> > ` gives `> `, `> ` nothing;
/// `None` when there is none.
pub fn outer_quotes(quotes: &str) -> Option<&str> {
    quotes.rfind('>').and_then(|last| quotes.get(..last))
}

/// Bytes of an item's marks: its prefix, and the box of a task whose mark isn't Markdown's own
/// (`- [/] half done`), which [`classify`] reads as a plain item.
pub fn marks_len(line: &str) -> usize {
    let info = classify(line);
    let own_box = |rest: &str| {
        let mut c = rest.chars();
        (c.next() == Some('[') && c.next().is_some_and(|m| m != ']') && c.next() == Some(']'))
            .then_some(c.as_str())
            .filter(|after| after.is_empty() || after.starts_with(' '))
            .map(|after| rest.len().saturating_sub(after.len()).saturating_add(usize::from(!after.is_empty())))
    };
    let boxed = info.kind == BlockKind::ListBullet;
    let len = line.get(info.prefix_len..).filter(|_| boxed).and_then(own_box).unwrap_or(0);
    info.prefix_len.saturating_add(len)
}

/// The prefix that starts the line after `line` in its list or quote: the same quote marks,
/// indent and marker, the next number, an unchecked box. `None` for other kinds.
pub fn continuation(line: &str) -> Option<String> {
    next_marker(line, 1)
}

/// The same with the number kept: the prefix of a new item put before `line`.
pub fn same_marker(line: &str) -> Option<String> {
    next_marker(line, 0)
}

fn next_marker(line: &str, step: u64) -> Option<String> {
    let (quotes, item) = split_quotes(line);
    let info = classify(item);
    if !info.kind.is_list_item() {
        return (!quotes.is_empty()).then(|| quotes.to_string());
    }
    let indent = item.get(..info.indent)?;
    let rest = item.get(info.indent..)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let marker = match digits.parse::<u64>() {
        Ok(n) => format!("{}{}", n.saturating_add(step), rest.get(digits.len()..digits.len().saturating_add(1))?),
        Err(_) => rest.get(..1)?.to_string(),
    };
    let task = matches!(info.kind, BlockKind::ListTask { .. }) || marks_len(item) > info.prefix_len;
    Some(format!("{quotes}{indent}{marker} {}", if task { "[ ] " } else { "" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn kind(line: &str) -> BlockKind {
        classify(line).kind
    }

    #[test]
    fn a_line_goes_the_way_of_its_first_strong_character() {
        assert_eq!(direction("Hello שלום"), Some(Direction::Ltr));
        assert_eq!(direction("שלום Hello"), Some(Direction::Rtl));
        assert_eq!(direction("- [ ] مرحبا"), Some(Direction::Rtl), "Markdown's marks are neutral");
        assert_eq!(direction("## 42 مرحبا"), Some(Direction::Rtl), "digits are weak");
        assert_eq!(direction("123 ..."), None);
        assert_eq!(direction(""), None);
    }

    #[test]
    fn a_line_without_a_letter_goes_the_way_of_the_line_before() {
        use Direction::{Ltr, Rtl};
        let lines = ["123", "", "abc", "", "שלום", "", "- 12", "> 34", "#tag", "456"];
        let ways: Vec<Direction> = carried(lines).collect();
        assert_eq!(ways, [Ltr, Ltr, Ltr, Ltr, Rtl, Rtl, Rtl, Rtl, Ltr, Ltr]);
    }

    #[test]
    fn the_text_starts_past_every_mark() {
        let cases = [
            ("plain words", 0),
            ("   indented", 3),
            ("## Plan", 3),
            ("- item", 2),
            ("\t* item", 3),
            ("12. twelfth", 4),
            ("- [ ] to do", 6),
            ("- [x]  done", 7),
            ("> quoted", 2),
            ("> > - [ ] deep", 10),
            ("> [!note]- Title", 11),
            ("> [!tip] Title", 9),
            ("> [x] not a callout", 2),
            ("#tag first", 0),
            ("- ", 2),
            ("", 0),
        ];
        for (line, start) in cases {
            assert_eq!(text_start(line), start, "{line:?}");
        }
    }

    #[test]
    fn kinds_and_prefixes() {
        assert_eq!(classify("# Title"), LineInfo { kind: BlockKind::Heading1, indent: 0, prefix_len: 2 });
        assert_eq!(kind("###### six"), BlockKind::Heading6);
        assert_eq!(kind("####### seven"), BlockKind::Normal);
        assert_eq!(kind("#tag"), BlockKind::Normal);
        assert_eq!(kind("    # indented code"), BlockKind::Normal);
        assert_eq!(classify(">quote").prefix_len, 1);
        assert_eq!(classify("> quote").prefix_len, 2);
        assert_eq!(classify("  - nested"), LineInfo { kind: BlockKind::ListBullet, indent: 2, prefix_len: 4 });
        assert_eq!(kind("+ plus"), BlockKind::ListBullet);
        assert_eq!(kind("-no space"), BlockKind::Normal);
        assert_eq!(kind("---"), BlockKind::Normal);
        assert_eq!(classify("12) twelve").prefix_len, 4);
        assert_eq!(kind("1.5 litres"), BlockKind::Normal);
        assert_eq!(
            classify("- [ ] todo"),
            LineInfo { kind: BlockKind::ListTask { checked: false }, indent: 0, prefix_len: 6 }
        );
        assert_eq!(kind("* [X] done"), BlockKind::ListTask { checked: true });
        assert_eq!(classify("- [ ]").prefix_len, 5);
        assert_eq!(kind("- [?] other"), BlockKind::ListBullet);
        assert_eq!(kind("- [link](url)"), BlockKind::ListBullet);
    }

    #[test]
    fn fences() {
        assert_eq!(fence_open("```rust"), Some((b'`', 3)));
        assert_eq!(fence_open("~~~~"), Some((b'~', 4)));
        assert_eq!(fence_open("``inline``"), None);
        assert_eq!(fence_open("``` a`b"), None);
        assert!(fence_closes("````", (b'`', 3)));
        assert!(!fence_closes("``", (b'`', 3)));
        assert!(!fence_closes("~~~", (b'`', 3)));
        assert!(!fence_closes("``` rust", (b'`', 3)));
        let lines = ["a", "```rust", "x", "````", "b", "~~~", "```", "y"];
        let f = super::fences(lines);
        assert_eq!(f, vec![Fence { lines: 1..4, closed: true }, Fence { lines: 5..8, closed: false }]);
        assert_eq!((f[0].open(), f[0].close(), f[0].body()), (1, Some(3), 2..3));
        assert_eq!((f[1].close(), f[1].body()), (None, 6..8));
    }

    #[test]
    fn continuations() {
        assert_eq!(continuation("- a").as_deref(), Some("- "));
        assert_eq!(continuation("  * a").as_deref(), Some("  * "));
        assert_eq!(continuation("9. a").as_deref(), Some("10. "));
        assert_eq!(continuation("3) a").as_deref(), Some("4) "));
        assert_eq!(continuation("- [x] done").as_deref(), Some("- [ ] "));
        assert_eq!(continuation("- [/] half").as_deref(), Some("- [ ] "), "a theme's own mark too");
        assert_eq!(continuation("> q").as_deref(), Some("> "));
        assert_eq!(continuation("> > 1. q").as_deref(), Some("> > 2. "));
        assert_eq!(same_marker("\t3) a").as_deref(), Some("\t3) "));
        assert_eq!(continuation("# h"), None);
        assert_eq!(continuation("text"), None);
    }

    proptest! {
        /// Any line: no panic, and the prefix ends at a character boundary inside the line.
        #[test]
        fn hostile_lines_never_panic(line in "[ \\t#>*+\\-0-9.)\\[\\]!xX`~é a]{0,24}") {
            let info = classify(&line);
            prop_assert!(info.prefix_len <= line.len());
            prop_assert!(line.is_char_boundary(info.prefix_len));
            prop_assert!(info.indent <= info.prefix_len);
            let _ = fence_open(&line);
            let _ = continuation(&line);
            let start = text_start(&line);
            prop_assert!(start <= line.len() && line.is_char_boundary(start));
        }
    }
}
