//! A line made into styled pieces: its Markdown rendered for the view (what Live Preview shows
//! of the syntax, a table's cells, a callout's title), each run dressed by the theme. The
//! pieces are what [`super::run`] lays out as one text.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use pyrite_engine::Session;
use pyrite_engine::model::Block;
use pyrite_engine::model::line::Direction;
use pyrite_engine::render::footnote::{self, Footnotes};
use pyrite_engine::render::{
    Display, Elem, Mode, RenderLine, math, render_callout_line, render_code_line, render_line, render_line_at,
    render_math_line, render_table_row,
};
use pyrite_engine::style::{ComputedStyle, Node};

use super::EDITOR;
use super::layout::Kind;
use super::paint::MathLook;
use crate::look::{Look, tint};

/// A line to show, and how: what its pieces are made from.
#[derive(Clone, Copy)]
pub(super) struct Showing<'a> {
    pub(super) block: &'a Block,
    pub(super) kind: Kind,
    /// The TeX of the `$$` block it is in (empty outside one).
    pub(super) tex: &'a str,
    pub(super) mode: Mode,
    /// The selection touches it: it shows as it is written.
    pub(super) active: bool,
    /// The part of it the selection touches: Live Preview shows the syntax there, not all of it.
    pub(super) reveal: Option<(usize, usize)>,
    /// The note's footnotes, for their numbers (Reading view).
    pub(super) notes: Option<&'a Footnotes>,
    /// Where the modules that dress lines are, when some do.
    pub(super) dressers: Option<&'a Session>,
}

/// A line's pieces and what dresses the line itself.
pub(super) struct Dressed {
    pub(super) pieces: Vec<Piece>,
    pub(super) style: Arc<ComputedStyle>,
    /// Its `::selection`.
    pub(super) selection: Arc<ComputedStyle>,
    pub(super) rendered: RenderLine,
}

impl<'a> Showing<'a> {
    /// The line away from the selection, outside a formula, its footnotes not numbered.
    pub(super) fn away(block: &'a Block, kind: Kind, mode: Mode) -> Self {
        Showing { block, kind, tex: "", mode, active: false, reveal: None, notes: None, dressers: None }
    }

    /// The line's Markdown as runs: which characters show, and with which elements.
    fn rendered(&self) -> RenderLine {
        let Showing { block, mode, active, reveal, .. } = *self;
        let mut line = match (self.kind, self.notes) {
            (Kind::Footnote, Some(n)) => footnote::render_footnote(block, n),
            // An active line shows the syntax of what the selection touches, not all of it.
            (Kind::Line, _) if active => {
                render_line_at(block, mode, Some(reveal.map_or(pyrite_engine::render::ALL, |(a, b)| a..b)))
            }
            (Kind::Line | Kind::Footnote, _) => render_line(block, mode, active),
            (Kind::Row(role), _) if mode == Mode::LivePreview => {
                pyrite_engine::render::render_table_row_at(block, role, mode, reveal.map(|(a, b)| a..b))
            }
            (Kind::Row(role), _) => render_table_row(block, role, mode, active),
            (Kind::Callout { kind, title, .. }, _) => render_callout_line(block, kind, title, mode, active),
            (Kind::Code { line: Some(c), .. }, _) => render_code_line(block, c),
            (Kind::Code { line: None, .. }, _) => render_line(block, mode, active),
            (Kind::Math { first, active, callout, .. }, _) => {
                let mut line = render_math_line(block, first, self.tex, mode, active);
                // In a callout, the formula is in its box.
                if let Some(c) = callout {
                    line.elem = pyrite_engine::render::callout_elem(c, false);
                }
                line
            }
            (Kind::Diagram(error), _) => diagram_line(block, error),
        };
        // Reading view numbers the footnotes.
        if let Some(n) = self.notes.filter(|_| mode == Mode::Reading && self.kind != Kind::Footnote) {
            footnote::renumber(&mut line, &block.text, n);
        }
        if let Some(s) = self.dressers.filter(|_| matches!(self.kind, Kind::Line | Kind::Callout { .. })) {
            dress(&mut line, s, &block.text, mode, reveal.filter(|_| active).map(|(a, b)| a..b));
        }
        line
    }

    /// A folded heading or list item: ` …` after its text says there is more.
    fn folded(&self) -> bool {
        let kind = &self.block.kind;
        self.block.folded && (kind.heading_level().is_some() || kind.is_list_item())
    }

