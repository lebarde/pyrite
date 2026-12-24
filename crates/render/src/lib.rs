//! L3: how a note looks, without painting it. This crate decides what each line of Markdown
//! shows and in which style; whoever draws (the window, the PDF, an agent asking) gets the same
//! answer, in plain data. It knows no fonts' pixels and no window.
//!
//! # Where to start reading
//!
//! [`render_line`], then [`inline::parse`], which finds a line's syntax. A block (one Markdown
//! source line) becomes a [`RenderLine`]: the line's element (`h2`, `li.task.done`, `pre`…) and
//! contiguous [`Run`]s that cover its whole text, each with the style nodes it sits in
//! (`a.wikilink > strong`, `span.marker`…) and how to show it in the current [`Mode`]: as is,
//! hidden, or replaced by a glyph such as a bullet.
//!
//! # The invariant that makes it work
//!
//! **Runs cover the source without a gap, and their offsets are the block's source offsets.**
//! Nothing is rewritten: Live Preview *hides* `**`, it doesn't remove it. So a caret or a click
//! maps straight back to the document, and hiding syntax can't lose any.
//!
//! # A line at a time, on purpose
//!
//! Most of Markdown is decided within a line, which is what lets the window lay out only the
//! lines in view and only the one that changed. What spans lines (code fences, tables, math
//! blocks, callouts, footnotes) is worked out once for the note and handed down per line.
//!
//! The parts with a subject of their own have their own page: [`math`], a small TeX;
//! [`mermaid`], diagrams without a browser; [`code`], syntax highlighting.

pub mod callout;
pub mod code;
pub mod fonts;
pub mod footnote;
pub mod inline;
pub mod shape;
pub mod table;
pub mod words;

pub use pyrite_math as math;
pub use pyrite_mermaid as mermaid;

use std::ops::Range;

use inline::{Kind, LinkSpan};
use pyrite_model::{Block, BlockKind, line};
use serde::Serialize;

/// How much Markdown syntax shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Every character as typed, with syntax colouring.
    Source,
    /// Syntax hidden except on the caret's line (Obsidian's default editing view).
    #[default]
    LivePreview,
    /// Syntax hidden everywhere, comments too.
    Reading,
}

/// One node of a style path: a tag and its classes (the `pyrite-style` vocabulary).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Elem {
    /// Its tag, as a stylesheet names it (`strong`).
    pub tag: &'static str,
    /// Its classes (`wikilink`). Static, like the tag: the vocabulary is closed, so a node costs nothing
    /// to make and compares fast.
    pub classes: &'static [&'static str],
}

impl Elem {
    /// The node `tag.class.class`.
    pub const fn new(tag: &'static str, classes: &'static [&'static str]) -> Elem {
        Elem { tag, classes }
    }
}

/// How a run shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "text")]
pub enum Display {
    /// As written.
    Text,
    /// Not at all: the syntax, where the mode hides it.
    Hidden,
    /// Shown as this text instead (a bullet for `- `, a box for `[ ]`).
    Replace(&'static str),
    /// Shown as this text, worked out from the source (a module's inline query and its answer).
    Said(std::sync::Arc<str>),
    /// TeX shown as math: the painter lays it out with [`math::layout`] (in display style
    /// when written `$$…$$`, see [`math::display_inline`]); as text it reads [`math::linear`].
    Math,
}

/// A piece of the line with one style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Run {
    /// Its bytes in the block's text.
    pub range: Range<usize>,
    /// Style nodes from the line element down (the line element itself excluded).
    pub nodes: Vec<Elem>,
    /// How it shows.
    pub display: Display,
    /// In a table row: the cell it belongs to (`None` for the pipes between cells).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<usize>,
}

/// A rendered line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RenderLine {
    /// The line's element: `p`, `h1`…`h6`, `blockquote`, `li`, `pre`.
    pub elem: Elem,
    /// Its pieces, in order and without a gap.
    pub runs: Vec<Run>,
    /// Its links, for who follows them.
    #[serde(skip)]
    pub links: Vec<LinkSpan>,
    /// The first line of a rendered `$$` block: the block's TeX, shown as display math in
    /// place of the block's lines (which are all hidden).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub math: Option<String>,
}

impl RenderLine {
    /// The text a painter shows, and for each shown piece where it comes from:
    /// `(shown range, source range)`.
    pub fn shown(&self, source: &str) -> (String, Vec<(Range<usize>, Range<usize>)>) {
        let mut text = String::new();
        let mut map = Vec::with_capacity(self.runs.len());
        for r in &self.runs {
            let piece = match r.display {
                Display::Hidden => continue,
                Display::Text => source.get(r.range.clone()).unwrap_or("").to_string(),
                Display::Replace(s) => s.to_string(),
                Display::Said(ref s) => s.to_string(),
                Display::Math => math::linear(source.get(r.range.clone()).unwrap_or("")),
            };
            let start = text.len();
            text.push_str(&piece);
            map.push((start..text.len(), r.range.clone()));
        }
        if let Some(tex) = &self.math {
            let start = text.len();
            text.push_str(&math::linear(tex));
            map.push((start..text.len(), 0..source.len()));
        }
        (text, map)
    }
}

const P: Elem = Elem::new("p", &[]);
const H: [Elem; 6] = [
    Elem::new("h1", &[]),
    Elem::new("h2", &[]),
    Elem::new("h3", &[]),
    Elem::new("h4", &[]),
    Elem::new("h5", &[]),
    Elem::new("h6", &[]),
];
const QUOTE: Elem = Elem::new("blockquote", &[]);
const UL: Elem = Elem::new("li", &["ul"]);
const OL: Elem = Elem::new("li", &["ol"]);
const TASK: Elem = Elem::new("li", &["task"]);
const DONE: Elem = Elem::new("li", &["task", "done"]);
const FOOTNOTE_DEF: Elem = Elem::new("p", &["footnote-def"]);
const FOOTNOTE: Elem = Elem::new("span", &["footnote"]);
const PRE: Elem = Elem::new("pre", &[]);
const FENCE: Elem = Elem::new("pre", &["fence"]);
const MATH_BLOCK: Elem = Elem::new("div", &["math-block"]);
const MATH: Elem = Elem::new("span", &["math"]);
/// Rendered inline math (its TeX, laid out).
pub const MATH_INLINE: Elem = Elem::new("span", &["math-inline"]);

