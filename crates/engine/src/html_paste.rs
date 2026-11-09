//! HTML from the clipboard, as Markdown: what a web page or an office suite puts there when
//! something is copied. A forgiving reader of the common tags, not an HTML parser: anything
//! else leaves its text behind, and tags closed out of order close what they enclose.

use pyrite_formats::percent_encode_path;

/// Larger than this, the clipboard's plain text is used instead.
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
/// Open elements followed; deeper ones only leave their text.
const MAX_DEPTH: usize = 64;
/// Elements whose text is no text of the page.
const SKIPPED: [&str; 6] = ["script", "style", "head", "title", "noscript", "template"];
/// Addresses a pasted link keeps: others (`javascript:`…) leave only their text.
const LINK_SCHEMES: [&str; 3] = ["http:", "https:", "mailto:"];

/// One open element: its kind, and the Markdown of what is in it so far.
struct Frame {
    kind: Kind,
    tag: String,
    text: String,
    /// A block ended last: text coming now starts a new one.
    after_block: bool,
}

impl Frame {
    fn new(kind: Kind, tag: &str) -> Frame {
        Frame { kind, tag: tag.to_string(), text: String::new(), after_block: false }
    }

    /// In a list item a block starts on the next line, elsewhere after a blank one.
    fn separator(&self) -> &'static str {
        if matches!(self.kind, Kind::Item(_) | Kind::List { .. }) { "\n" } else { "\n\n" }
    }

    /// The room a block leaves before what comes next.
    fn end_paragraph(&mut self) {
        let kept = self.text.trim_end().len();
        self.text.truncate(kept);
        if !self.text.is_empty() {
            self.text.push_str(self.separator());
        }
        self.after_block = false;
    }

    /// Text is about to be added: after a block it starts a new paragraph.
    fn before_text(&mut self) {
        if self.after_block {
            self.end_paragraph();
        }
    }

    /// Whether a space opening its text means something: inside an inline element it goes
    /// before the element (`a<b> c</b>`).
    fn keeps_a_leading_space(&self) -> bool {
        !self.text.is_empty() || matches!(self.kind, Kind::Marks(_) | Kind::Code | Kind::Inline)
    }
}

enum Kind {
    Root,
    /// Only its text counts (`span`, unknown tags).
    Inline,
    /// `<p>`, `<div>` and the like.
    Block,
    Heading(usize),
    Marks(&'static str),
    Code,
    Pre,
    Link(String),
    Quote,
    List {
        ordered: bool,
        next: u64,
    },
    Item(String),
    Table {
        rows: Vec<Vec<String>>,
    },
    Row(Vec<String>),
    Cell,
}

/// The Markdown of `html`.
pub fn to_markdown(html: &str) -> String {
    let mut reader = Reader { stack: vec![Frame::new(Kind::Root, "")] };
    reader.read(html);
    while reader.stack.len() > 1 {
        reader.close_top();
    }
    reader.stack.pop().map_or(String::new(), |f| f.text.trim().to_string())
}

struct Reader {
    stack: Vec<Frame>,
}

impl Reader {
    fn read(&mut self, html: &str) {
        let mut rest = html;
        while let Some(open) = rest.find('<') {
            self.text(rest.get(..open).unwrap_or(""));
            let tag = rest.get(open..).unwrap_or("");
            rest = self.markup(tag);
        }
        self.text(rest);
    }

