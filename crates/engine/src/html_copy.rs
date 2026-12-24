//! A selection's Markdown as HTML, put on the clipboard beside its text (owner's request,
//! 2026-12-02): a webmail or a word processor pastes it formatted, a text editor pastes the
//! Markdown, and so does Pyrite (the HTML says it is Pyrite's, [`is_ours`]). Read as in Reading
//! view (`pyrite_render::render_line`): headings, paragraphs, bold, italic, strikethrough,
//! highlights, code, links, lists (nested, numbered, tasks), quotes, callouts, code blocks,
//! tables, rules, footnote marks; math as its linear text. Styles are written on the elements,
//! where a mail keeps them.

use std::fmt::Write as _;

use pyrite_model::{Block, BlockKind, Document, line};
use pyrite_render::inline::Kind;
use pyrite_render::table::{self, Align};
use pyrite_render::{Display, Mode, RenderLine, Run, callout, math};

/// The attribute Pyrite's HTML carries: pasted into Pyrite, the Markdown beside it is used.
pub const MARK: &str = "data-pyrite-markdown";

/// Larger than this, a selection goes on the clipboard as its text alone.
pub const MAX_MARKDOWN_BYTES: usize = 1024 * 1024;

const QUOTE_STYLE: &str = "margin:0.5em 0;padding:0 0 0 0.8em;border-left:3px solid #ccc;color:#555";
const PRE_STYLE: &str = "background:#f4f4f4;padding:0.6em;border-radius:4px;font-family:monospace;white-space:pre-wrap";
const CODE_STYLE: &str = "background:#f0f0f0;padding:0 0.2em;border-radius:3px;font-family:monospace";
const TABLE_STYLE: &str = "border-collapse:collapse";
const CELL_STYLE: &str = "border:1px solid #ccc;padding:0.25em 0.6em";

/// Whether `html` is what [`to_html`] wrote.
pub fn is_ours(html: &str) -> bool {
    html.contains(MARK)
}

/// `markdown` as HTML, `None` when there is nothing to format or it is too large.
/// `strict_line_breaks`: a paragraph's lines are joined by a space, as Markdown's rule says,
/// not broken (Obsidian's setting).
pub fn to_html(markdown: &str, strict_line_breaks: bool) -> Option<String> {
    if markdown.trim().is_empty() || markdown.len() > MAX_MARKDOWN_BYTES {
        return None;
    }
    let doc = Document::from_text(markdown).ok()?;
    let roles = roles(&doc);
    let mut w = Writer { strict: strict_line_breaks, ..Writer::default() };
    for (i, b) in doc.blocks.iter().enumerate() {
        let role = roles.get(i).cloned().unwrap_or(Role::Line);
        let prev = i.checked_sub(1).and_then(|k| doc.block(k));
        w.block(b, role, prev);
    }
    w.close_block();
    w.close_lists();
    Some(format!("<meta charset=\"utf-8\"><div {MARK}=\"\">{}</div>", w.out))
}

/// What a line is part of.
#[derive(Clone, Debug)]
enum Role {
    Line,
    /// A code fence's opening or closing line.
    Fence,
    Code,
    /// A callout's line: its type, and whether it is the title's.
    Callout(callout::CalloutType, bool),
    /// A table's row, and its columns' alignments.
    Row(table::Role, Vec<Align>),
    /// A `$$` block's first line (its TeX), or one of its other lines (`None`).
    Math(Option<String>),
}

fn roles(doc: &Document) -> Vec<Role> {
    let mut roles = vec![Role::Line; doc.blocks.len()];
    let mut set = |i: usize, r: Role| {
        if let Some(slot) = roles.get_mut(i) {
            *slot = r;
        }
    };
    for f in line::fences(doc.blocks.iter().map(|b| b.text.as_str())) {
        set(f.open(), Role::Fence);
        if let Some(c) = f.close() {
            set(c, Role::Fence);
        }
        for i in f.body() {
            set(i, Role::Code);
        }
    }
    for c in callout::callouts(doc) {
        for i in c.blocks.clone() {
            set(i, Role::Callout(c.kind, i == c.blocks.start));
        }
    }
    for t in table::tables(doc) {
        for i in t.blocks.clone() {
            if let Some(r) = t.role(i) {
                set(i, Role::Row(r, t.aligns.clone()));
            }
        }
    }
    for m in math::blocks(doc) {
        for i in m.blocks.clone() {
            set(i, Role::Math((i == m.blocks.start).then(|| m.tex.clone())));
        }
    }
    roles
}

/// What the last line opened, that the next one may go on with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Open {
    #[default]
    Nothing,
    Para,
    Quote,
    Pre,
    Table,
}