const MARKER: Elem = Elem::new("span", &["marker"]);
/// A coloured highlight, in the order of [`inline::HIGHLIGHT_COLORS`].
const MARK_COLORS: [Elem; 6] = [
    Elem::new("mark", &["blue"]),
    Elem::new("mark", &["green"]),
    Elem::new("mark", &["yellow"]),
    Elem::new("mark", &["red"]),
    Elem::new("mark", &["orange"]),
    Elem::new("mark", &["purple"]),
];
const BULLET: Elem = Elem::new("span", &["bullet"]);
const CHECKBOX: Elem = Elem::new("span", &["checkbox"]);
/// Where a rendered callout's title shows its type's icon, and a foldable one its chevron.
pub const CALLOUT_ICON: Elem = Elem::new("span", &["callout-icon"]);
/// The room of a foldable callout's chevron, after its title.
pub const CALLOUT_FOLD: Elem = Elem::new("span", &["callout-fold"]);
/// The room an icon takes in a line's text (an em space and a space): the painter draws the
/// icon there.
pub const ICON_SLOT: &str = "\u{2003} ";
/// The same room after text (a space, then an em space).
pub const ICON_SLOT_AFTER: &str = " \u{2003}";

/// What a bullet and a checkbox look like when their Markdown is hidden.
pub const BULLET_GLYPH: &str = "•  ";
/// A task's box, not done.
pub const BOX_EMPTY: &str = "☐ ";
/// A task's box, done.
pub const BOX_DONE: &str = "☑ ";

fn elem_of(kind: Kind) -> Elem {
    match kind {
        Kind::WikiLink => Elem::new("a", &["wikilink"]),
        Kind::Embed => Elem::new("a", &["embed"]),
        Kind::Link => Elem::new("a", &["external"]),
        Kind::Strong => Elem::new("strong", &[]),
        Kind::Em => Elem::new("em", &[]),
        Kind::Del => Elem::new("del", &[]),
        Kind::Highlight => Elem::new("mark", &[]),
        Kind::Code => Elem::new("code", &[]),
        Kind::Math => Elem::new("span", &["math"]),
        Kind::Comment => Elem::new("span", &["comment"]),
        Kind::Tag => Elem::new("span", &["tag"]),
        Kind::Footnote => Elem::new("span", &["footnote"]),
        Kind::Url => Elem::new("span", &["url"]),
        Kind::Escape => Elem::new("span", &["escape"]),
        Kind::Marker => MARKER,
    }
}

/// Render one block. `active`: Live Preview shows all the line's syntax (see
/// [`render_line_at`] for the syntax of what the caret touches only).
pub fn render_line(block: &Block, mode: Mode, active: bool) -> RenderLine {
    render_line_at(block, mode, active.then_some(ALL))
}

/// What Live Preview shows of a line's syntax: [`ALL`] of it, or that of the elements a caret or
/// a selection touches (`reveal`: its part in this line, source offsets).
pub const ALL: Range<usize> = 0..usize::MAX;

/// Whether the caret or selection `reveal` touches `element` (an element whose syntax shows
/// while the caret is in it or at either end: `**bold**`, `[[link]]`, `$x$`).
fn touches(reveal: Option<&Range<usize>>, element: &Range<usize>) -> bool {
    reveal.is_some_and(|r| r.start <= element.end && r.end >= element.start)
}

/// Render one block, Live Preview showing the syntax of the elements `reveal` touches only
/// (owner's request, 2026-11-03): the `**` of the bold word the caret is in, not those of the
/// whole line; a list's `- `, a heading's `#`, a quote's `>` while the caret is inside them
/// (`X- item`, `-X item`; a heading's also at its text's start, `## Xtitle`), the bullet as
/// soon as it is past them (`- Xitem`).
pub fn render_line_at(block: &Block, mode: Mode, reveal: Option<Range<usize>>) -> RenderLine {
    let text = block.text.as_str();
    let reveal = reveal.filter(|_| mode == Mode::LivePreview);
    let hide = mode != Mode::Source;
    let mut runs = Vec::new();
    let mut push = |range: Range<usize>, nodes: Vec<Elem>, display: Display| {
        if range.end > range.start {
            runs.push(Run { range, nodes, display, cell: None });
        }
    };

    if block.kind == BlockKind::CodeBlock {
        let elem = if line::fence_open(text).is_some() { FENCE } else { PRE };
        push(0..text.len(), Vec::new(), Display::Text);
        return RenderLine { elem, runs, links: Vec::new(), math: None };
    }

    let info = line::classify(text);
    let mut elem = match info.kind {
        BlockKind::Normal => P,
        BlockKind::Quote => QUOTE,
        BlockKind::ListBullet => UL,
        BlockKind::ListNumbered => OL,
        BlockKind::ListTask { checked: false } => TASK,
        BlockKind::ListTask { checked: true } => DONE,
        k => k.heading_level().and_then(|l| H.get(usize::from(l).saturating_sub(1)).copied()).unwrap_or(P),
    };

    // The prefix: indent, then the marker; its syntax shows while the caret is in it.
    let indent = info.indent;
    let mut prefix = info.prefix_len;
    let def = if info.kind == BlockKind::Normal { footnote_def(text).map(|(_, end)| end) } else { None };
    let prefix_end = def.unwrap_or(prefix);
    // A heading's `#` also shows with the caret right after them, where its text starts
    // (`## X`, owner's bug of 2026-11-13); a list's bullet doesn't (`- Xitem`).
    let reach = if info.kind.heading_level().is_some() { prefix_end.saturating_add(1) } else { prefix_end };
    let hide_prefix = hide && !reveal.as_ref().is_some_and(|r| r.start < reach && prefix_end > indent);
    let shown = |d: Display| if hide_prefix { d } else { Display::Text };
    match info.kind {
        BlockKind::Normal => {
            // A footnote's definition, `[^label]: text`: the label shows, then ". ".
            if let Some((label, end)) = footnote_def(text) {
                elem = FOOTNOTE_DEF;
                push(0..label.start, vec![FOOTNOTE, MARKER], shown(Display::Hidden));
                push(label.clone(), vec![FOOTNOTE], Display::Text);
                push(label.end..end, vec![MARKER], shown(Display::Replace(". ")));
                prefix = end;
            }
        }
        BlockKind::ListBullet => {
            push(0..indent, Vec::new(), Display::Text);
            push(indent..prefix, vec![BULLET], shown(Display::Replace(BULLET_GLYPH)));
        }
        BlockKind::ListNumbered => {
            push(0..indent, Vec::new(), Display::Text);
            push(indent..prefix, vec![BULLET], Display::Text);
        }
        BlockKind::ListTask { checked } => {
            push(0..indent, Vec::new(), Display::Text);
            // `- ` then `[ ] `.
            let bullet_end = indent.saturating_add(2).min(prefix);
            push(indent..bullet_end, vec![MARKER], shown(Display::Hidden));
            let glyph = if checked { BOX_DONE } else { BOX_EMPTY };
            push(bullet_end..prefix, vec![CHECKBOX], shown(Display::Replace(glyph)));
        }
        _ => push(0..prefix, vec![MARKER], shown(Display::Hidden)),
    }

    let parsed = inline::parse(text, prefix..text.len());
    inline_runs(text, prefix..text.len(), &parsed.marks, mode, hide, reveal.as_ref(), &mut push);
    RenderLine { elem, runs, links: parsed.links, math: None }
}

