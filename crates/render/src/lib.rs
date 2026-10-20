//! L3: how a note looks, without painting it. A block (one Markdown source line) becomes a
//! [`RenderLine`]: the line's element (`h2`, `li.task.done`, `pre`…) and contiguous [`Run`]s
//! that cover its whole text, each with the style nodes it sits in (`a.wikilink > strong`,
//! `span.marker`…) and how to show it in the current [`Mode`] (as is, hidden, or replaced by
//! a glyph such as a bullet).
//!
//! The desktop editor paints runs with egui; an HTML export or an agent can walk the same runs.
//! Styles come from `pyrite-style` (the nodes are its vocabulary); offsets are the block's
//! source offsets, so a caret or a click maps straight back to the document.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod inline;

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
    pub tag: &'static str,
    pub classes: &'static [&'static str],
}

impl Elem {
    pub const fn new(tag: &'static str, classes: &'static [&'static str]) -> Elem {
        Elem { tag, classes }
    }
}

/// How a run shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "text")]
pub enum Display {
    Text,
    Hidden,
    /// Shown as this text instead (a bullet for `- `, a box for `[ ]`).
    Replace(&'static str),
}

/// A piece of the line with one style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Run {
    pub range: Range<usize>,
    /// Style nodes from the line element down (the line element itself excluded).
    pub nodes: Vec<Elem>,
    pub display: Display,
}

/// A rendered line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RenderLine {
    /// The line's element: `p`, `h1`…`h6`, `blockquote`, `li`, `pre`.
    pub elem: Elem,
    pub runs: Vec<Run>,
    #[serde(skip)]
    pub links: Vec<LinkSpan>,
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
                Display::Text => source.get(r.range.clone()).unwrap_or(""),
                Display::Replace(s) => s,
            };
            let start = text.len();
            text.push_str(piece);
            map.push((start..text.len(), r.range.clone()));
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
const PRE: Elem = Elem::new("pre", &[]);
const FENCE: Elem = Elem::new("pre", &["fence"]);

const MARKER: Elem = Elem::new("span", &["marker"]);
const BULLET: Elem = Elem::new("span", &["bullet"]);
const CHECKBOX: Elem = Elem::new("span", &["checkbox"]);

/// What a bullet and a checkbox look like when their Markdown is hidden.
pub const BULLET_GLYPH: &str = "•  ";
pub const BOX_EMPTY: &str = "☐ ";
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

/// Render one block. `active`: the caret is on this line (Live Preview shows its syntax).
pub fn render_line(block: &Block, mode: Mode, active: bool) -> RenderLine {
    let text = block.text.as_str();
    let hide = mode == Mode::Reading || (mode == Mode::LivePreview && !active);
    let mut runs = Vec::new();
    let mut push = |range: Range<usize>, nodes: Vec<Elem>, display: Display| {
        if range.end > range.start {
            runs.push(Run { range, nodes, display });
        }
    };

    if block.kind == BlockKind::CodeBlock {
        let elem = if line::fence_open(text).is_some() { FENCE } else { PRE };
        push(0..text.len(), Vec::new(), Display::Text);
        return RenderLine { elem, runs, links: Vec::new() };
    }

    let info = line::classify(text);
    let elem = match info.kind {
        BlockKind::Normal => P,
        BlockKind::Quote => QUOTE,
        BlockKind::ListBullet => UL,
        BlockKind::ListNumbered => OL,
        BlockKind::ListTask { checked: false } => TASK,
        BlockKind::ListTask { checked: true } => DONE,
        k => k.heading_level().and_then(|l| H.get(usize::from(l).saturating_sub(1)).copied()).unwrap_or(P),
    };

    // The prefix: indent, then the marker.
    let indent = info.indent;
    let prefix = info.prefix_len;
    let shown = |d: Display| if hide { d } else { Display::Text };
    match info.kind {
        BlockKind::Normal => {}
        BlockKind::ListBullet => {
            push(0..indent, Vec::new(), Display::Text);
            let glyph = if hide { Display::Replace(BULLET_GLYPH) } else { Display::Text };
            push(indent..prefix, vec![BULLET], glyph);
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
    inline_runs(text, prefix, &parsed.marks, mode, hide, &mut push);
    RenderLine { elem, runs, links: parsed.links }
}

/// Split `text[from..]` at every mark boundary; each piece gets the nodes of the marks that
/// cover it, wrappers outermost.
fn inline_runs(
    text: &str,
    from: usize,
    marks: &[inline::Mark],
    mode: Mode,
    hide: bool,
    push: &mut impl FnMut(Range<usize>, Vec<Elem>, Display),
) {
    let mut cuts: Vec<usize> = vec![from, text.len()];
    for m in marks {
        cuts.push(m.range.start);
        cuts.push(m.range.end);
    }
    cuts.retain(|c| *c >= from && *c <= text.len());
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
        let display =
            if (marker && hide) || (in_comment && mode == Mode::Reading) { Display::Hidden } else { Display::Text };
        let nodes = covering.into_iter().map(elem_of).collect();
        push(a..b, nodes, display);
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

    #[test]
    fn runs_cover_the_whole_line_in_order() {
        for text in ["", "plain", "## **Bold** [[Note|alias]] `c`", "  - [x] done ==yes==", "> quote *em*"] {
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
}