#[derive(Default)]
struct Writer {
    out: String,
    open: Open,
    /// The lists open, outermost first: each one's indent and tag; its last item is open.
    lists: Vec<(usize, &'static str)>,
    strict: bool,
}

impl Writer {
    fn block(&mut self, b: &Block, role: Role, prev: Option<&Block>) {
        let text = b.text.as_str();
        match role {
            Role::Fence => {
                if self.open == Open::Pre {
                    self.close_block();
                } else {
                    self.start(Open::Pre, true);
                    let _ = write!(self.out, "<pre style=\"{PRE_STYLE}\"><code>");
                }
            }
            Role::Code => {
                if self.open != Open::Pre {
                    self.start(Open::Pre, true);
                    let _ = write!(self.out, "<pre style=\"{PRE_STYLE}\"><code>");
                }
                escape(&mut self.out, text);
                self.out.push('\n');
            }
            Role::Math(Some(tex)) => {
                self.start(Open::Nothing, true);
                self.out.push_str("<p style=\"text-align:center\"><i>");
                escape(&mut self.out, &math::linear(&tex));
                self.out.push_str("</i></p>");
            }
            Role::Math(None) | Role::Row(table::Role::Delimiter, _) => {}
            Role::Row(r, aligns) => self.row(b, r, &aligns),
            Role::Callout(kind, title) => {
                let rl = pyrite_render::render_callout_line(b, kind, title, Mode::Reading, false);
                if title {
                    self.start(Open::Quote, true);
                    let _ = write!(self.out, "<blockquote style=\"{QUOTE_STYLE}\"><strong>");
                    inline(&mut self.out, &rl, text);
                    self.out.push_str("</strong>");
                } else {
                    self.quote_line(&rl, text);
                }
            }
            Role::Line => self.line(b, prev),
        }
    }

    fn line(&mut self, b: &Block, prev: Option<&Block>) {
        let text = b.text.as_str();
        if text.trim().is_empty() {
            // A blank line ends a paragraph; a list goes on after it.
            self.close_block();
            return;
        }
        if b.kind == BlockKind::Normal && matches!(text.trim(), "---" | "***" | "___") {
            self.start(Open::Nothing, true);
            self.out.push_str("<hr>");
            return;
        }
        let rl = pyrite_render::render_line(b, Mode::Reading, false);
        let info = line::classify(text);
        match b.kind {
            BlockKind::ListBullet | BlockKind::ListTask { .. } => self.item(info.indent, "ul", None, &rl, text),
            BlockKind::ListNumbered => {
                let digits = text.get(info.indent..).unwrap_or("");
                let n = digits.split(|c: char| !c.is_ascii_digit()).next().and_then(|d| d.parse::<u64>().ok());
                self.item(info.indent, "ol", n, &rl, text);
            }
            BlockKind::Quote => self.quote_line(&rl, text),
            k => match k.heading_level() {
                Some(level) => {
                    self.start(Open::Nothing, true);
                    let _ = write!(self.out, "<h{level}>");
                    inline(&mut self.out, &rl, text);
                    let _ = write!(self.out, "</h{level}>");
                }
                None => {
                    if self.open == Open::Para && self.lists.is_empty() {
                        let joins = self.strict && prev.is_some_and(|a| pyrite_render::joins_next(a, b));
                        self.out.push_str(if joins { " " } else { "<br>" });
                    } else {
                        self.start(Open::Para, true);
                        self.out.push_str("<p>");
                    }
                    inline(&mut self.out, &rl, text);
                }
            },
        }
    }

    /// Close what is open, and the lists when `lists`, then note what opens now.
    fn start(&mut self, open: Open, lists: bool) {
        self.close_block();
        if lists {
            self.close_lists();
        }
        self.open = open;
    }

    fn close_block(&mut self) {
        self.out.push_str(match self.open {
            Open::Nothing => "",
            Open::Para => "</p>",
            Open::Quote => "</blockquote>",
            Open::Pre => "</code></pre>",
            Open::Table => "</table>",
        });
        self.open = Open::Nothing;
    }

    fn close_lists(&mut self) {
        while let Some((_, tag)) = self.lists.pop() {
            let _ = write!(self.out, "</li></{tag}>");
        }
    }