/// How a piece of a line that a module dresses shows ([`dress`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dress {
    /// Syntax, hidden where the note's own is.
    Syntax,
    /// These nodes around what it already has.
    Node(Elem),
    /// This text in the place of all the piece, whatever it holds, unless `reveal` touches it.
    Said(std::sync::Arc<str>),
}

/// A field's name (`due` in `[due:: 2026-01-02]`), its value.
pub const FIELD_KEY: Elem = Elem::new("span", &["field-key"]);
/// Its value.
pub const FIELD_VALUE: Elem = Elem::new("span", &["field-value"]);
/// A date something is due or planned.
pub const DATE: Elem = Elem::new("span", &["date"]);
/// The same, gone by.
pub const OVERDUE: Elem = Elem::new("span", &["date", "overdue"]);
/// What is said in passing.
pub const DETAIL: Elem = Elem::new("span", &["detail"]);

/// `line` with some of its text dressed: `marks`, in order and apart, by their bytes. A run that a
/// mark covers in part is cut; what was hidden stays hidden. Syntax hides in Reading view, and in
/// Live Preview unless `reveal` touches the mark's whole piece (`around`: its bytes).
pub fn dress(
    line: &mut RenderLine,
    marks: &[(Range<usize>, Range<usize>, Dress)],
    mode: Mode,
    reveal: Option<&Range<usize>>,
) {
    for (range, around, how) in marks {
        if let Dress::Said(text) = how {
            say(line, range, text, mode == Mode::Source || (mode == Mode::LivePreview && touches(reveal, around)));
            continue;
        }
        let mut out = Vec::with_capacity(line.runs.len().saturating_add(2));
        for run in line.runs.drain(..) {
            let (a, b) = (range.start.max(run.range.start), range.end.min(run.range.end));
            if a >= b || run.display != Display::Text {
                out.push(run);
                continue;
            }
            let piece = |r: Range<usize>| Run { range: r, ..run.clone() };
            if run.range.start < a {
                out.push(piece(run.range.start..a));
            }
            let mut dressed = piece(a..b);
            match how {
                Dress::Said(_) => {}
                Dress::Node(elem) => dressed.nodes.push(*elem),
                Dress::Syntax => {
                    dressed.nodes.push(MARKER);
                    let shows = mode == Mode::Source || (mode == Mode::LivePreview && touches(reveal, around));
                    if !shows {
                        dressed.display = Display::Hidden;
                    }
                }
            }
            out.push(dressed);
            if b < run.range.end {
                out.push(piece(b..run.range.end));
            }
        }
        line.runs = out;
    }
}

/// `text` said in the place of the runs `range` holds whole: the first shows it, the others hide.
/// Nothing changes while its source is shown.
fn say(line: &mut RenderLine, range: &Range<usize>, text: &std::sync::Arc<str>, source: bool) {
    let mut first = true;
    let within = |r: &Run| range.start <= r.range.start && r.range.end <= range.end;
    for run in line.runs.iter_mut().filter(|r| !source && within(r)) {
        run.display =
            if std::mem::take(&mut first) { Display::Said(std::sync::Arc::clone(text)) } else { Display::Hidden };
    }
}

/// Strict line breaks (Markdown's rule): whether line `a` and the next line `b` are one
/// paragraph, shown joined by a space. Both are paragraph lines with text (not a heading, a
/// list item, a quote, a table row, a fence, a `$$`, a rule, a footnote's definition or a
/// line of embeds); `a` doesn't end with a hard break (two spaces, or `\`).
pub fn joins_next(a: &Block, b: &Block) -> bool {
    let prose = |x: &Block| {
        let t = x.text.trim();
        x.kind == BlockKind::Normal
            && line::classify(&x.text).kind == BlockKind::Normal
            && !t.is_empty()
            && !t.starts_with(['|', '`', '~', '$'])
            && !t.starts_with("![")
            && !matches!(t, "---" | "***" | "___")
            && footnote_def(&x.text).is_none()
    };
    let hard = a.text.ends_with("  ") || a.text.ends_with('\\');
    prose(a) && prose(b) && !hard
}

/// A footnote's definition, `[^label]: `: the label's range and where the text starts.
pub fn footnote_def(text: &str) -> Option<(Range<usize>, usize)> {
    let rest = text.strip_prefix("[^")?;
    let (label, after) = rest.split_once("]:")?;
    if label.is_empty() || label.contains(|c: char| c.is_whitespace() || c == ']' || c == '[') {
        return None;
    }
    let start = 2usize;
    let end = start.saturating_add(label.len()).saturating_add(2);
    let spaces = after.len().saturating_sub(after.trim_start_matches([' ', '\t']).len());
    Some((start..start.saturating_add(label.len()), end.saturating_add(spaces)))
}

