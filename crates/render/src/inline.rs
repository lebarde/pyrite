//! Inline Markdown, as Obsidian writes it: emphasis (`**`, `*`, `__`, `_`, CommonMark's
//! delimiter rules), `~~strike~~`, `==highlight==`, `` `code` ``, `$math$`, `%%comments%%`,
//! `[[wikilinks|alias]]`, `![[embeds]]`, `[links](url)`, `<autolinks>`, bare URLs, `#tags`,
//! `[^footnotes]` and `\` escapes.
//!
//! The output is a list of [`Mark`]s: byte ranges of the line with what they are. Nothing is
//! removed or rewritten; markers (the syntax characters) are marks too, so a painter can show,
//! dim or hide them. Ranges are always at character boundaries.

use std::ops::Range;

/// What a range of the line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    // Wrappers, outermost first (the order of nesting in the style path).
    /// `[[Note]]`
    WikiLink,
    /// `![[picture.png]]`
    Embed,
    /// `[text](address)`, `<address>`, or an address alone.
    Link,
    /// `**bold**`
    Strong,
    /// `*italic*`
    Em,
    /// `~~struck through~~`
    Del,
    /// `==highlighted==`
    Highlight,
    // Leaves.
    /// `` `code` ``
    Code,
    /// `$x^2$`
    Math,
    /// `%%not shown%%`
    Comment,
    /// `#tag`
    Tag,
    /// `[^1]`
    Footnote,
    /// The address of a link, hidden when the link is rendered.
    Url,
    /// The `\\` that takes the next character for itself.
    Escape,
    /// Syntax characters: `**`, `[[`, `](`, `%%`…
    Marker,
}

/// Obsidian 1.14's highlight colours: one of these emoji right after a highlight's opening
/// `==` (`==🔵words==`) gives it its colour; it is syntax, hidden with the `==`. By name, the
/// name being the colour's class on the `mark` node.
pub const HIGHLIGHT_COLORS: &[(char, &str)] =
    &[('🔵', "blue"), ('🟢', "green"), ('🟡', "yellow"), ('🔴', "red"), ('🟠', "orange"), ('🟣', "purple")];

/// The colour a highlight's content starting at `at` gives itself: its place in
/// [`HIGHLIGHT_COLORS`], and the emoji's length in bytes.
pub fn highlight_color(text: &str, at: usize) -> Option<(usize, usize)> {
    let c = text.get(at..)?.chars().next()?;
    HIGHLIGHT_COLORS.iter().position(|(e, _)| *e == c).map(|i| (i, c.len_utf8()))
}

/// What a piece of the line is. Where several cover the same bytes, the order of [`Kind`] says which
/// is the outer node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Its bytes in the line.
    pub range: Range<usize>,
    /// What it is.
    pub kind: Kind,
}

/// A link found in the line: the whole source range and where it points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    /// From its first character of syntax to its last.
    pub range: Range<usize>,
    /// Where it points, as written, its alias left out.
    pub target: String,
    /// A wiki link, an embed or a link.
    pub kind: Kind,
}

/// Everything found in a run of inline text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    /// What the line is made of.
    pub marks: Vec<Mark>,
    /// Where it leads.
    pub links: Vec<LinkSpan>,
}

const MAX_DEPTH: usize = 4;
/// Lines longer than this are not parsed for inline syntax (they render as plain text).
pub const MAX_INLINE_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug)]
struct Delim {
    ch: u8,
    /// Unused characters of the run: `[start, start + len)`.
    start: usize,
    len: usize,
    orig_len: usize,
    can_open: bool,
    can_close: bool,
}

fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_alphanumeric() && !c.is_whitespace() && !c.is_control())
}

fn prev_char(text: &str, at: usize) -> Option<char> {
    text.get(..at)?.chars().next_back()
}

fn next_char(text: &str, at: usize) -> Option<char> {
    text.get(at..)?.chars().next()
}

/// Parse the inline syntax of `text[range]`. Offsets in the result are offsets into `text`.
pub fn parse(text: &str, range: Range<usize>) -> Inline {
    let mut out = Inline::default();
    if range.end.saturating_sub(range.start) > MAX_INLINE_BYTES || text.get(range.clone()).is_none() {
        return out;
    }
    parse_into(text, range, 0, &mut out);
    out.marks.sort_by_key(|m| (m.range.start, m.range.end));
    out
}

fn push(out: &mut Inline, kind: Kind, start: usize, end: usize) {
    if end > start {
        out.marks.push(Mark { range: start..end, kind });
    }
}