    /// Read the markup `at` starts with; what follows it.
    fn markup<'a>(&mut self, at: &'a str) -> &'a str {
        if let Some(comment) = at.strip_prefix("<!--") {
            return comment.split_once("-->").map_or("", |(_, r)| r);
        }
        let Some(end) = tag_end(at) else {
            self.text(at);
            return "";
        };
        let inside = at.get(1..end).unwrap_or("");
        let after = at.get(end.saturating_add(1)..).unwrap_or("");
        if inside.starts_with(['!', '?']) {
            return after;
        }
        if let Some(name) = inside.strip_prefix('/') {
            self.close(&tag_name(name));
            return after;
        }
        let name = tag_name(inside);
        if SKIPPED.contains(&name.as_str()) {
            return skip_element(after, &name);
        }
        self.open(&name, inside);
        after
    }

    fn top(&mut self) -> Option<&mut Frame> {
        self.stack.last_mut()
    }

    fn preformatted(&self) -> bool {
        self.stack.iter().any(|f| matches!(f.kind, Kind::Pre))
    }

    fn text(&mut self, raw: &str) {
        let decoded = decode_entities(raw);
        if self.preformatted() {
            if let Some(top) = self.top() {
                top.text.push_str(&decoded);
            }
            return;
        }
        let Some(top) = self.top() else { return };
        if !decoded.trim().is_empty() {
            top.before_text();
        }
        for (i, word) in decoded.split_whitespace().enumerate() {
            let space = i > 0 || decoded.starts_with(char::is_whitespace);
            if space && top.keeps_a_leading_space() && !top.text.ends_with([' ', '\n']) {
                top.text.push(' ');
            }
            top.text.push_str(word);
        }
        if decoded.ends_with(char::is_whitespace) && top.keeps_a_leading_space() && !top.text.ends_with([' ', '\n']) {
            top.text.push(' ');
        }
    }

    fn append_block(&mut self, block: &str) {
        let Some(top) = self.top() else { return };
        top.end_paragraph();
        top.text.push_str(block);
        top.after_block = true;
    }

    fn open(&mut self, name: &str, inside: &str) {
        match name {
            "br" => {
                if let Some(top) = self.top() {
                    top.text.push('\n');
                }
                return;
            }
            "hr" => return self.append_block("---"),
            "img" => return self.image(inside),
            _ => {}
        }
        if self.stack.len() >= MAX_DEPTH {
            return;
        }
        let kind = self.kind_of(name, inside);
        self.stack.push(Frame::new(kind, name));
    }

    fn image(&mut self, inside: &str) {
        let (src, alt) = (attribute(inside, "src"), attribute(inside, "alt").unwrap_or_default());
        if let Some(src) = src.filter(|s| allowed_address(s))
            && let Some(top) = self.top()
        {
            top.text.push_str(&format!("![{}]({})", alt.replace(['[', ']'], ""), written_address(&src)));
        }
    }

    fn kind_of(&mut self, name: &str, inside: &str) -> Kind {
        match name {
            "p" | "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "figure" | "figcaption"
            | "address" | "center" | "dd" | "dt" | "dl" | "nav" => Kind::Block,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                Kind::Heading(name.get(1..).and_then(|n| n.parse().ok()).unwrap_or(1))
            }
            "strong" | "b" => Kind::Marks("**"),
            "em" | "i" => Kind::Marks("*"),
            "s" | "del" | "strike" => Kind::Marks("~~"),
            "mark" => Kind::Marks("=="),
            "code" | "kbd" | "samp" | "tt" => Kind::Code,
            "pre" => Kind::Pre,
            "a" => match attribute(inside, "href").filter(|h| allowed_address(h)) {
                Some(href) => Kind::Link(href),
                None => Kind::Inline,
            },
            "blockquote" => Kind::Quote,
            "ul" | "menu" => Kind::List { ordered: false, next: 1 },
            "ol" => {
                Kind::List { ordered: true, next: attribute(inside, "start").and_then(|s| s.parse().ok()).unwrap_or(1) }
            }
            "li" => Kind::Item(self.next_marker()),
            "table" => Kind::Table { rows: Vec::new() },
            "tr" => Kind::Row(Vec::new()),
            "td" | "th" => Kind::Cell,
            _ => Kind::Inline,
        }
    }

    /// The marker of a new item of the innermost list.
    fn next_marker(&mut self) -> String {
        let list = self.stack.iter_mut().rev().find(|f| matches!(f.kind, Kind::List { .. }));
        match list.map(|f| &mut f.kind) {
            Some(Kind::List { ordered: true, next }) => {
                let marker = format!("{next}. ");
                *next = next.saturating_add(1);
                marker
            }
            _ => "- ".to_string(),
        }
    }

    /// Close the element `name`, and what is still open inside it. Not open: ignored.
    fn close(&mut self, name: &str) {
        let Some(depth) = self.stack.iter().skip(1).rposition(|f| f.tag == name) else { return };
        while self.stack.len() > depth.saturating_add(1) {
            self.close_top();
        }
    }

    fn close_top(&mut self) {
        let Some(frame) = self.stack.pop() else { return };
        let inner = frame.text;
        let line = inner.split_whitespace().collect::<Vec<_>>().join(" ");
        match frame.kind {
            Kind::Root | Kind::Inline => self.append_inline(&inner),
            Kind::Block => {
                if !inner.trim().is_empty() {
                    self.append_block(inner.trim());
                }
            }
            Kind::Heading(level) => {
                if !line.is_empty() {
                    self.append_block(&format!("{} {line}", "#".repeat(level.clamp(1, 6))));
                }
            }
            Kind::Marks(mark) => self.append_around(&inner, mark, mark),
            Kind::Code if self.preformatted() => self.append_inline(&inner),
            Kind::Code => self.append_around(&inner, "`", "`"),
            Kind::Pre => {
                let body = inner.trim_matches('\n');
                let fence = "`".repeat(longest_backtick_run(body).saturating_add(1).max(3));
                self.append_block(&format!("{fence}\n{body}\n{fence}"));
            }
            Kind::Link(href) => self.append_link(&line, &href),
            Kind::Quote => {
                let quoted: Vec<String> =
                    inner.trim().lines().map(|l| format!("> {l}").trim_end().to_string()).collect();
                if !quoted.is_empty() {
                    self.append_block(&quoted.join("\n"));
                }
            }
            Kind::List { .. } => {
                if !inner.trim().is_empty() {
                    self.append_block(inner.trim_end());
                }
            }
            Kind::Item(marker) => self.append_item(&marker, inner.trim()),
            Kind::Table { rows } => self.append_table(&rows),
            Kind::Row(cells) => self.add_row(cells),
            Kind::Cell => self.add_cell(&line),
        }
    }

    fn append_inline(&mut self, inner: &str) {
        if let Some(top) = self.top() {
            if !inner.trim().is_empty() {
                top.before_text();
            }
            top.text.push_str(inner);
        }
    }

    /// `open` and `close` around the text, its spaces outside: `**a **` isn't bold.
    fn append_around(&mut self, inner: &str, open: &str, close: &str) {
        let text = inner.trim();
        if text.is_empty() {
            return self.append_inline(inner);
        }
        let lead = if inner.starts_with(char::is_whitespace) { " " } else { "" };
        let trail = if inner.ends_with(char::is_whitespace) { " " } else { "" };
        self.append_inline(&format!("{lead}{open}{text}{close}{trail}"));
    }

    fn append_link(&mut self, line: &str, href: &str) {
        let shown = if line.is_empty() { href } else { line }.replace(['[', ']'], "");
        self.append_inline(&format!("[{shown}]({})", written_address(href)));
    }

    /// The marker on the first line, the item's other lines one level in.
    fn append_item(&mut self, marker: &str, inner: &str) {
        let mut lines = inner.lines();
        let mut item = format!("{marker}{}", lines.next().unwrap_or("").trim_end());
        for line in lines.filter(|l| !l.trim().is_empty()) {
            item.push_str("\n\t");
            item.push_str(line);
        }
        self.append_block(&item);
    }

    fn add_cell(&mut self, line: &str) {
        let cell = line.replace('|', "\\|");
        let row = self.stack.iter_mut().rev().find(|f| matches!(f.kind, Kind::Row(_)));
        if let Some(Frame { kind: Kind::Row(cells), .. }) = row {
            cells.push(cell);
        }
    }

    fn add_row(&mut self, row: Vec<String>) {
        let table = self.stack.iter_mut().rev().find(|f| matches!(f.kind, Kind::Table { .. }));
        if let Some(Frame { kind: Kind::Table { rows }, .. }) = table
            && !row.is_empty()
        {
            rows.push(row);
        }
    }

    /// The first row is the head, as GFM needs one; short rows are filled.
    fn append_table(&mut self, rows: &[Vec<String>]) {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let line = |cells: &[String]| {
            let padded = (0..columns).map(|c| cells.get(c).map_or("", String::as_str)).collect::<Vec<_>>();
            format!("| {} |", padded.join(" | "))
        };
        let mut lines: Vec<String> = Vec::with_capacity(rows.len().saturating_add(1));
        for (i, row) in rows.iter().enumerate() {
            lines.push(line(row));
            if i == 0 {
                lines.push(format!("|{}", " --- |".repeat(columns)));
            }
        }
        self.append_block(&lines.join("\n"));
    }
}