/// A token's style node.
fn token_elem(t: code::Token) -> Elem {
    match t {
        code::Token::Keyword => Elem::new("span", &["code-keyword"]),
        code::Token::String => Elem::new("span", &["code-string"]),
        code::Token::Comment => Elem::new("span", &["code-comment"]),
        code::Token::Number => Elem::new("span", &["code-number"]),
        code::Token::Literal => Elem::new("span", &["code-literal"]),
        code::Token::Type => Elem::new("span", &["code-type"]),
        code::Token::Function => Elem::new("span", &["code-function"]),
        code::Token::Variable => Elem::new("span", &["code-variable"]),
        code::Token::Property => Elem::new("span", &["code-property"]),
    }
}

/// A line inside a fenced code block of a language Pyrite knows (see [`code::lines`]): a
/// `pre` whose tokens are `span.code-*` nodes, the same in every mode.
pub fn render_code_line(block: &Block, code: code::CodeLine) -> RenderLine {
    let text = block.text.as_str();
    let mut runs = Vec::new();
    let mut at = 0usize;
    for (range, token) in code::highlight(text, code).0 {
        if range.start > at {
            runs.push(Run { range: at..range.start, nodes: Vec::new(), display: Display::Text, cell: None });
        }
        at = range.end;
        runs.push(Run { range, nodes: vec![token_elem(token)], display: Display::Text, cell: None });
    }
    if at < text.len() {
        runs.push(Run { range: at..text.len(), nodes: Vec::new(), display: Display::Text, cell: None });
    }
    RenderLine { elem: PRE, runs, links: Vec::new(), math: None }
}

/// A line of a `$$` block (see [`math::blocks`]), a `div.math-block` (in a quote, the quote's
/// `blockquote`). Rendered (Reading
/// view, Live Preview with the selection outside the block), every line is hidden and the
/// first carries the block's TeX in [`RenderLine::math`]; otherwise the source shows as
/// `span.math`.
pub fn render_math_line(block: &Block, first: bool, tex: &str, mode: Mode, active: bool) -> RenderLine {
    let text = block.text.as_str();
    let hide = mode == Mode::Reading || (mode == Mode::LivePreview && !active);
    let mut runs = Vec::new();
    if !text.is_empty() {
        let display = if hide { Display::Hidden } else { Display::Text };
        runs.push(Run { range: 0..text.len(), nodes: vec![MATH], display, cell: None });
    }
    let math = (hide && first).then(|| tex.to_string());
    // In a quote, the formula is the quote's (a callout's: see [`callout_elem`]).
    let elem = if block.kind == BlockKind::Quote { QUOTE } else { MATH_BLOCK };
    RenderLine { elem, runs, links: Vec::new(), math }
}

/// A callout's line's element: its title line's, or its body's.
pub fn callout_elem(kind: callout::CalloutType, title: bool) -> Elem {
    let found = CALLOUT_ELEMS.iter().find(|(c, _, _)| *c == kind.class).or(CALLOUT_ELEMS.first());
    found.map_or(QUOTE, |(_, t, b)| if title { *t } else { *b })
}

/// Each callout class: its title line's element and its body lines'.
const CALLOUT_ELEMS: &[(&str, Elem, Elem)] = &[
    (
        "callout-note",
        Elem::new("blockquote", &["callout", "callout-title", "callout-note"]),
        Elem::new("blockquote", &["callout", "callout-note"]),
    ),
    (
        "callout-abstract",
        Elem::new("blockquote", &["callout", "callout-title", "callout-abstract"]),
        Elem::new("blockquote", &["callout", "callout-abstract"]),
    ),
    (
        "callout-info",
        Elem::new("blockquote", &["callout", "callout-title", "callout-info"]),
        Elem::new("blockquote", &["callout", "callout-info"]),
    ),
    (
        "callout-todo",
        Elem::new("blockquote", &["callout", "callout-title", "callout-todo"]),
        Elem::new("blockquote", &["callout", "callout-todo"]),
    ),
    (
        "callout-tip",
        Elem::new("blockquote", &["callout", "callout-title", "callout-tip"]),
        Elem::new("blockquote", &["callout", "callout-tip"]),
    ),
    (
        "callout-success",
        Elem::new("blockquote", &["callout", "callout-title", "callout-success"]),
        Elem::new("blockquote", &["callout", "callout-success"]),
    ),
    (
        "callout-question",
        Elem::new("blockquote", &["callout", "callout-title", "callout-question"]),
        Elem::new("blockquote", &["callout", "callout-question"]),
    ),
    (
        "callout-warning",
        Elem::new("blockquote", &["callout", "callout-title", "callout-warning"]),
        Elem::new("blockquote", &["callout", "callout-warning"]),
    ),
    (
        "callout-failure",
        Elem::new("blockquote", &["callout", "callout-title", "callout-failure"]),
        Elem::new("blockquote", &["callout", "callout-failure"]),
    ),
    (
        "callout-danger",
        Elem::new("blockquote", &["callout", "callout-title", "callout-danger"]),
        Elem::new("blockquote", &["callout", "callout-danger"]),
    ),
    (
        "callout-bug",
        Elem::new("blockquote", &["callout", "callout-title", "callout-bug"]),
        Elem::new("blockquote", &["callout", "callout-bug"]),
    ),
    (
        "callout-example",
        Elem::new("blockquote", &["callout", "callout-title", "callout-example"]),
        Elem::new("blockquote", &["callout", "callout-example"]),
    ),
    (
        "callout-quote",
        Elem::new("blockquote", &["callout", "callout-title", "callout-quote"]),
        Elem::new("blockquote", &["callout", "callout-quote"]),
    ),
];