    /// The classes a theme can dress the line by: its element's, and the state it shows in.
    fn classes(&self, elem: &Elem) -> Vec<&'static str> {
        let kind = self.kind;
        let states = [
            ("is-active", self.active),
            ("is-source", self.active || self.mode == Mode::Source),
            // A callout's title while the callout shows folded, too.
            ("is-folded", self.folded() || matches!(kind, Kind::Callout { title: true, folded: true, .. })),
            ("is-last", matches!(kind, Kind::Callout { last: true, .. } | Kind::Code { last: true, .. })),
            ("is-first", matches!(kind, Kind::Code { first: true, .. })),
        ];
        elem.classes.iter().copied().chain(states.into_iter().filter(|(_, on)| *on).map(|(class, _)| class)).collect()
    }

    /// The line's pieces, styled, and the line's own style.
    pub(super) fn dressed(&self, look: &mut Look) -> Dressed {
        let rendered = self.rendered();
        let classes = self.classes(&rendered.elem);
        let node = line_node(&rendered.elem, &classes);
        let style = look.style(&[EDITOR, node]);
        let selection = look.style(&[EDITOR, node, Node::new("::selection")]);
        let mut pieces = Vec::with_capacity(rendered.runs.len().saturating_add(1));
        pieces.extend(rendered.runs.iter().map(|run| self.piece(look, node, &style, run)));
        if self.folded() {
            let marker = look.style(&[EDITOR, node, Node::with("span", &["marker"])]);
            let end = self.block.text.len();
            pieces.push(Piece {
                text: " …".into(),
                format: look.text_format(&marker),
                source: end..end,
                display: Display::Replace("…"),
                is_box: false,
                is_bullet: false,
                icon: None,
                style: marker,
                cell: None,
                math: None,
            });
        }
        Dressed { pieces, style, selection, rendered }
    }

    /// One run of the line (`node`, of style `line`), styled by the elements it is in.
    fn piece(&self, look: &mut Look, node: Node<'_>, line: &ComputedStyle, run: &pyrite_engine::render::Run) -> Piece {
        let class_lists: Vec<Vec<&str>> = run.nodes.iter().map(|e| e.classes.to_vec()).collect();
        let mut path = vec![EDITOR, node];
        path.extend(run.nodes.iter().zip(&class_lists).map(|(e, c)| Node::with(e.tag, c)));
        let style = look.style(&path);
        let display = if style.hidden { Display::Hidden } else { run.display.clone() };
        let replaced = matches!(display, Display::Replace(_));
        let drawn_as = |class| replaced && run.nodes.iter().any(|e| e.classes.contains(&class));
        let (is_box, is_bullet) = (drawn_as("checkbox"), drawn_as("bullet"));
        let source = self.block.text.get(run.range.clone()).unwrap_or("");
        let text = match &display {
            Display::Hidden => "",
            Display::Text => source,
            // A placeholder the width of a box; the box (or the bullet, in the same column,
            // so that an item's text starts where a task's does) is drawn in code.
            Display::Replace(_) if is_box || is_bullet => "\u{2003} ",
            Display::Replace(r) => r,
            Display::Said(said) => said,
            // A zero-width placeholder after the formula's width (see `run::Run::add`).
            Display::Math => "\u{200b}",
        };
        let math = (display == Display::Math).then(|| {
            path.push(Node::with("span", &["math-error"]));
            let err = look.style(&path);
            let layout = Arc::new(math::layout(source, math::display_inline(&self.block.text, &run.range)));
            MathLook { layout, em: style.font_size, color: tint(style.color, &style), error: tint(err.color, &err) }
        });
        let mut format = look.text_format(&style);
        if style.background == line.background {
            // The line's box paints its background; text over it would paint it twice.
            format.background = egui::Color32::TRANSPARENT;
        }
        Piece {
            text: text.to_string(),
            format,
            source: run.range.clone(),
            display,
            is_box,
            is_bullet,
            icon: icon_role(&run.nodes).filter(|_| replaced),
            style,
            cell: run.cell,
            math,
        }
    }
}

/// `line` with what the modules say of its `text`: fields, dates.
fn dress(line: &mut RenderLine, s: &Session, text: &str, mode: Mode, reveal: Option<Range<usize>>) {
    use pyrite_engine::extend::MarkKind;
    use pyrite_engine::render::{DATE, DETAIL, Dress, FIELD_KEY, FIELD_VALUE, OVERDUE};
    let marks: Vec<_> = s
        .marks(text, s.open_note().as_ref())
        .into_iter()
        .map(|m| {
            let how = match m.kind {
                MarkKind::Syntax => Dress::Syntax,
                MarkKind::Said => Dress::Said(m.text.unwrap_or_default().into()),
                MarkKind::Key => Dress::Node(FIELD_KEY),
                MarkKind::Value => Dress::Node(FIELD_VALUE),
                MarkKind::Date => Dress::Node(DATE),
                MarkKind::Overdue => Dress::Node(OVERDUE),
                MarkKind::Detail => Dress::Node(DETAIL),
            };
            let around = m.of.unwrap_or_else(|| m.range.clone());
            (m.range, around, how)
        })
        .collect();
    pyrite_engine::render::dress(line, &marks, mode, reveal.as_ref());
}

/// The first line of a fence shown as its diagram: the diagram is painted in place of the
/// text, in a `div.mermaid` box.
fn diagram_line(block: &Block, error: bool) -> RenderLine {
    RenderLine {
        elem: Elem::new("div", if error { &["mermaid", "error"] } else { &["mermaid"] }),
        runs: vec![pyrite_engine::render::Run {
            range: 0..block.text.len(),
            nodes: Vec::new(),
            display: Display::Hidden,
            cell: None,
        }],
        links: Vec::new(),
        math: None,
    }
}