/// Byte index (in `text`) of `pat` at or after `from`, before `end`.
fn find(text: &str, from: usize, end: usize, pat: &str) -> Option<usize> {
    text.get(from..end)?.find(pat).map(|i| i.saturating_add(from))
}

/// A run of inline text being read, left to right. Each reader below gets the position of what
/// it may recognize, and answers where to go on, or `None` if it isn't what it looks like: the
/// character is then plain text.
struct Scan<'a> {
    text: &'a str,
    start: usize,
    end: usize,
    depth: usize,
    out: &'a mut Inline,
    /// The emphasis delimiters met: they pair up at the end ([`emphasis`]).
    delims: Vec<Delim>,
}

fn parse_into(text: &str, range: Range<usize>, depth: usize, out: &mut Inline) {
    let mut scan = Scan { text, start: range.start, end: range.end, depth, out, delims: Vec::new() };
    let mut i = range.start;
    while i < scan.end {
        let Some(c) = next_char(text, i) else { break };
        let next = scan.at(c, i);
        i = next.unwrap_or_else(|| i.saturating_add(c.len_utf8()));
    }
    emphasis(text, &mut scan.delims, scan.out);
}

impl Scan<'_> {
    /// What starts with `c` at `i`, by the character that announces it.
    fn at(&mut self, c: char, i: usize) -> Option<usize> {
        let rest = self.text.get(i..self.end).unwrap_or("");
        let after_space = prev_char(self.text, i).is_none_or(char::is_whitespace) || i == self.start;
        match c {
            '\\' => self.escape(i),
            '`' => Some(self.code_span(i, rest)),
            '$' => Some(self.math(i, rest)),
            '%' if rest.starts_with("%%") => self.comment(i),
            '!' | '[' if rest.starts_with("[[") || rest.starts_with("![[") => self.wikilink(i, c == '!'),
            '[' | '!' if rest.starts_with('[') || rest.starts_with("![") => {
                markdown_link(self.text, i, self.end, c == '!', self.depth, self.out)
            }
            '<' => self.autolink(i),
            'h' | 'w' if after_space && is_url(rest) => Some(self.bare_url(i, rest)),
            '#' if after_space => self.tag(i, rest),
            '*' | '_' | '~' | '=' => Some(self.delimiter(c as u8, i, rest)),
            _ => None,
        }
    }

    /// `\*`: a backslash before punctuation.
    fn escape(&mut self, i: usize) -> Option<usize> {
        let n = next_char(self.text, i.saturating_add(1)).filter(char::is_ascii_punctuation)?;
        push(self.out, Kind::Escape, i, i.saturating_add(1));
        Some(i.saturating_add(1).saturating_add(n.len_utf8()))
    }

    /// `` `code` ``: closed by a run of as many backticks; unclosed, the run is plain text.
    fn code_span(&mut self, i: usize, rest: &str) -> usize {
        let n = rest.bytes().take_while(|b| *b == b'`').count();
        let fence = rest.get(..n).unwrap_or("`");
        let mut j = i.saturating_add(n);
        let mut closed = None;
        while let Some(k) = find(self.text, j, self.end, fence) {
            let run = self.text.get(k..self.end).map_or(0, |r| r.bytes().take_while(|b| *b == b'`').count());
            if run == n {
                closed = Some(k);
                break;
            }
            j = k.saturating_add(run);
        }
        let Some(k) = closed else { return i.saturating_add(n) };
        push(self.out, Kind::Marker, i, i.saturating_add(n));
        push(self.out, Kind::Code, i.saturating_add(n), k);
        push(self.out, Kind::Marker, k, k.saturating_add(n));
        k.saturating_add(n)
    }

    /// `$x$` and `$$x$$`: no space inside the fences, and a `$` before a digit doesn't close
    /// (`$5 and $6` is about money).
    fn math(&mut self, i: usize, rest: &str) -> usize {
        let n = if rest.starts_with("$$") { 2 } else { 1 };
        let open_end = i.saturating_add(n);
        if !next_char(self.text, open_end).is_some_and(|c| !c.is_whitespace()) {
            return open_end;
        }
        let fence = if n == 2 { "$$" } else { "$" };
        let mut j = open_end;
        while let Some(k) = find(self.text, j, self.end, fence) {
            let before_ok = prev_char(self.text, k).is_some_and(|c| !c.is_whitespace()) && k > open_end;
            let after_ok = n == 2 || next_char(self.text, k.saturating_add(1)).is_none_or(|c| !c.is_ascii_digit());
            if before_ok && after_ok {
                push(self.out, Kind::Marker, i, open_end);
                push(self.out, Kind::Math, open_end, k);
                push(self.out, Kind::Marker, k, k.saturating_add(n));
                return k.saturating_add(n);
            }
            j = k.saturating_add(1);
        }
        open_end
    }

    /// `%%hidden%%`.
    fn comment(&mut self, i: usize) -> Option<usize> {
        let k = find(self.text, i.saturating_add(2), self.end, "%%")?;
        push(self.out, Kind::Marker, i, i.saturating_add(2));
        push(self.out, Kind::Comment, i.saturating_add(2), k);
        push(self.out, Kind::Marker, k, k.saturating_add(2));
        Some(k.saturating_add(2))
    }

    /// `[[Note]]`, `[[Note|shown]]`, `![[embed]]`.
    fn wikilink(&mut self, i: usize, embed: bool) -> Option<usize> {
        let inner_start = i.saturating_add(if embed { 3 } else { 2 });
        let k = find(self.text, inner_start, self.end, "]]").filter(|k| *k > inner_start)?;
        let inner = self.text.get(inner_start..k).filter(|inner| !inner.contains("[["))?;
        let kind = if embed { Kind::Embed } else { Kind::WikiLink };
        let close = k.saturating_add(2);
        push(self.out, kind, i, close);
        push(self.out, Kind::Marker, i, inner_start);
        let (target, shown_from) = match inner.find('|') {
            Some(bar) => (inner.get(..bar).unwrap_or(""), inner_start.saturating_add(bar).saturating_add(1)),
            None => (inner, inner_start),
        };
        push(self.out, Kind::Marker, inner_start, shown_from);
        push(self.out, Kind::Marker, k, close);
        // In a table the alias bar is escaped: `[[Note\\|alias]]`.
        let target = target.strip_suffix('\\').unwrap_or(target).trim();
        self.out.links.push(LinkSpan { range: i..close, target: target.to_string(), kind });
        Some(close)
    }

    /// `<https://example.org>`.
    fn autolink(&mut self, i: usize) -> Option<usize> {
        let k = find(self.text, i, self.end, ">")?;
        let inner = self.text.get(i.saturating_add(1)..k)?;
        if !is_url(inner) || inner.contains(char::is_whitespace) {
            return None;
        }
        let close = k.saturating_add(1);
        push(self.out, Kind::Link, i, close);
        push(self.out, Kind::Marker, i, i.saturating_add(1));
        push(self.out, Kind::Marker, k, close);
        self.out.links.push(LinkSpan { range: i..close, target: inner.to_string(), kind: Kind::Link });
        Some(close)
    }

    /// A web address in the text: up to a space, without the punctuation that ends a sentence.
    fn bare_url(&mut self, i: usize, rest: &str) -> usize {
        let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let url = rest.get(..len).unwrap_or("");
        let url = url.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']);
        let k = i.saturating_add(url.len());
        push(self.out, Kind::Link, i, k);
        self.out.links.push(LinkSpan { range: i..k, target: url.to_string(), kind: Kind::Link });
        k
    }

    /// `#tag`, but not `#123`.
    fn tag(&mut self, i: usize, rest: &str) -> Option<usize> {
        let body: usize = rest
            .chars()
            .skip(1)
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
            .map(char::len_utf8)
            .sum();
        let tag = rest.get(1..body.saturating_add(1)).unwrap_or("");
        if tag.is_empty() || tag.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let k = i.saturating_add(1).saturating_add(body);
        push(self.out, Kind::Tag, i, k);
        Some(k)
    }

    /// A run of `*`, `_`, `~` or `=`, kept for [`emphasis`] if it can open or close something.
    fn delimiter(&mut self, ch: u8, i: usize, rest: &str) -> usize {
        let n = rest.bytes().take_while(|b| *b == ch).count();
        let before = prev_char(self.text, i);
        let after = next_char(self.text, i.saturating_add(n));
        let (open, close) = flanking(before, after);
        let (can_open, can_close) = match ch {
            b'_' => (open && (!close || before.is_some_and(is_punct)), close && (!open || after.is_some_and(is_punct))),
            b'~' | b'=' if n != 2 => (false, false),
            _ => (open, close),
        };
        if can_open || can_close {
            self.delims.push(Delim { ch, start: i, len: n, orig_len: n, can_open, can_close });
        }
        i.saturating_add(n)
    }
}