/// A line of a callout (see [`callout::callouts`]). The first line (`title`) shows the title
/// written, else the type's name; its `> [!type]±` is syntax. The other lines render as quote
/// lines. Every line is a `blockquote.callout` with the type's class.
pub fn render_callout_line(
    block: &Block,
    kind: callout::CalloutType,
    title: bool,
    mode: Mode,
    active: bool,
) -> RenderLine {
    let elem = callout_elem(kind, title);
    let header = if title { callout::header(&block.text) } else { None };
    let Some(h) = header else {
        let mut rl = render_line(block, mode, active);
        rl.elem = elem;
        return rl;
    };
    let reveal = active.then_some(ALL);
    let text = block.text.as_str();
    let hide = mode == Mode::Reading || (mode == Mode::LivePreview && !active);
    let syntax = if hide { Display::Hidden } else { Display::Text };
    let mut runs = Vec::new();
    let mut push = |range: Range<usize>, nodes: Vec<Elem>, display: Display| {
        if range.end > range.start {
            runs.push(Run { range, nodes, display, cell: None });
        }
    };
    // Rendered, the quote's `>` makes room for the type's icon (`span.callout-icon`).
    if hide {
        push(0..h.marker.start, vec![CALLOUT_ICON], Display::Replace(ICON_SLOT));
    } else {
        push(0..h.marker.start, vec![MARKER], syntax.clone());
    }
    // A foldable callout's chevron (`span.callout-fold`) follows its title.
    let chevron = (hide && h.fold.is_some()).then(|| Run {
        range: text.len()..text.len(),
        nodes: vec![CALLOUT_FOLD],
        display: Display::Replace(ICON_SLOT_AFTER),
        cell: None,
    });
    if h.title.is_empty() && hide {
        // No title written: the type's name stands for it (as written when Pyrite doesn't
        // know the type).
        push(h.marker.start..h.name.start, vec![MARKER], Display::Hidden);
        let name = if kind.title.is_empty() { Display::Text } else { Display::Replace(kind.title) };
        push(h.name.clone(), Vec::new(), name);
        push(h.name.end..text.len(), vec![MARKER], Display::Hidden);
        runs.extend(chevron);
        return RenderLine { elem, runs, links: Vec::new(), math: None };
    }
    push(h.marker.start..h.title.start, vec![MARKER], syntax);
    let parsed = inline::parse(text, h.title.clone());
    inline_runs(text, h.title.clone(), &parsed.marks, mode, hide, reveal.as_ref(), &mut push);
    runs.extend(chevron);
    RenderLine { elem, runs, links: parsed.links, math: None }
}

/// A row of a GFM table (see [`table::tables`]): the pipes and the spaces around cells are
/// syntax (hidden when the table is rendered: the painter aligns the cells), each cell's
/// content is parsed like a line's and sits in a `th` (header) or `td` node. A delimiter row
/// is all syntax.
pub fn render_table_row(block: &Block, role: table::Role, mode: Mode, active: bool) -> RenderLine {
    if active && mode == Mode::LivePreview {
        return table_row(block, role, Mode::Source, None);
    }
    table_row(block, role, mode, None)
}

/// A table row as Live Preview shows it while it is edited (owner's request, 2026-11-03: a
/// table is always rendered, used as a table): the pipes stay hidden, each cell shows the
/// syntax of the elements `reveal` (the selection's part in the row) touches.
pub fn render_table_row_at(block: &Block, role: table::Role, mode: Mode, reveal: Option<Range<usize>>) -> RenderLine {
    table_row(block, role, mode, reveal.filter(|_| mode == Mode::LivePreview))
}

fn table_row(block: &Block, role: table::Role, mode: Mode, reveal: Option<Range<usize>>) -> RenderLine {
    let text = block.text.as_str();
    let hide = mode != Mode::Source;
    let elem = match role {
        table::Role::Header => Elem::new("tr", &["head"]),
        table::Role::Delimiter => Elem::new("tr", &["delimiter"]),
        table::Role::Body => Elem::new("tr", &[]),
    };
    let syntax = if hide { Display::Hidden } else { Display::Text };
    let mut runs: Vec<Run> = Vec::new();
    if role == table::Role::Delimiter {
        if !text.is_empty() {
            runs.push(Run { range: 0..text.len(), nodes: vec![MARKER], display: syntax, cell: None });
        }
        return RenderLine { elem, runs, links: Vec::new(), math: None };
    }
    let cell_elem = if role == table::Role::Header { Elem::new("th", &[]) } else { Elem::new("td", &[]) };
    let mut links = Vec::new();
    let mut at = 0usize;
    let rooms = table::rooms(text);
    for (k, cell) in table::cells(text).into_iter().enumerate() {
        let cell = with_typed_spaces(cell, rooms.get(k), reveal.as_ref());
        if cell.start > at {
            runs.push(Run { range: at..cell.start, nodes: vec![MARKER], display: syntax.clone(), cell: None });
        }
        let parsed = inline::parse(text, cell.clone());
        let before = runs.len();
        let mut push = |range: Range<usize>, nodes: Vec<Elem>, display: Display| {
            if range.end > range.start {
                let mut path = vec![cell_elem];
                path.extend(nodes);
                runs.push(Run { range, nodes: path, display, cell: Some(k) });
            }
        };
        inline_runs(text, cell.clone(), &parsed.marks, mode, hide, reveal.as_ref(), &mut push);
        if runs.len() == before {
            // An empty cell still has a place in its row.
            runs.push(Run {
                range: cell.start..cell.start,
                nodes: vec![cell_elem],
                display: Display::Text,
                cell: Some(k),
            });
        }
        links.extend(parsed.links);
        at = cell.end;
    }
    if at < text.len() {
        runs.push(Run { range: at..text.len(), nodes: vec![MARKER], display: syntax, cell: None });
    }
    RenderLine { elem, runs, links, math: None }
}

/// A cell's text and, when the caret is after it in the cell's room, the spaces up to the caret:
/// a space just typed after a word shows, the caret after it.
fn with_typed_spaces(cell: Range<usize>, room: Option<&Range<usize>>, caret: Option<&Range<usize>>) -> Range<usize> {
    match (room, caret) {
        (Some(room), Some(c)) if c.is_empty() && !cell.is_empty() && c.start > cell.end && c.start <= room.end => {
            cell.start..c.start
        }
        _ => cell,
    }
}