/// One styled piece of a line, before it is assembled into a galley.
pub(super) struct Piece {
    pub(super) text: String,
    pub(super) format: egui::TextFormat,
    pub(super) source: Range<usize>,
    pub(super) display: Display,
    pub(super) is_box: bool,
    /// A list item's bullet, drawn in code in a box's room.
    pub(super) is_bullet: bool,
    pub(super) icon: Option<IconRole>,
    pub(super) style: Arc<ComputedStyle>,
    pub(super) cell: Option<usize>,
    /// Rendered inline math: its look (the piece is a placeholder as wide as the formula).
    pub(super) math: Option<MathLook>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IconRole {
    /// A callout's type (`span.callout-icon`).
    Callout,
    /// A foldable callout's chevron (`span.callout-fold`).
    Fold,
    /// After a footnote gathered at the end: back to its reference (`span.footnote-backref`).
    Back,
}

/// The icon a run's nodes ask for, if any.
fn icon_role(nodes: &[Elem]) -> Option<IconRole> {
    nodes.iter().find_map(|e| match e.classes.first().copied() {
        Some("callout-icon") => Some(IconRole::Callout),
        Some("callout-fold") => Some(IconRole::Fold),
        Some("footnote-backref") => Some(IconRole::Back),
        _ => None,
    })
}

pub(super) fn line_node<'a>(elem: &Elem, classes: &'a [&'a str]) -> Node<'a> {
    Node::with(elem.tag, classes)
}

/// A piece drawn in a box of its own (code, a highlight: a background the line doesn't
/// have): its left and right padding.
pub(super) fn boxed(p: &Piece) -> Option<(f32, f32)> {
    let visible = p.format.background != egui::Color32::TRANSPARENT && !p.text.is_empty();
    (visible && p.math.is_none() && !p.is_box).then(|| (p.style.padding.left.max(0.0), p.style.padding.right.max(0.0)))
}

/// How many cells the pieces of a table row are in.
fn cell_count(pieces: &[Piece]) -> usize {
    pieces.iter().filter_map(|p| p.cell).max().map_or(0, |m| m.saturating_add(1))
}

/// The width of each cell's visible text (a table row's), for the column grid.
pub(super) fn cell_widths(ui: &egui::Ui, pieces: &[Piece]) -> Vec<f32> {
    let n = cell_count(pieces);
    (0..n)
        .map(|k| {
            let mut job = LayoutJob { wrap: TextWrapping::no_max_width(), ..LayoutJob::default() };
            for p in pieces.iter().filter(|p| p.cell == Some(k) && p.display != Display::Hidden) {
                let pad = boxed(p).map_or(0.0, |(l, r)| l + r);
                job.append(&p.text, pad + p.math.as_ref().map_or(0.0, |m| m.layout.width * m.em), p.format.clone());
            }
            if job.text.is_empty() {
                return 0.0;
            }
            ui.ctx().fonts_mut(|f| f.layout_job(job)).size().x
        })
        .collect()
}

/// The width of each cell's longest word (a table row's): the narrowest its column can be
/// without cutting one. A word goes on across the pieces it is made of (`(`, code, `)`), each
/// part in its piece's style.
pub(super) fn word_widths(ui: &egui::Ui, pieces: &[Piece]) -> Vec<f32> {
    let n = cell_count(pieces);
    let mut out = vec![0.0f32; n];
    let mut word = LayoutJob::default();
    let mut last: Option<usize> = None;
    let mut measure = |word: &mut LayoutJob, k: Option<usize>| {
        if let Some(slot) = k.and_then(|k| out.get_mut(k))
            && !word.text.is_empty()
        {
            let job = std::mem::take(word);
            *slot = slot.max(ui.ctx().fonts_mut(|f| f.layout_job(job)).size().x);
        }
        *word = LayoutJob::default();
    };
    for p in pieces.iter().filter(|p| p.display != Display::Hidden && p.cell.is_some()) {
        if p.cell != last {
            measure(&mut word, last);
            last = p.cell;
        }
        if let Some(m) = &p.math {
            word.append("", m.layout.width * m.em, p.format.clone());
        }
        let pad = boxed(p).map_or(0.0, |(l, r)| l + r);
        let mut lead = pad;
        for (i, part) in p.text.split(char::is_whitespace).enumerate() {
            if i > 0 {
                measure(&mut word, last);
            }
            if !part.is_empty() {
                word.append(part, std::mem::take(&mut lead), p.format.clone());
            }
        }
    }
    measure(&mut word, last);
    out
}

/// Whether each cell of a table row goes right to left (its own first strong character; a
/// cell without one left to right).
pub(super) fn cell_ways(pieces: &[Piece]) -> Vec<bool> {
    let n = cell_count(pieces);
    (0..n)
        .map(|k| {
            let text: String = pieces.iter().filter(|p| p.cell == Some(k)).map(|p| p.text.as_str()).collect();
            pyrite_engine::model::line::direction(&text) == Some(Direction::Rtl)
        })
        .collect()
}