/// Left- and right-flanking, from the characters around a delimiter run (CommonMark 6.2).
fn flanking(before: Option<char>, after: Option<char>) -> (bool, bool) {
    let ws = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let punct = |c: Option<char>| c.is_some_and(is_punct);
    let left = !ws(after) && (!punct(after) || ws(before) || punct(before));
    let right = !ws(before) && (!punct(before) || ws(after) || punct(after));
    (left, right)
}

/// Match openers and closers (CommonMark's "process emphasis", with the rule of three).
fn emphasis(text: &str, delims: &mut [Delim], out: &mut Inline) {
    for ci in 0..delims.len() {
        while let Some(closer) = delims.get(ci).copied() {
            if !closer.can_close || closer.len == 0 {
                break;
            }
            let opener = (0..ci).rev().find(|&oi| {
                delims.get(oi).is_some_and(|o| {
                    o.ch == closer.ch && o.can_open && o.len > 0 && {
                        let odd = (o.can_close || closer.can_open)
                            && (o.orig_len.saturating_add(closer.orig_len)) % 3 == 0
                            && !(o.orig_len % 3 == 0 && closer.orig_len % 3 == 0);
                        !(matches!(o.ch, b'*' | b'_') && odd)
                    }
                })
            });
            let Some(oi) = opener else { break };
            let Some(o) = delims.get(oi).copied() else { break };
            let used = if matches!(closer.ch, b'~' | b'=') || (o.len >= 2 && closer.len >= 2) { 2 } else { 1 };
            let kind = match (closer.ch, used) {
                (b'~', _) => Kind::Del,
                (b'=', _) => Kind::Highlight,
                (_, 2) => Kind::Strong,
                _ => Kind::Em,
            };
            let open_end = o.start.saturating_add(o.len);
            let open_start = open_end.saturating_sub(used);
            let close_start = closer.start;
            let close_end = close_start.saturating_add(used);
            // A highlight's colour is syntax too, with its opening `==`.
            let color =
                if kind == Kind::Highlight { highlight_color(text, open_end).map_or(0, |(_, len)| len) } else { 0 };
            // (Alone, the emoji is the content: it shows.)
            let color = if open_end.saturating_add(color) < close_start { color } else { 0 };
            push(out, Kind::Marker, open_start, open_end.saturating_add(color));
            push(out, kind, open_start, close_end);
            push(out, Kind::Marker, close_start, close_end);
            if let Some(d) = delims.get_mut(oi) {
                d.len = d.len.saturating_sub(used);
            }
            for d in delims.iter_mut().take(ci).skip(oi.saturating_add(1)) {
                d.len = 0;
            }
            if let Some(d) = delims.get_mut(ci) {
                d.start = d.start.saturating_add(used);
                d.len = d.len.saturating_sub(used);
            }
        }
    }
}