/// A code fence must be longer than any run of backticks in the code.
fn longest_backtick_run(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

fn allowed_address(address: &str) -> bool {
    let lower = address.trim_start().to_ascii_lowercase();
    LINK_SCHEMES.iter().any(|s| lower.starts_with(s))
}

fn written_address(address: &str) -> String {
    percent_encode_path(address.trim()).replace("%23", "#").replace("%25", "%")
}

/// Where the tag `at` opens ends, outside quoted attributes.
fn tag_end(at: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in at.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn tag_name(inside: &str) -> String {
    inside.split([' ', '\t', '\n', '\r', '/']).next().unwrap_or("").to_ascii_lowercase()
}

/// What follows the closing tag of the skipped element `name` (nothing if it isn't closed).
fn skip_element<'a>(after: &'a str, name: &str) -> &'a str {
    let closing = format!("</{name}");
    let lower = after.to_ascii_lowercase();
    let Some(at) = lower.find(&closing) else { return "" };
    let Some(rest) = after.get(at..) else { return "" };
    rest.split_once('>').map_or("", |(_, r)| r)
}

/// The value of the attribute `name` of a tag's inside.
fn attribute(inside: &str, name: &str) -> Option<String> {
    let mut rest = inside.split_once(|c: char| c.is_whitespace()).map_or("", |(_, r)| r);
    loop {
        rest = rest.trim_start();
        let eq = rest.find('=')?;
        let key = rest.get(..eq)?.trim().rsplit(char::is_whitespace).next()?.to_ascii_lowercase();
        let after = rest.get(eq.saturating_add(1)..)?.trim_start();
        let (value, tail) = match after.chars().next()? {
            q @ ('"' | '\'') => after.get(1..)?.split_once(q)?,
            _ => after.split_once(char::is_whitespace).unwrap_or((after, "")),
        };
        if key == name {
            return Some(decode_entities(value));
        }
        rest = tail;
    }
}