    /// A list item at `indent`: in the list open at that indent, else in a new one (nested in
    /// the item above when deeper). `start`: a numbered list's first number.
    fn item(&mut self, indent: usize, tag: &'static str, start: Option<u64>, rl: &RenderLine, text: &str) {
        self.close_block();
        // A task's box stands for its bullet.
        let li = if matches!(rl.elem.classes, ["task", ..]) { "<li style=\"list-style:none\">" } else { "<li>" };
        while let Some(&(i, t)) = self.lists.last()
            && i > indent
        {
            self.lists.pop();
            let _ = write!(self.out, "</li></{t}>");
        }
        match self.lists.last().copied() {
            Some((i, t)) if i == indent && t == tag => {
                let _ = write!(self.out, "</li>{li}");
            }
            last => {
                // Another kind of list at the same indent ends the one there.
                if let Some((_, t)) = last.filter(|(i, _)| *i == indent) {
                    self.lists.pop();
                    let _ = write!(self.out, "</li></{t}>");
                }
                match start.filter(|n| *n != 1) {
                    Some(n) => {
                        let _ = write!(self.out, "<{tag} start=\"{n}\">{li}");
                    }
                    None => {
                        let _ = write!(self.out, "<{tag}>{li}");
                    }
                }
                self.lists.push((indent, tag));
            }
        }
        // Its indent is the list's nesting.
        let content =
            RenderLine { runs: rl.runs.iter().filter(|r| r.range.start >= indent).cloned().collect(), ..rl.clone() };
        inline(&mut self.out, &content, text);
    }

    fn quote_line(&mut self, rl: &RenderLine, text: &str) {
        if self.open == Open::Quote {
            self.out.push_str("<br>");
        } else {
            self.start(Open::Quote, true);
            let _ = write!(self.out, "<blockquote style=\"{QUOTE_STYLE}\">");
        }
        inline(&mut self.out, rl, text);
    }

    fn row(&mut self, b: &Block, role: table::Role, aligns: &[Align]) {
        if self.open != Open::Table {
            self.start(Open::Table, true);
            let _ = write!(self.out, "<table style=\"{TABLE_STYLE}\">");
        }
        let text = b.text.as_str();
        let rl = pyrite_render::render_table_row(b, role, Mode::Reading, false);
        let tag = if role == table::Role::Header { "th" } else { "td" };
        self.out.push_str("<tr>");
        for k in 0..table::cells(text).len() {
            let align = match aligns.get(k) {
                Some(Align::Center) => ";text-align:center",
                Some(Align::Right) => ";text-align:right",
                Some(Align::Left) => ";text-align:left",
                // No alignment asked: the text's own start (the right, in Arabic or Hebrew).
                Some(Align::Start) | None => "",
            };
            let _ = write!(self.out, "<{tag} style=\"{CELL_STYLE}{align}\">");
            let cell =
                RenderLine { runs: rl.runs.iter().filter(|r| r.cell == Some(k)).cloned().collect(), ..rl.clone() };
            inline(&mut self.out, &cell, text);
            let _ = write!(self.out, "</{tag}>");
        }
        self.out.push_str("</tr>");
    }
}

/// An inline element of the HTML.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tag {
    Strong,
    Em,
    Del,
    Mark,
    Code,
    Sup,
    /// A link, to this address.
    A(String),
}

impl Tag {
    fn open(&self, out: &mut String) {
        match self {
            Tag::Strong => out.push_str("<strong>"),
            Tag::Em => out.push_str("<em>"),
            Tag::Del => out.push_str("<del>"),
            Tag::Mark => out.push_str("<mark>"),
            Tag::Code => {
                let _ = write!(out, "<code style=\"{CODE_STYLE}\">");
            }
            Tag::Sup => out.push_str("<sup>"),
            Tag::A(href) => {
                out.push_str("<a href=\"");
                escape(out, href);
                out.push_str("\">");
            }
        }
    }

    fn close(&self, out: &mut String) {
        out.push_str(match self {
            Tag::Strong => "</strong>",
            Tag::Em => "</em>",
            Tag::Del => "</del>",
            Tag::Mark => "</mark>",
            Tag::Code => "</code>",
            Tag::Sup => "</sup>",
            Tag::A(_) => "</a>",
        });
    }
}

/// Addresses a link keeps: others leave their text alone.
const LINK_SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

/// The tags a run sits in, outermost first.
fn tags_of(run: &Run, rl: &RenderLine) -> Vec<Tag> {
    run.nodes
        .iter()
        .filter_map(|e| match (e.tag, e.classes) {
            ("strong", _) => Some(Tag::Strong),
            ("em", _) => Some(Tag::Em),
            ("del", _) => Some(Tag::Del),
            ("mark", _) => Some(Tag::Mark),
            ("code", _) => Some(Tag::Code),
            ("span", ["footnote", ..]) => Some(Tag::Sup),
            ("a", ["external"]) | ("span", ["url"]) => rl
                .links
                .iter()
                .find(|l| l.kind == Kind::Link && l.range.contains(&run.range.start))
                .map(|l| l.target.clone())
                .filter(|t| LINK_SCHEMES.iter().any(|s| t.get(..s.len()).is_some_and(|h| h.eq_ignore_ascii_case(s))))
                .map(Tag::A),
            _ => None,
        })
        .collect()
}