fn is_url(s: &str) -> bool {
    let lower = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("www.")
}

/// `[text](url)` or `![alt](url)` at `i`; returns the offset after it.
fn markdown_link(text: &str, i: usize, end: usize, image: bool, depth: usize, out: &mut Inline) -> Option<usize> {
    let open = if image { 2 } else { 1 };
    let text_start = i.saturating_add(open);
    // The `]` that balances the `[`.
    let mut level = 1usize;
    let mut close = None;
    let mut j = text_start;
    while j < end {
        let c = next_char(text, j)?;
        match c {
            '\\' => j = j.saturating_add(1),
            '[' => level = level.saturating_add(1),
            ']' => {
                level = level.saturating_sub(1);
                if level == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
        j = j.saturating_add(next_char(text, j).map_or(1, char::len_utf8));
    }
    let close = close?;
    let paren = close.saturating_add(1);
    if next_char(text, paren) != Some('(') {
        // `[^1]` is a footnote reference.
        let label = text.get(text_start..close)?;
        if !image && label.starts_with('^') && label.len() > 1 && !label.contains(char::is_whitespace) {
            push(out, Kind::Footnote, i, paren);
            // `[^` and `]` are syntax: the label shows.
            push(out, Kind::Marker, i, text_start.saturating_add(1));
            push(out, Kind::Marker, close, paren);
            return Some(paren);
        }
        return None;
    }
    let mut level = 1usize;
    let mut k = paren.saturating_add(1);
    let mut url_end = None;
    while k < end {
        let c = next_char(text, k)?;
        match c {
            '(' => level = level.saturating_add(1),
            ')' => {
                level = level.saturating_sub(1);
                if level == 0 {
                    url_end = Some(k);
                    break;
                }
            }
            _ => {}
        }
        k = k.saturating_add(c.len_utf8());
    }
    let url_end = url_end?;
    let url = text.get(paren.saturating_add(1)..url_end)?.trim();
    let after = url_end.saturating_add(1);
    let kind = if image { Kind::Embed } else { Kind::Link };
    push(out, kind, i, after);
    push(out, Kind::Marker, i, text_start);
    push(out, Kind::Marker, close, paren.saturating_add(1));
    push(out, Kind::Url, paren.saturating_add(1), url_end);
    push(out, Kind::Marker, url_end, after);
    let target = url.split_whitespace().next().unwrap_or("").trim_matches(['<', '>']).to_string();
    out.links.push(LinkSpan { range: i..after, target, kind });
    if depth < MAX_DEPTH {
        parse_into(text, text_start..close, depth.saturating_add(1), out);
    }
    Some(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// `kind` ranges as text, for readable assertions.
    fn spans(text: &str, kind: Kind) -> Vec<&str> {
        parse(text, 0..text.len())
            .marks
            .iter()
            .filter(|m| m.kind == kind)
            .filter_map(|m| text.get(m.range.clone()))
            .collect()
    }

    #[test]
    fn emphasis_follows_commonmark() {
        assert_eq!(spans("a **b** c", Kind::Strong), vec!["**b**"]);
        assert_eq!(spans("*a* and _b_", Kind::Em), vec!["*a*", "_b_"]);
        assert_eq!(spans("***both***", Kind::Strong), vec!["**both**"]);
        assert_eq!(spans("***both***", Kind::Em), vec!["***both***"]);
        assert_eq!(spans("**a *b* c**", Kind::Em), vec!["*b*"]);
        assert_eq!(spans("snake_case_name", Kind::Em), Vec::<&str>::new());
        assert_eq!(spans("2 * 3 * 4", Kind::Em), Vec::<&str>::new());
        assert_eq!(spans("**unclosed", Kind::Strong), Vec::<&str>::new());
        assert_eq!(spans("~~gone~~ ==lit== ~one~", Kind::Del), vec!["~~gone~~"]);
        assert_eq!(spans("~~gone~~ ==lit==", Kind::Highlight), vec!["==lit=="]);
        assert_eq!(spans("**b**", Kind::Marker), vec!["**", "**"]);
    }

    #[test]
    fn code_math_and_comments_are_opaque() {
        assert_eq!(spans("a `x **y**` b", Kind::Code), vec!["x **y**"]);
        assert_eq!(spans("a `x **y**` b", Kind::Strong), Vec::<&str>::new());
        assert_eq!(spans("``a`b``", Kind::Code), vec!["a`b"]);
        assert_eq!(spans("$x^2$ costs $5 and $6", Kind::Math), vec!["x^2"]);
        assert_eq!(spans("$$\\int$$", Kind::Math), vec!["\\int"]);
        assert_eq!(spans("see %%hidden%% text", Kind::Comment), vec!["hidden"]);
        assert_eq!(spans("\\*not em\\*", Kind::Em), Vec::<&str>::new());
        assert_eq!(spans("\\*not em\\*", Kind::Escape), vec!["\\", "\\"]);
    }

    #[test]
    fn links_tags_and_footnotes() {
        let t = "[[Note#Part|shown]] ![[img.png]] [site](https://x.org) <https://a.b> www.c.d, #tag/sub #123 a#no [^1]";
        let p = parse(t, 0..t.len());
        let targets: Vec<&str> = p.links.iter().map(|l| l.target.as_str()).collect();
        assert_eq!(targets, vec!["Note#Part", "img.png", "https://x.org", "https://a.b", "www.c.d"]);
        assert_eq!(spans(t, Kind::Tag), vec!["#tag/sub"]);
        assert_eq!(spans(t, Kind::Footnote), vec!["[^1]"]);
        assert_eq!(spans(t, Kind::Url), vec!["https://x.org"]);
        // An alias hides the target: `[[`, `Note#Part|` and `]]` are markers.
        assert_eq!(spans("[[a|b]]", Kind::Marker), vec!["[[", "a|", "]]"]);
        assert_eq!(spans("[**bold** link](u)", Kind::Strong), vec!["**bold**"]);
        let t = "| [[Kiwi\\|fuzzy]] |";
        assert_eq!(parse(t, 0..t.len()).links.first().map(|l| l.target.as_str()), Some("Kiwi"));
    }

    proptest! {
        /// Any line: no panic, every range inside the text and on character boundaries.
        #[test]
        fn hostile_lines_never_panic(text in "[a-zé *_~=`$%!\\[\\]()<>#^|\\\\:/.hw]{0,40}") {
            let p = parse(&text, 0..text.len());
            for m in &p.marks {
                prop_assert!(m.range.start <= m.range.end && m.range.end <= text.len());
                prop_assert!(text.is_char_boundary(m.range.start) && text.is_char_boundary(m.range.end));
            }
        }
    }
}