/// Split `text[from..]` at every mark boundary; each piece gets the nodes of the marks that
/// cover it, wrappers outermost.
/// `hide`: the syntax is hidden, except that of the elements `reveal` touches.
fn inline_runs(
    text: &str,
    span: Range<usize>,
    marks: &[inline::Mark],
    mode: Mode,
    hide: bool,
    reveal: Option<&Range<usize>>,
    push: &mut impl FnMut(Range<usize>, Vec<Elem>, Display),
) {
    // The elements whose syntax shows: those the caret or the selection touches.
    let open: Vec<&Range<usize>> = marks
        .iter()
        .filter(|m| !matches!(m.kind, Kind::Marker | Kind::Url) && touches(reveal, &m.range))
        .map(|m| &m.range)
        .collect();
    // A piece of syntax shows when the caret touches it, or it belongs to an open element
    // (inside it, or right against it: `$` around a formula whose mark is its TeX only).
    let revealed = |a: usize, b: usize| {
        touches(reveal, &(a..b)) || open.iter().any(|r| (r.start <= a && b <= r.end) || a == r.end || b == r.start)
    };
    let (from, to) = (span.start, span.end.min(text.len()));
    let mut cuts: Vec<usize> = vec![from, to];
    for m in marks {
        cuts.push(m.range.start);
        cuts.push(m.range.end);
    }
    cuts.retain(|c| *c >= from && *c <= to);
    cuts.sort_unstable();
    cuts.dedup();
    for w in cuts.windows(2) {
        let (Some(&a), Some(&b)) = (w.first(), w.get(1)) else { continue };
        let mut covering: Vec<Kind> =
            marks.iter().filter(|m| m.range.start <= a && b <= m.range.end).map(|m| m.kind).collect();
        covering.sort_unstable();
        covering.dedup();
        // A link's destination is syntax too: Live Preview shows only the link text.
        let marker = covering.contains(&Kind::Marker) || covering.contains(&Kind::Url);
        let in_comment = covering.contains(&Kind::Comment) || is_comment_marker(marks, a, b);
        // A backslash escape is syntax too: CommonMark's Reading view shows the sign alone.
        let escape = covering.contains(&Kind::Escape);
        let shut = hide && !revealed(a, b);
        let display = if (marker && shut) || ((in_comment || escape) && mode == Mode::Reading) {
            Display::Hidden
        } else {
            Display::Text
        };
        let math = shut && display == Display::Text && covering.contains(&Kind::Math);
        // A highlight takes its colour from the emoji after its `==` (Obsidian 1.14).
        let color = || {
            let mark = marks.iter().find(|m| m.kind == Kind::Highlight && m.range.start <= a && b <= m.range.end)?;
            inline::highlight_color(text, mark.range.start.saturating_add(2)).and_then(|(i, _)| MARK_COLORS.get(i))
        };
        let nodes = covering
            .into_iter()
            .map(|k| match k {
                Kind::Math if math => MATH_INLINE,
                Kind::Highlight => color().copied().unwrap_or_else(|| elem_of(k)),
                _ => elem_of(k),
            })
            .collect();
        push(a..b, nodes, if math { Display::Math } else { display });
    }
}