/// A line's text as shown, in its inline tags. A list's bullet and a callout's icons are left
/// to the HTML.
fn inline(out: &mut String, rl: &RenderLine, source: &str) {
    let mut open: Vec<Tag> = Vec::new();
    for run in &rl.runs {
        let drawn = run.nodes.iter().any(|e| matches!(e.classes, ["bullet"] | ["callout-icon"] | ["callout-fold"]));
        let piece = match run.display {
            _ if drawn => continue,
            Display::Hidden => continue,
            Display::Text => source.get(run.range.clone()).unwrap_or("").to_string(),
            Display::Replace(s) => s.to_string(),
            Display::Said(ref s) => s.to_string(),
            Display::Math => math::linear(source.get(run.range.clone()).unwrap_or("")),
        };
        let want = tags_of(run, rl);
        let same = open.iter().zip(&want).take_while(|(a, b)| a == b).count();
        while open.len() > same {
            if let Some(t) = open.pop() {
                t.close(out);
            }
        }
        for t in want.get(same..).unwrap_or(&[]) {
            t.open(out);
            open.push(t.clone());
        }
        escape(out, &piece);
    }
    while let Some(t) = open.pop() {
        t.close(out);
    }
}

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The HTML inside the marked `div`.
    fn html(md: &str) -> String {
        let all = to_html(md, false).unwrap();
        let start = all.find(MARK).unwrap() + MARK.len() + 4;
        let inner = all.get(start..).unwrap().strip_suffix("</div>").unwrap();
        // Without the styles, to read.
        let mut out = String::new();
        let mut rest = inner;
        while let Some(at) = rest.find(" style=\"") {
            out.push_str(rest.get(..at).unwrap());
            let after = rest.get(at + 8..).unwrap();
            rest = after.get(after.find('"').unwrap() + 1..).unwrap();
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            html("Un **gras** et *italique*, ~~barré~~, ==surligné==, `code`"),
            "<p>Un <strong>gras</strong> et <em>italique</em>, <del>barré</del>, <mark>surligné</mark>, <code>code</code></p>"
        );
        assert_eq!(html("**gras *et italique***"), "<p><strong>gras <em>et italique</em></strong></p>");
        assert_eq!(html("a < b & c"), "<p>a &lt; b &amp; c</p>");
    }

    #[test]
    fn links() {
        assert_eq!(html("[site](https://x.org/a?b=1&c=2)"), "<p><a href=\"https://x.org/a?b=1&amp;c=2\">site</a></p>");
        assert_eq!(html("[[Note|alias]] et [[Autre]]"), "<p>alias et Autre</p>");
        assert_eq!(html("[x](javascript:alert)"), "<p>x</p>");
    }

    #[test]
    fn paragraphs_and_headings() {
        assert_eq!(html("# Titre\nune\ndeux\n\ntrois"), "<h1>Titre</h1><p>une<br>deux</p><p>trois</p>");
        let strict = to_html("une\ndeux", true).unwrap();
        assert!(strict.contains("<p>une deux</p>"), "{strict}");
        assert_eq!(html("a\n\n---\n\nb"), "<p>a</p><hr><p>b</p>");
    }

    #[test]
    fn lists() {
        assert_eq!(html("- a\n- b"), "<ul><li>a</li><li>b</li></ul>");
        assert_eq!(html("- a\n  - b\n- c"), "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>");
        assert_eq!(html("3. a\n4. b"), "<ol start=\"3\"><li>a</li><li>b</li></ol>");
        assert_eq!(html("1. a\n- b"), "<ol><li>a</li></ol><ul><li>b</li></ul>");
        assert_eq!(html("- [ ] à faire\n- [x] fait"), "<ul><li>☐ à faire</li><li>☑ fait</li></ul>");
        assert_eq!(html("- a\n\n- b\n\nfin"), "<ul><li>a</li><li>b</li></ul><p>fin</p>");
    }

    #[test]
    fn quotes_callouts_code() {
        assert_eq!(html("> un\n> deux"), "<blockquote>un<br>deux</blockquote>");
        assert_eq!(html("> [!note] Titre\n> corps"), "<blockquote><strong>Titre</strong><br>corps</blockquote>");
        assert_eq!(html("```rust\nlet a = 1 < 2;\n```\nfin"), "<pre><code>let a = 1 &lt; 2;\n</code></pre><p>fin</p>");
    }

    #[test]
    fn tables() {
        assert_eq!(
            html("| A | B |\n|:-:|--:|\n| **1** | 2 |"),
            "<table><tr><th>A</th><th>B</th></tr><tr><td><strong>1</strong></td><td>2</td></tr></table>"
        );
        let all = to_html("| A | B |\n|:-:|--:|\n| 1 | 2 |", false).unwrap();
        assert!(all.contains("text-align:center\">A") && all.contains("text-align:right\">2"), "{all}");
    }

    #[test]
    fn marked_as_pyrite_s() {
        assert!(is_ours(&to_html("a", false).unwrap()));
        assert!(!is_ours("<p>a</p>"));
        assert_eq!(to_html("  \n", false), None);
    }
}