/// `&amp;`, `&#39;`, `&#x27;` and the handful of names pages use.
fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(rest.get(..amp).unwrap_or(""));
        let tail = rest.get(amp..).unwrap_or("");
        let found = tail.get(1..).and_then(|t| t.split_once(';')).filter(|(name, _)| name.len() <= 10);
        match found.and_then(|(name, after)| entity(name).map(|c| (c, after))) {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = tail.get(1..).unwrap_or("");
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    let number = |digits: &str, radix| u32::from_str_radix(digits, radix).ok().and_then(char::from_u32);
    if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        return number(hex, 16);
    }
    if let Some(dec) = name.strip_prefix('#') {
        return number(dec, 10);
    }
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "ndash" => Some('–'),
        "mdash" => Some('—'),
        "hellip" => Some('…'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::to_markdown as md;

    #[test]
    fn inline_styles_links_and_entities() {
        assert_eq!(md("<b>a</b> <em>b</em> <del>c</del> <code>d</code>"), "**a** *b* ~~c~~ `d`");
        assert_eq!(
            md(r#"see <a href="https://x.org/a b">the &amp; site</a>"#),
            "see [the & site](https://x.org/a%20b)"
        );
        assert_eq!(md("<p>one &#233; &#xe9;&nbsp;two</p>"), "one é é two");
    }

    #[test]
    fn spaces_stay_outside_the_marks() {
        assert_eq!(md("a<b> bold </b>c"), "a **bold** c");
    }

    #[test]
    fn blocks_are_separated() {
        assert_eq!(
            md("<h2>T</h2><p>x</p><p>y<br>z</p><hr><blockquote><p>q</p><p>r</p></blockquote>"),
            "## T\n\nx\n\ny\nz\n\n---\n\n> q\n>\n> r"
        );
    }

    #[test]
    fn lists_nest_and_count() {
        assert_eq!(md("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>"), "- a\n\t- b\n- c");
        assert_eq!(md(r#"<ol start="3"><li>x</li><li>y</li></ol>"#), "3. x\n4. y");
    }

    #[test]
    fn tables_get_their_head() {
        let html = "<table><tr><th>A</th><th>B</th></tr><tr><td>1|2</td></tr></table>";
        assert_eq!(md(html), "| A | B |\n| --- | --- |\n| 1\\|2 |  |");
    }

    #[test]
    fn code_blocks_keep_their_lines() {
        assert_eq!(md("<pre><code>a  b\n  c</code></pre>"), "```\na  b\n  c\n```");
        assert_eq!(md("<pre>a ``` b</pre>"), "````\na ``` b\n````", "the fence outgrows the code");
    }

    #[test]
    fn what_cant_be_trusted_or_read_leaves_only_text() {
        assert_eq!(md(r#"<a href="javascript:alert(1)">x</a>"#), "x");
        assert_eq!(md(r#"<img src="javascript:x" alt="y">z"#), "z");
        assert_eq!(md("<script>evil()</script><style>p{}</style>ok<!-- c -->"), "ok");
        assert_eq!(md("<p>a<b>b<i>c</p>d"), "a**b*c***\n\nd", "closed out of order");
        assert_eq!(md("a < b"), "a < b", "an unclosed `<` is text");
        assert_eq!(md(&"<div>".repeat(100_000)), "", "depth is bounded");
    }

    #[test]
    fn pictures() {
        assert_eq!(md(r#"<img src="https://x.org/a.png" alt="A">"#), "![A](https://x.org/a.png)");
    }
}