/// The `%%` around a comment (hidden in Reading view with the comment).
fn is_comment_marker(marks: &[inline::Mark], a: usize, b: usize) -> bool {
    marks.iter().any(|m| m.kind == Kind::Comment && (m.range.start == b || m.range.end == a))
        && marks.iter().any(|m| m.kind == Kind::Marker && m.range.start <= a && b <= m.range.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_model::Document;

    fn line(text: &str, mode: Mode, active: bool) -> RenderLine {
        let d = Document::from_text(text).unwrap_or_default();
        render_line(d.block(0).unwrap_or(&Block::default()), mode, active)
    }

    fn shown(text: &str, mode: Mode, active: bool) -> String {
        line(text, mode, active).shown(text).0
    }

    /// Live Preview with the caret at `at`.
    fn at(text: &str, at: usize) -> String {
        let d = Document::from_text(text).unwrap_or_default();
        render_line_at(d.block(0).unwrap_or(&Block::default()), Mode::LivePreview, Some(at..at)).shown(text).0
    }

    /// Strict line breaks: a paragraph's lines join; two spaces, a blank line or another kind
    /// of line break it.
    #[test]
    fn paragraph_lines_join_under_strict_line_breaks() {
        let d =
            Document::from_text("one\ntwo  \nthree\\\nfour\n\nfive\n- item\n# h\n| a |\nsix\n$$").unwrap_or_default();
        let j = |i: usize| joins_next(d.block(i).unwrap(), d.block(i + 1).unwrap());
        assert!(j(0), "one + two");
        assert!(!j(1), "two spaces break");
        assert!(!j(2), "a backslash breaks");
        assert!(!j(3) && !j(4), "a blank line");
        assert!(!j(5) && !j(6) && !j(7) && !j(8) && !j(9), "other kinds of lines");
    }

    /// Owner's request (2026-11-03): Live Preview shows the syntax of the element the caret
    /// touches, not the whole line's.
    #[test]
    fn live_preview_shows_the_syntax_the_caret_touches() {
        let t = "a **b** c [[x]] $y$";
        assert_eq!(at(t, 1), "a b c x y", "the caret touches nothing");
        assert_eq!(at(t, 4), "a **b** c x y", "inside the bold word");
        assert_eq!(at(t, 2), "a **b** c x y", "against its asterisks");
        assert_eq!(at(t, 7), "a **b** c x y", "right after them");
        assert_eq!(at(t, 12), "a b c [[x]] y", "in the link");
        assert_eq!(at(t, 18), "a b c x $y$", "in the formula");
        // A list item: the bullet as soon as the caret is past `- `.
        let bullet = format!("{BULLET_GLYPH}Ma liste");
        assert_eq!(at("- Ma liste", 2), bullet);
        assert_eq!(at("- Ma liste", 0), "- Ma liste");
        assert_eq!(at("- Ma liste", 1), "- Ma liste");
        assert_eq!(at("- **Ma** liste", 9), format!("{BULLET_GLYPH}Ma liste"), "the bold word is elsewhere");
        assert_eq!(at("# Title", 3), "Title");
        assert_eq!(at("# Title", 1), "# Title");
        // A heading's `#` with the caret where its text starts (`## X`).
        assert_eq!(at("## Title", 3), "## Title");
        assert_eq!(at("## Title", 2), "## Title");
        assert_eq!(at("## Title", 4), "Title");
        assert_eq!(at("> quote", 3), "quote");
        assert_eq!(at("- [ ] task", 7), format!("{BOX_EMPTY}task"));
        assert_eq!(at("- [ ] task", 3), "- [ ] task");
        // A selection shows the syntax of every element it touches.
        let d = Document::from_text(t).unwrap_or_default();
        let b = d.block(0).unwrap_or(&Block::default()).clone();
        assert_eq!(render_line_at(&b, Mode::LivePreview, Some(3..12)).shown(t).0, "a **b** c [[x]] y");
        // Reading view and Source mode don't move with the caret.
        assert_eq!(render_line_at(&b, Mode::Reading, Some(4..4)).shown(t).0, "a b c x y");
        assert_eq!(render_line_at(&b, Mode::Source, None).shown(t).0, t);
    }

    /// Callouts (#18): the first line shows its title (or the type's name), the body renders
    /// as quote lines; every line is a `blockquote.callout` of its type; the caret's line in
    /// Live Preview and Source mode show the syntax.
    #[test]
    fn callout_lines_show_their_title() {
        let doc =
            Document::from_text("> [!warning]- Mind **the** gap\n> body [[Link]]\n> [!faq]\n> [!custom]").unwrap();
        let cs = callout::callouts(&doc);
        let render = |i: usize, mode: Mode, active: bool| {
            let c = cs.iter().find(|c| c.blocks.contains(&i)).unwrap();
            let b = doc.block(i).unwrap();
            let rl = render_callout_line(b, c.kind, i == c.blocks.start, mode, active);
            (rl.shown(&b.text).0, rl.elem)
        };
        let (text, elem) = render(0, Mode::LivePreview, false);
        // The icon's room before the title, a foldable callout's chevron after it.
        assert_eq!(text, format!("{ICON_SLOT}Mind the gap{ICON_SLOT_AFTER}"));
        let b0 = doc.block(0).unwrap();
        let rl = render_callout_line(b0, cs[0].kind, true, Mode::Reading, false);
        assert_eq!(rl.runs.first().map(|r| (r.range.clone(), r.nodes.clone())), Some((0..2, vec![CALLOUT_ICON])));
        assert_eq!(rl.runs.last().map(|r| (r.range.clone(), r.nodes.clone())), Some((30..30, vec![CALLOUT_FOLD])));
        assert_eq!(elem.classes, &["callout", "callout-title", "callout-warning"]);
        assert_eq!(render(0, Mode::LivePreview, true).0, "> [!warning]- Mind **the** gap");
        let (text, elem) = render(1, Mode::Reading, false);
        assert_eq!((text.as_str(), elem.classes), ("body Link", &["callout", "callout-warning"][..]));
        assert_eq!(render(2, Mode::Reading, false).0, format!("{ICON_SLOT}Faq"), "not foldable: no chevron");
        assert_eq!(render(3, Mode::Reading, false).0, format!("{ICON_SLOT}custom"), "an unknown type shows as written");
        assert_eq!(render(3, Mode::Source, false).0, "> [!custom]");
    }

    /// Footnotes (#18): a reference shows its label (a raised `span.footnote`), a definition
    /// line is a `p.footnote-def` showing "label. text"; the caret's line shows the syntax.
    #[test]
    fn footnotes_show_their_labels() {
        assert_eq!(shown("Fact[^1] and[^note].", Mode::LivePreview, false), "Fact1 andnote.");
        assert_eq!(shown("Fact[^1].", Mode::LivePreview, true), "Fact[^1].");
        let r = line("Fact[^1].", Mode::Reading, false);
        let label = r.runs.iter().find(|run| run.range == (6..7)).map(|run| run.nodes.clone());
        assert_eq!(label, Some(vec![FOOTNOTE]));
        let d = line("[^1]: The **source**.", Mode::Reading, false);
        assert_eq!(d.elem, FOOTNOTE_DEF);
        assert_eq!(d.shown("[^1]: The **source**.").0, "1. The source.");
        assert_eq!(shown("[^1]: x", Mode::LivePreview, true), "[^1]: x");
        assert_eq!(line("[^a b]: x", Mode::Reading, false).elem, P);
        assert_eq!(footnote_def("[^]: x"), None);
    }

    /// Code blocks of a known language (#18): tokens become `span.code-*` runs covering the
    /// line; an unknown language stays one plain run.
    #[test]
    fn code_lines_are_highlighted() {
        let doc = Document::from_text(
            "```rust
let x = 1; // one
```
```text
let x
```",
        )
        .unwrap();
        let lines = code::lines(&doc);
        let c = lines[1].unwrap();
        let r = render_code_line(doc.block(1).unwrap(), c);
        assert_eq!(r.elem, PRE);
        let classes: Vec<_> = r.runs.iter().map(|run| run.nodes.first().map(|e| e.classes[0])).collect();
        assert_eq!(classes, vec![Some("code-keyword"), None, Some("code-number"), None, Some("code-comment")]);
        assert_eq!(r.shown(&doc.block(1).unwrap().text).0, "let x = 1; // one");
        assert_eq!(lines[4], None);
    }

    /// Math (#18): rendered inline math is one `span.math-inline` run shown as math (its text
    /// is the linear form); the caret's line shows the TeX; a `$$` block hides its lines and
    /// carries its TeX on the first.
    #[test]
    fn math_renders_unless_edited() {
        let t = r"Area $\pi r^2$ here";
        let r = line(t, Mode::LivePreview, false);
        let run = r.runs.iter().find(|run| run.display == Display::Math).unwrap();
        assert_eq!(run.nodes, vec![MATH_INLINE]);
        assert_eq!(&t[run.range.clone()], r"\pi r^2");
        assert_eq!(r.shown(t).0, "Area πr² here");
        assert_eq!(shown(t, Mode::LivePreview, true), t);
        assert!(line(t, Mode::Source, false).runs.iter().all(|run| run.display != Display::Math));

        let doc = Document::from_text("$$\n\\frac{a}{b}\n$$").unwrap();
        let blocks = math::blocks(&doc);
        let mb = blocks.first().unwrap();
        let first = render_math_line(doc.block(0).unwrap(), true, &mb.tex, Mode::Reading, false);
        assert_eq!(first.elem, MATH_BLOCK);
        assert_eq!(first.math.as_deref(), Some("\\frac{a}{b}"));
        assert_eq!(first.shown("$$").0, "a/b");
        let body = render_math_line(doc.block(1).unwrap(), false, &mb.tex, Mode::Reading, false);
        assert_eq!((body.shown(&doc.block(1).unwrap().text).0.as_str(), body.math.is_none()), ("", true));
        let editing = render_math_line(doc.block(1).unwrap(), false, &mb.tex, Mode::LivePreview, true);
        assert_eq!(editing.shown(&doc.block(1).unwrap().text).0, "\\frac{a}{b}");
    }

    #[test]
    fn runs_cover_the_whole_line_in_order() {
        for text in
            ["", "plain", "## **Bold** [[Note|alias]] `c`", "  - [x] done ==yes==", "> quote *em*", "[^1]: a[^2]"]
        {
            let r = line(text, Mode::Source, false);
            let mut at = 0;
            for run in &r.runs {
                assert_eq!(run.range.start, at, "{text:?}: {:?}", r.runs);
                at = run.range.end;
            }
            assert_eq!(at, text.len(), "{text:?}");
        }
    }

    #[test]
    fn live_preview_hides_syntax_except_on_the_caret_line() {
        let t = "## A **bold** [[Note|alias]] and [site](https://x.org)";
        assert_eq!(shown(t, Mode::LivePreview, false), "A bold alias and site");
        assert_eq!(shown(t, Mode::LivePreview, true), t);
        assert_eq!(shown(t, Mode::Source, false), t);
        assert_eq!(shown("- item", Mode::LivePreview, false), format!("{BULLET_GLYPH}item"));
        assert_eq!(shown("- [x] done", Mode::LivePreview, false), format!("{BOX_DONE}done"));
        assert_eq!(shown("1. first", Mode::LivePreview, false), "1. first");
        assert_eq!(shown("a %%secret%% b", Mode::LivePreview, false), "a secret b");
        assert_eq!(shown("a %%secret%% b", Mode::Reading, false), "a  b");
        assert_eq!(shown(r"\*not em\*", Mode::Reading, false), "*not em*");
        assert_eq!(shown(r"\*not em\*", Mode::LivePreview, false), r"\*not em\*");
    }

    #[test]
    fn table_rows_hide_their_pipes_when_rendered() {
        let d = Document::from_text("| A | **B** |\n| - | - |\n| 1 |  |").unwrap_or_default();
        let b = |i: usize| d.block(i).cloned().unwrap_or_default();
        let head = render_table_row(&b(0), table::Role::Header, Mode::LivePreview, false);
        assert_eq!(head.elem, Elem::new("tr", &["head"]));
        assert_eq!(head.shown(&b(0).text).0, "AB");
        let cells: Vec<Option<usize>> = head.runs.iter().map(|r| r.cell).collect();
        assert_eq!(cells, vec![None, Some(0), None, Some(1), Some(1), Some(1), None]);
        assert_eq!(head.runs.get(1).map(|r| r.nodes.clone()), Some(vec![Elem::new("th", &[])]));
        assert_eq!(
            render_table_row(&b(0), table::Role::Header, Mode::LivePreview, true).shown(&b(0).text).0,
            b(0).text
        );
        let delim = render_table_row(&b(1), table::Role::Delimiter, Mode::Reading, false);
        assert_eq!(delim.shown(&b(1).text).0, "");
        // The empty second cell still exists.
        let body = render_table_row(&b(2), table::Role::Body, Mode::LivePreview, false);
        assert!(body.runs.iter().any(|r| r.cell == Some(1)));
        // A space typed after a cell's text shows while the caret is after it (owner's bug,
        // 2026-12-02); the padding before the pipe stays hidden otherwise.
        let typed = Block::new("| Ave  | b |");
        let shown = |caret: Option<Range<usize>>| {
            render_table_row_at(&typed, table::Role::Body, Mode::LivePreview, caret).shown(&typed.text).0
        };
        assert_eq!(shown(Some(6..6)), "Ave b");
        assert_eq!(shown(Some(5..5)), "Aveb");
        assert_eq!(shown(None), "Aveb");
    }

    #[test]
    fn elements_and_nodes() {
        let r = line("- [x] **[[N]]**", Mode::Source, false);
        assert_eq!(r.elem, DONE);
        let n = r.runs.iter().find(|run| run.range == (10..11)).map(|run| run.nodes.clone());
        assert_eq!(n, Some(vec![elem_of(Kind::WikiLink), elem_of(Kind::Strong)]));
        let d = Document::from_text("```\n# x\n```").unwrap_or_default();
        let b = d.block(1).cloned().unwrap_or_default();
        assert_eq!(render_line(&b, Mode::LivePreview, false).elem, PRE);
        assert_eq!(render_line(&b, Mode::LivePreview, false).shown(&b.text).0, "# x");
    }

    /// Obsidian 1.14's coloured highlights: the emoji after `==` names the colour, a class of
    /// `mark`, and hides with the `==` (shown in Source mode).
    #[test]
    fn a_highlight_takes_its_colour_from_its_emoji() {
        let text = "a ==🔵blue== ==plain== ==🟣==";
        assert_eq!(shown(text, Mode::Reading, false), "a blue plain 🟣");
        assert_eq!(shown(text, Mode::Source, false), text);
        let r = line(text, Mode::Reading, false);
        let nodes = |word: &str| {
            let at = text.find(word).unwrap_or_default();
            r.runs.iter().find(|run| run.range.start == at).map(|run| run.nodes.clone())
        };
        assert_eq!(nodes("blue=="), Some(vec![Elem::new("mark", &["blue"])]));
        assert_eq!(nodes("plain"), Some(vec![elem_of(Kind::Highlight)]));
    }
}
