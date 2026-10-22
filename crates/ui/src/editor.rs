//! The note editor: each block laid out from its render runs and the CSS theme, the caret and
//! the selection painted over it, and the geometry the keyboard and the mouse need (visual
//! rows, click to position). It holds no document logic: every change it asks for is a
//! command (`select.set`, `text.insert`…), run by the app.
//!
//! What is shown is not always the source (Live Preview hides `**`, `[[…|`, `## `…): each line
//! keeps a map from shown characters to source bytes, so positions go both ways.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::cursor::CCursor;
use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Galley, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use pyrite_engine::model::{Block, Document, Pos};
use pyrite_engine::render::footnote::{self, Footnotes};
use pyrite_engine::render::inline::LinkSpan;
use pyrite_engine::render::math::{self, MathLayout};
use pyrite_engine::render::mermaid;
use pyrite_engine::render::{
    Display, Elem, Mode, RenderLine, callout, code, render_callout_line, render_code_line, render_line,
    render_math_line, render_table_row, table,
};
use pyrite_engine::style::{ComputedStyle, Node};
use pyrite_engine::{Selection, Session};

use crate::look::{Look, color, paint_box, tint};

/// A piece of the shown text and the source it comes from.
#[derive(Clone, Debug)]
struct Seg {
    /// Shown characters (galley char indices).
    shown: Range<usize>,
    /// Source bytes in the block.
    source: Range<usize>,
    /// Shown characters are the source characters, one for one (not a replacement).
    verbatim: bool,
}

/// A checkbox to draw in code over its placeholder.
#[derive(Clone, Debug)]
struct Checkbox {
    shown: Range<usize>,
    checked: bool,
    style: Arc<ComputedStyle>,
}

/// An icon drawn in code over its room in the text (`render::ICON_SLOT`): a callout's type,
/// its fold chevron, a footnote's way back.
#[derive(Clone, Debug)]
struct Icon {
    /// The em space it sits on (a galley char index).
    at: usize,
    /// Its name in `pyrite_engine::icons`.
    name: &'static str,
    role: IconRole,
    style: Arc<ComputedStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IconRole {
    /// A callout's type (`span.callout-icon`).
    Callout,
    /// A foldable callout's chevron (`span.callout-fold`).
    Fold,
    /// After a footnote gathered at the end: back to its reference (`span.footnote-backref`).
    Back,
}

/// A block's layout, independent of where it is placed: cached between frames.
#[derive(Clone)]
struct Layout {
    galley: Arc<Galley>,
    segs: Vec<Seg>,
    boxes: Vec<Checkbox>,
    icons: Vec<Icon>,
    links: Vec<LinkSpan>,
    style: Arc<ComputedStyle>,
    /// The line's `::selection`.
    selection: Arc<ComputedStyle>,
    /// Its rendered formulas.
    maths: Vec<Painted>,
}

/// A formula ready to paint: its glyphs' galleys, rules and strokes, from `origin` (the left
/// end of its baseline, relative to the line's galley).
#[derive(Clone)]
struct Painted {
    origin: Vec2,
    glyphs: Vec<(Vec2, Arc<Galley>)>,
    rules: Vec<Rect>,
    paths: Vec<(Vec<Pos2>, f32)>,
    color: egui::Color32,
}

/// A formula's look: its layout, its font size in points, its colour and its errors' colour.
#[derive(Clone)]
struct MathLook {
    layout: Arc<MathLayout>,
    em: f32,
    color: egui::Color32,
    error: egui::Color32,
}

/// Turn a formula's layout into galleys and shapes (origin at its baseline's left end).
fn prepare_math(ui: &egui::Ui, named: bool, m: &MathLook) -> Painted {
    let em = m.em;
    let mut out =
        Painted { origin: Vec2::ZERO, glyphs: Vec::new(), rules: Vec::new(), paths: Vec::new(), color: m.color };
    for item in &m.layout.items {
        match item {
            math::Item::Glyph { x, y, size, text, error } => {
                let font = egui::FontId::new((size * em).clamp(1.0, 2000.0), crate::look::math_family(named));
                let color = if *error { m.error } else { m.color };
                let job = LayoutJob::simple_singleline(text.clone(), font, color);
                let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
                // Where the galley's baseline is, from its top.
                let base = g
                    .rows
                    .first()
                    .map_or(0.0, |r| r.pos.y + r.row.glyphs.first().map_or(r.row.size.y * 0.8, |gl| gl.pos.y));
                out.glyphs.push((vec2(x * em, y * em - base), g));
            }
            math::Item::Rule { x, y, w, h } => {
                out.rules.push(Rect::from_min_size(pos2(x * em, y * em), vec2(w * em, (h * em).max(1.0))));
            }
            math::Item::Path { points, width } => {
                out.paths.push((points.iter().map(|(x, y)| pos2(x * em, y * em)).collect(), (width * em).max(1.0)));
            }
        }
    }
    out
}

/// Paint a prepared formula whose baseline starts at `at`.
fn paint_math(painter: &egui::Painter, at: Pos2, m: &Painted) {
    let d = at.to_vec2();
    for (off, g) in &m.glyphs {
        painter.galley(at + *off, Arc::clone(g), m.color);
    }
    for r in &m.rules {
        painter.rect_filled(r.translate(d), 0.0, m.color);
    }
    for (pts, w) in &m.paths {
        painter.add(egui::Shape::line(pts.iter().map(|p| *p + d).collect(), Stroke::new(*w, m.color)));
    }
}

/// The baseline position of galley character `c`, from the galley's top-left.
fn baseline_of(galley: &Galley, c: usize) -> Option<Pos2> {
    let mut at = 0usize;
    for row in &galley.rows {
        let n = row.row.glyphs.len();
        if c < at.saturating_add(n) {
            let g = row.row.glyphs.get(c.saturating_sub(at))?;
            return Some(row.pos + g.pos.to_vec2());
        }
        at = at.saturating_add(row.char_count_including_newline().0);
    }
    None
}

/// What a layout was made from: the same block (kept alive, so its address can't be reused),
/// view, width, theme and fonts give the same layout.
struct Cached {
    block: Arc<Block>,
    key: LayoutKey,
    layout: Arc<Layout>,
    used: bool,
}

/// Everything a block's layout depends on besides its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutKey {
    active: bool,
    mode: Mode,
    wrap: u32,
    theme: u64,
    fonts: bool,
    kind: Kind,
    /// The table's column grid ([`Columns::key`]), `0` outside rendered tables.
    cols: u64,
    /// The footnotes' numbering ([`Footnotes::key`]) in Reading view, else `0`.
    notes: u64,
}

/// Measured cell widths of a table row, by block (same rules as [`Cached`]).
struct Measured {
    block: Arc<Block>,
    key: (Mode, u64, bool, Kind),
    widths: Arc<Vec<f32>>,
    used: bool,
}

/// One placed block, from the last frame.
#[derive(Clone)]
pub struct Line {
    pub block: usize,
    /// Shared with the cache: placing a line costs no copy.
    layout: Arc<Layout>,
    /// Where the galley's top-left is on screen.
    origin: Pos2,
    /// The line's box (background, border), on screen.
    frame: Rect,
    /// Its Markdown syntax is hidden: links and boxes react to a plain click.
    rendered: bool,
    /// Its embeds (pictures, notes), placed on screen.
    embeds: Vec<(Rect, crate::embeds::Shown)>,
    /// Only embeds, caret elsewhere: the embeds show in place of the text.
    hide_text: bool,
}

/// Where the view goes on a click: a footnote's reference and its gathered definition lead
/// to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Jump {
    to: usize,
}

/// A document to paint: the active tab's, or another pane's.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub doc: &'a Document,
    pub sel: Selection,
    /// The tab's id (its scroll position is kept by it).
    pub tab: u64,
    /// The active tab: it has the caret and takes the mouse.
    pub active: bool,
    /// The note's name, shown on top as its title (editing it renames the file).
    pub title: Option<&'a str>,
}

/// What the mouse asks the app to do (each is a command).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A click in another pane: make its tab active.
    Focus,
    Select(Selection),
    ToggleTask(usize),
    /// Follow the link at a position; `true`: in a new tab (Mod+click on a rendered link).
    FollowLink(Pos, bool),
    /// A command chosen in the editor's context menu, with its parameters.
    Run(&'static str, serde_json::Value),
    /// The title on top of the note was edited: rename the note to this name.
    Rename(String),
}

/// The galley character index of a source offset.
fn cursor_of(segs: &[Seg], text: &str, off: usize) -> usize {
    for s in segs {
        if s.source.start <= off && off <= s.source.end {
            return if s.verbatim {
                s.shown.start.saturating_add(text.get(s.source.start..off).map_or(0, |t| t.chars().count()))
            } else if off == s.source.start {
                s.shown.start
            } else {
                s.shown.end
            };
        }
    }
    segs.last().map_or(0, |s| s.shown.end)
}

/// The source offset of a galley character index.
fn offset_of(segs: &[Seg], text: &str, c: usize) -> usize {
    for s in segs.iter().filter(|s| !s.shown.is_empty()) {
        if s.shown.start <= c && c <= s.shown.end {
            if !s.verbatim {
                return if c == s.shown.start { s.source.start } else { s.source.end };
            }
            let k = c.saturating_sub(s.shown.start);
            let src = text.get(s.source.clone()).unwrap_or("");
            let bytes = src.char_indices().nth(k).map_or(src.len(), |(i, _)| i);
            return s.source.start.saturating_add(bytes);
        }
    }
    if c == 0 { segs.first().map_or(0, |s| s.source.start) } else { text.len() }
}

impl Line {
    /// The text it shows (tests).
    #[cfg(test)]
    pub(crate) fn shown_text(&self) -> &str {
        self.layout.galley.text()
    }

    /// Its line style (tests).
    #[cfg(test)]
    pub(crate) fn style(&self) -> &ComputedStyle {
        &self.layout.style
    }

    /// How many formulas it paints (tests).
    #[cfg(test)]
    pub(crate) fn formulas(&self) -> usize {
        self.layout.maths.len()
    }

    /// The line's box on screen (tests click in it).
    pub fn screen_rect(&self) -> Rect {
        self.frame
    }

    fn galley(&self) -> &Arc<Galley> {
        &self.layout.galley
    }

    fn cursor_of(&self, text: &str, off: usize) -> usize {
        cursor_of(&self.layout.segs, text, off)
    }

    fn offset_of(&self, text: &str, c: usize) -> usize {
        offset_of(&self.layout.segs, text, c)
    }

    /// The caret rectangle (zero width) of a source offset, on screen.
    fn caret_rect(&self, text: &str, off: usize) -> Rect {
        let r = self.layout.galley.pos_from_cursor(CCursor::new(self.cursor_of(text, off)));
        r.translate(self.origin.to_vec2())
    }

    pub(crate) fn rect(&self) -> Rect {
        Rect::from_min_size(self.origin, self.layout.galley.size())
    }

    /// The source offset nearest to a screen point.
    fn hit(&self, text: &str, p: Pos2) -> usize {
        let c = self.layout.galley.cursor_from_pos(p - self.origin);
        self.offset_of(text, c.index.0)
    }
}

/// Editor state kept between frames.
#[derive(Default)]
pub struct Editor {
    /// Lines placed in the last frame, in document order (folded ones skipped).
    pub lines: Vec<Line>,
    /// The x the caret keeps while moving up and down (screen coordinates).
    goal_x: Option<f32>,
    /// Bring the caret into view at the next frame.
    pub reveal: bool,
    /// Focus Mode: paragraphs other than the caret's are dimmed (`--focus-dim`, an opacity).
    pub dim: bool,
    /// Focus Mode: the caret's line is kept in the middle of the view (typewriter scrolling).
    pub typewriter: bool,
    /// The visible height (for Page Up / Page Down).
    viewport_h: f32,
    /// Layouts by block address (see [`Cached`]).
    cache: HashMap<usize, Cached>,
    /// Table cell widths by block address.
    measured: HashMap<usize, Measured>,
    /// Blocks laid out in the last frame (the rest came from the cache), for tests.
    pub laid_out: usize,
    /// Pictures and notes shown by embeds.
    embeds: crate::embeds::Embeds,
    /// Mermaid diagrams, laid out.
    diagrams: crate::mermaid::Diagrams,
    /// The inline title being edited: its tab, its text.
    title: (u64, String),
    /// Why a character typed in the title was left out (shown under it while it has the focus).
    title_notice: Option<String>,
    /// Where the inline title was placed last (tests click it).
    pub title_rect: Option<Rect>,
    /// The last footnote jump (tests).
    jumped: Option<Jump>,
}

/// The blocks hidden by folded headings.
fn folded_blocks(doc: &Document) -> Vec<bool> {
    let mut hidden = vec![false; doc.blocks.len()];
    let mut fold_level: Option<u8> = None;
    for (i, b) in doc.blocks.iter().enumerate() {
        let level = b.kind.heading_level();
        if let (Some(f), Some(l)) = (fold_level, level)
            && l <= f
        {
            fold_level = None;
        }
        if fold_level.is_some() {
            if let Some(h) = hidden.get_mut(i) {
                *h = true;
            }
            continue;
        }
        if b.folded && level.is_some() {
            fold_level = level;
        }
    }
    hidden
}

pub const EDITOR: Node<'static> = Node::new("editor");

fn line_node<'a>(elem: &Elem, classes: &'a [&'a str]) -> Node<'a> {
    Node::with(elem.tag, classes)
}

/// Lay out one block: its galley, the source map, the checkboxes to draw, and the line style.
/// How a block renders: a plain line, a row of table `t` with its role, a line of a
/// callout of this type (`true`: its first line), or a line of highlighted code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Line,
    Row(table::Role),
    /// A callout's line: its type, whether it is the first line, whether it shows folded.
    Callout(callout::CalloutType, bool, bool),
    Code(code::CodeLine),
    /// A footnote's definition gathered at the end of the note (Reading view).
    Footnote,
    /// The first line of a Mermaid fence shown as its diagram (`true`: it can't be drawn).
    Diagram(bool),
    /// A line of a `$$` block: the first one?, the selection touches the block?, the hash of
    /// its TeX (passed beside: a kind is a cache key).
    Math {
        first: bool,
        active: bool,
        hash: u64,
    },
}

/// The column grid of a rendered table, from the start of a row's text: each column's x and
/// width (cell padding included), and its alignment.
#[derive(Clone, Debug, Default, PartialEq)]
struct Columns {
    x: Vec<f32>,
    w: Vec<f32>,
    pad: f32,
    aligns: Vec<table::Align>,
}

impl Columns {
    /// A cache key: the same grid gives the same row layout.
    fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for v in self.x.iter().chain(&self.w) {
            v.to_bits().hash(&mut h);
        }
        self.aligns.hash(&mut h);
        h.finish()
    }
}

/// One styled piece of a line, before it is assembled into a galley.
struct Piece {
    text: String,
    format: egui::TextFormat,
    source: Range<usize>,
    display: Display,
    is_box: bool,
    icon: Option<IconRole>,
    style: Arc<ComputedStyle>,
    cell: Option<usize>,
    /// Rendered inline math: its look (the piece is a placeholder as wide as the formula).
    math: Option<MathLook>,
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

/// The line's render runs, styled: its pieces, the line's style, its `::selection` style and
/// its render line.
fn pieces(
    look: &mut Look,
    block: &Block,
    kind: Kind,
    tex: &str,
    mode: Mode,
    active: bool,
    notes: Option<&Footnotes>,
) -> (Vec<Piece>, Arc<ComputedStyle>, Arc<ComputedStyle>, RenderLine) {
    let mut rl = match (kind, notes) {
        (Kind::Footnote, Some(n)) => footnote::render_footnote(block, n),
        (Kind::Line | Kind::Footnote, _) => render_line(block, mode, active),
        (Kind::Row(role), _) => render_table_row(block, role, mode, active),
        (Kind::Callout(kind, title, _), _) => render_callout_line(block, kind, title, mode, active),
        (Kind::Code(c), _) => render_code_line(block, c),
        (Kind::Math { first, active, .. }, _) => render_math_line(block, first, tex, mode, active),
        // The diagram is painted in place of the fence's text, in a `div.mermaid` box.
        (Kind::Diagram(error), _) => RenderLine {
            elem: Elem::new("div", if error { &["mermaid", "error"] } else { &["mermaid"] }),
            runs: vec![pyrite_engine::render::Run {
                range: 0..block.text.len(),
                nodes: Vec::new(),
                display: Display::Hidden,
                cell: None,
            }],
            links: Vec::new(),
            math: None,
        },
    };
    // Reading view numbers the footnotes.
    if let Some(n) = notes.filter(|_| mode == Mode::Reading && kind != Kind::Footnote) {
        footnote::renumber(&mut rl, &block.text, n);
    }
    let mut classes: Vec<&str> = rl.elem.classes.to_vec();
    if active {
        classes.push("is-active");
    }
    if active || mode == Mode::Source {
        classes.push("is-source");
    }
    // A folded heading; a callout's title while the callout shows folded.
    let heading_fold = block.folded && block.kind.heading_level().is_some();
    if heading_fold || matches!(kind, Kind::Callout(_, true, true)) {
        classes.push("is-folded");
    }
    let lnode = line_node(&rl.elem, &classes);
    let line_style = look.style(&[EDITOR, lnode]);
    let selection = look.style(&[EDITOR, lnode, Node::new("::selection")]);
    let mut out = Vec::with_capacity(rl.runs.len().saturating_add(1));
    for run in &rl.runs {
        let class_lists: Vec<Vec<&str>> = run.nodes.iter().map(|e| e.classes.to_vec()).collect();
        let mut path = vec![EDITOR, lnode];
        path.extend(run.nodes.iter().zip(&class_lists).map(|(e, c)| Node::with(e.tag, c)));
        let style = look.style(&path);
        let display = if style.hidden { Display::Hidden } else { run.display };
        let is_box =
            run.nodes.iter().any(|e| e.classes.contains(&"checkbox")) && matches!(display, Display::Replace(_));
        let icon = icon_role(&run.nodes).filter(|_| matches!(display, Display::Replace(_)));
        let text = match display {
            Display::Hidden => String::new(),
            Display::Text => block.text.get(run.range.clone()).unwrap_or("").to_string(),
            // A placeholder the width of a box; the box is drawn in code.
            Display::Replace(_) if is_box => "\u{2003} ".to_string(),
            Display::Replace(r) => r.to_string(),
            // A zero-width placeholder after the formula's width (see `layout_block`).
            Display::Math => "\u{200b}".to_string(),
        };
        let math = (display == Display::Math).then(|| {
            let source = block.text.get(run.range.clone()).unwrap_or("");
            let layout = Arc::new(math::layout(source, math::display_inline(&block.text, &run.range)));
            let mut err_path = path.clone();
            err_path.push(Node::with("span", &["math-error"]));
            let err = look.style(&err_path);
            MathLook { layout, em: style.font_size, color: tint(style.color, &style), error: tint(err.color, &err) }
        });
        let mut format = look.text_format(&style);
        if style.background == line_style.background {
            // The line's box paints its background; text over it would paint it twice.
            format.background = egui::Color32::TRANSPARENT;
        }
        out.push(Piece { text, format, source: run.range.clone(), display, is_box, icon, style, cell: run.cell, math });
    }
    if heading_fold {
        let marker = look.style(&[EDITOR, lnode, Node::with("span", &["marker"])]);
        out.push(Piece {
            text: " …".into(),
            format: look.text_format(&marker),
            source: block.text.len()..block.text.len(),
            display: Display::Replace("…"),
            is_box: false,
            icon: None,
            style: marker,
            cell: None,
            math: None,
        });
    }
    (out, line_style, selection, rl)
}

/// The width of each cell's visible text (a table row's), for the column grid.
fn cell_widths(ui: &egui::Ui, pieces: &[Piece]) -> Vec<f32> {
    let n = pieces.iter().filter_map(|p| p.cell).max().map_or(0, |m| m.saturating_add(1));
    (0..n)
        .map(|k| {
            let mut job = LayoutJob { wrap: TextWrapping::no_max_width(), ..LayoutJob::default() };
            for p in pieces.iter().filter(|p| p.cell == Some(k) && p.display != Display::Hidden) {
                job.append(&p.text, p.math.as_ref().map_or(0.0, |m| m.layout.width * m.em), p.format.clone());
            }
            if job.text.is_empty() {
                return 0.0;
            }
            ui.ctx().fonts_mut(|f| f.layout_job(job)).size().x
        })
        .collect()
}

/// Lay out one block: its galley, the source map, the checkboxes to draw, and the line style.
/// A table row is placed on `cols` (its cells start at their column, aligned) and not wrapped.
fn layout_block(
    ui: &egui::Ui,
    look: &mut Look,
    block: &Block,
    kind: Kind,
    tex: &str,
    mode: Mode,
    active: bool,
    wrap: f32,
    cols: Option<&Columns>,
    notes: Option<&Footnotes>,
) -> Layout {
    let (pieces, line_style, selection, rl) = pieces(look, block, kind, tex, mode, active, notes);
    let (pad, border) = (line_style.padding, line_style.border_width);
    let inner = (wrap - pad.left - pad.right - border.left - border.right).max(40.0);
    let wrapping = if cols.is_some() { TextWrapping::no_max_width() } else { TextWrapping::wrap_at_width(inner) };
    let own = if cols.is_some() { cell_widths(ui, &pieces) } else { Vec::new() };

    let mut job = LayoutJob { wrap: wrapping, ..LayoutJob::default() };
    let mut segs = Vec::with_capacity(pieces.len());
    let mut boxes = Vec::new();
    let mut icons = Vec::new();
    let mut chars = 0usize;
    let mut x = 0.0f32;
    let mut started: Option<usize> = None;
    let mut pending: Vec<(usize, MathLook)> = Vec::new();
    for p in &pieces {
        if p.display == Display::Hidden {
            segs.push(Seg { shown: chars..chars, source: p.source.clone(), verbatim: false });
            continue;
        }
        // The first piece of a cell starts at its column.
        let mut lead = 0.0;
        if let (Some(c), Some(k)) = (cols, p.cell)
            && started != Some(k)
        {
            started = Some(k);
            let width = own.get(k).copied().unwrap_or(0.0);
            let col_w = c.w.get(k).copied().unwrap_or(width);
            let free = (col_w - 2.0 * c.pad - width).max(0.0);
            let shift = match c.aligns.get(k) {
                Some(table::Align::Center) => free / 2.0,
                Some(table::Align::Right) => free,
                _ => 0.0,
            };
            let target = c.x.get(k).copied().unwrap_or(x) + c.pad + shift;
            lead = (target - x).max(0.0);
            x = target + width;
        }
        let n = p.text.chars().count();
        if let Some(m) = &p.math {
            // The formula takes the room before its placeholder.
            let w = m.layout.width * m.em;
            lead += w;
            x += w;
            pending.push((chars, m.clone()));
        }
        job.append(&p.text, lead, p.format.clone());
        if p.is_box {
            let checked = rl.elem.classes.contains(&"done");
            boxes.push(Checkbox { shown: chars..chars.saturating_add(1), checked, style: Arc::clone(&p.style) });
        }
        if let Some(role) = p.icon {
            let name = match (role, kind) {
                (IconRole::Callout, Kind::Callout(t, _, _)) => t.class,
                (IconRole::Callout, _) => "callout-note",
                (IconRole::Fold, Kind::Callout(_, _, true)) => "chevron-right",
                (IconRole::Fold, _) => "chevron-down",
                (IconRole::Back, _) => "footnote-back",
            };
            // The em space of the room.
            let at = p.text.chars().position(|c| c == '\u{2003}').unwrap_or(0);
            icons.push(Icon { at: chars.saturating_add(at), name, role, style: Arc::clone(&p.style) });
        }
        segs.push(Seg {
            shown: chars..chars.saturating_add(n),
            source: p.source.clone(),
            verbatim: p.display == Display::Text,
        });
        chars = chars.saturating_add(n);
    }
    // A rendered `$$` block: one placeholder as tall as the formula, which is centred on it.
    let block_math = rl.math.as_deref().map(|tex| {
        let err = look.style(&[EDITOR, line_node(&rl.elem, rl.elem.classes), Node::with("span", &["math-error"])]);
        let m = MathLook {
            layout: Arc::new(math::layout(tex, true)),
            em: line_style.font_size,
            color: tint(line_style.color, &line_style),
            error: tint(err.color, &err),
        };
        let h = ((m.layout.ascent + m.layout.descent) * m.em).ceil().max(line_style.font_size);
        let mut format = look.text_format(&line_style);
        format.line_height = Some(h);
        job.append("\u{200b}", 0.0, format);
        segs.push(Seg { shown: chars..chars.saturating_add(1), source: 0..block.text.len(), verbatim: false });
        m
    });
    if job.text.is_empty() {
        // An empty line still has the height of its font.
        job.append("", 0.0, look.text_format(&line_style));
    }
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
    let mut maths = Vec::with_capacity(pending.len());
    for (c, m) in pending {
        let mut p = prepare_math(ui, look.fonts_ready, &m);
        if let Some(b) = baseline_of(&galley, c) {
            p.origin = vec2(b.x - m.layout.width * m.em, b.y);
        }
        maths.push(p);
    }
    if let Some(m) = block_math {
        let mut p = prepare_math(ui, look.fonts_ready, &m);
        let w = m.layout.width * m.em;
        let h = (m.layout.ascent + m.layout.descent) * m.em;
        let x = ((inner - w) / 2.0).max(0.0);
        p.origin = vec2(x, (galley.size().y - h) / 2.0 + m.layout.ascent * m.em);
        maths.push(p);
    }
    Layout { galley, segs, boxes, icons, links: rl.links, style: line_style, selection, maths }
}

impl Editor {
    pub fn reset_goal(&mut self) {
        self.goal_x = None;
    }

    /// Where a block's checkbox is drawn (tests click it).
    pub fn checkbox_center(&self, block: usize) -> Option<Pos2> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        let b = line.layout.boxes.first()?;
        let r = line.galley().pos_from_cursor(CCursor::new(b.shown.start));
        Some(pos2(r.left() + b.style.font_size * 0.4, r.center().y) + line.origin.to_vec2())
    }

    /// Where line `block`'s icons are painted, with their names (tests click them).
    pub fn icons_of(&self, block: usize) -> Vec<(&'static str, Pos2)> {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return Vec::new() };
        line.layout.icons.iter().map(|ic| (ic.name, icon_rect(line, ic).center())).collect()
    }

    /// The line the last footnote click went to (tests).
    pub fn jumped_to(&self) -> Option<usize> {
        self.jumped.map(|j| j.to)
    }

    /// Where a source position is shown (tests click links).
    pub fn point_of(&self, doc: &Document, at: Pos) -> Option<Pos2> {
        let line = self.lines.iter().find(|l| l.block == at.block)?;
        let text = doc.block(at.block).map_or("", |b| b.text.as_str());
        Some(line.caret_rect(text, at.off).center())
    }

    /// The layout of block `i`, from the cache when nothing it depends on changed.
    fn layout(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        block: &Arc<Block>,
        kind: Kind,
        tex: &str,
        mode: Mode,
        active: bool,
        wrap: f32,
        cols: Option<&Columns>,
        notes: Option<&Footnotes>,
    ) -> Arc<Layout> {
        let key = LayoutKey {
            notes: notes.filter(|_| mode == Mode::Reading).map_or(0, Footnotes::key),
            active,
            mode,
            wrap: wrap.to_bits(),
            theme: look.theme.version(),
            fonts: look.fonts_ready,
            kind,
            cols: cols.map_or(0, Columns::key),
        };
        let addr = Arc::as_ptr(block) as usize;
        if let Some(c) = self.cache.get_mut(&addr)
            && Arc::ptr_eq(&c.block, block)
            && c.key == key
        {
            c.used = true;
            return Arc::clone(&c.layout);
        }
        self.laid_out = self.laid_out.saturating_add(1);
        let layout = Arc::new(layout_block(ui, look, block, kind, tex, mode, active, wrap, cols, notes));
        self.cache.insert(addr, Cached { block: Arc::clone(block), key, layout: Arc::clone(&layout), used: true });
        layout
    }

    /// The cell widths of a rendered table row, cached like layouts.
    fn widths(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        block: &Arc<Block>,
        role: table::Role,
        mode: Mode,
    ) -> Arc<Vec<f32>> {
        let key = (mode, look.theme.version(), look.fonts_ready, Kind::Row(role));
        let addr = Arc::as_ptr(block) as usize;
        if let Some(m) = self.measured.get_mut(&addr)
            && Arc::ptr_eq(&m.block, block)
            && m.key == key
        {
            m.used = true;
            return Arc::clone(&m.widths);
        }
        let (p, _, _, _) = pieces(look, block, Kind::Row(role), "", mode, false, None);
        let widths = Arc::new(cell_widths(ui, &p));
        self.measured.insert(addr, Measured { block: Arc::clone(block), key, widths: Arc::clone(&widths), used: true });
        widths
    }

    /// The column grid of a rendered table: each column as wide as its widest cell.
    fn columns(&mut self, ui: &egui::Ui, look: &mut Look, doc: &Document, t: &table::Table, mode: Mode) -> Columns {
        let cell = look.style(&[EDITOR, Node::with("tr", &[]), Node::new("td")]);
        let pad = cell.padding.left.max(cell.padding.right);
        let mut w: Vec<f32> = vec![0.0; t.aligns.len()];
        for i in t.blocks.clone() {
            let Some(role) = t.role(i).filter(|r| *r != table::Role::Delimiter) else { continue };
            let Some(block) = doc.blocks.get(i) else { continue };
            for (k, cw) in self.widths(ui, look, block, role, mode).iter().enumerate() {
                if let Some(col) = w.get_mut(k) {
                    *col = col.max(*cw + 2.0 * pad);
                }
            }
        }
        let mut x = Vec::with_capacity(w.len());
        let mut at = 0.0f32;
        for cw in &w {
            x.push(at);
            at += cw.max(2.0 * pad + 8.0);
        }
        let w = w.into_iter().map(|cw| cw.max(2.0 * pad + 8.0)).collect();
        Columns { x, w, pad, aligns: t.aligns.clone() }
    }

    /// What line `block` embeds, as last placed: `image`, `note` or `missing`, with its size;
    /// and whether its text is hidden (tests).
    pub fn embeds_of(&self, block: usize) -> (Vec<(&'static str, Vec2)>, bool) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), false) };
        let kinds = line
            .embeds
            .iter()
            .map(|(r, e)| {
                let k = match e {
                    crate::embeds::Shown::Image(..) => "image",
                    crate::embeds::Shown::Note(..) => "note",
                    crate::embeds::Shown::Missing(..) => "missing",
                    crate::embeds::Shown::Diagram(d, _) if d.is_error() => "diagram-error",
                    crate::embeds::Shown::Diagram(..) => "diagram",
                };
                (k, r.size())
            })
            .collect();
        (kinds, line.hide_text)
    }

    /// Paint the document (only the visible lines); returns what the mouse asks for, if any.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Action> {
        // The title on top: the note's file name, without `.md` (Settings › Show inline title).
        let title = s.tab.path.as_deref().filter(|_| s.appearance.inline_title).and_then(|p| p.file_stem()?.to_str());
        let view = View { doc: &s.tab.doc, sel: s.tab.sel, tab: s.tab_id(), active: true, title };
        self.show_view(ui, look, s, view)
    }

    /// Paint a document: the active tab's (`view.active`: caret, editing) or another pane's
    /// (no caret; a click asks to focus it).
    pub fn show_view(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, view: View<'_>) -> Option<Action> {
        let editor_style = look.style(&[EDITOR]);
        let mode = s.appearance.mode;
        let (doc, sel, live) = (view.doc, view.sel, view.active);
        let (sel_a, sel_b) = sel.ordered();
        let caret_width = editor_style.var_length("--caret-width").unwrap_or(2.0).clamp(1.0, 8.0);
        let mut asked = None;
        self.laid_out = 0;
        for c in self.cache.values_mut() {
            c.used = false;
        }
        for m in self.measured.values_mut() {
            m.used = false;
        }

        // Each tab keeps its own scroll position.
        let scroll = egui::ScrollArea::vertical().id_salt(view.tab).auto_shrink([false, false]).show(ui, |ui| {
            let full = ui.available_width();
            let width = editor_style.max_width.map_or(full, |m| m.min(full));
            let pad = editor_style.padding;
            let left = ui.max_rect().left() + ((full - width) / 2.0).max(0.0) + pad.left;
            let wrap = (width - pad.left - pad.right).max(80.0);
            let top = ui.max_rect().top();
            // Typewriter scrolling: half a view of room above and below, so the first and last
            // lines can sit in the middle too.
            let room = if self.typewriter { self.viewport_h * 0.5 } else { 0.0 };
            let mut y = top + pad.top + room;
            // The inline title takes its room above the first line; its field is placed after
            // the text's own area, so it gets the clicks.
            let title_style = look.style(&[EDITOR, Node::with("h1", &["inline-title"])]);
            let title_rect = view.title.map(|_| {
                let h = title_style.font_size * title_style.line_height.max(1.0);
                let r = Rect::from_min_size(pos2(left, y + title_style.margin.top), vec2(wrap, h));
                y = r.bottom() + title_style.margin.bottom.max(8.0);
                r
            });
            let hidden = folded_blocks(doc);
            let mut lines = Vec::with_capacity(doc.blocks.len());
            // Tables: a table is active (shown as source in Live Preview) when the selection
            // touches it; a rendered one gets its column grid.
            let tables = table::tables(doc);
            let mut row_of: Vec<Option<(usize, table::Role)>> = vec![None; doc.blocks.len()];
            let mut grids: Vec<(bool, Option<Columns>)> = Vec::with_capacity(tables.len());
            for (ti, t) in tables.iter().enumerate() {
                for b in t.blocks.clone() {
                    if let (Some(slot), Some(role)) = (row_of.get_mut(b), t.role(b)) {
                        *slot = Some((ti, role));
                    }
                }
                let active =
                    live && mode != Mode::Reading && t.blocks.start <= sel_b.block && sel_a.block < t.blocks.end;
                let rendered = mode != Mode::Source && !active;
                grids.push((active, rendered.then(|| self.columns(ui, look, doc, t, mode))));
            }

            // Code blocks of a known language: each line with what the previous one left open.
            // Callouts: each line knows its callout's type and whether it is the first.
            // A folded one (`[!type]-`, or one the reader folded: `format.toggleCalloutFold`)
            // shows only its title while the selection is outside it.
            let mut kind_of: Vec<Option<Kind>> = code::lines(doc).into_iter().map(|c| c.map(Kind::Code)).collect();
            let mut folded_body = vec![false; doc.blocks.len()];
            for c in callout::callouts(doc) {
                let touched = live && c.blocks.start <= sel_b.block && sel_a.block < c.blocks.end;
                let flipped = doc.block(c.blocks.start).is_some_and(|b| b.folded);
                let shows_folded = c.fold.is_some() && (c.fold == Some('-')) != flipped;
                let fold = shows_folded && mode != Mode::Source && !touched;
                for b in c.blocks.clone() {
                    if let Some(slot) = kind_of.get_mut(b) {
                        let first = b == c.blocks.start;
                        *slot = Some(Kind::Callout(c.kind, first, first && fold));
                    }
                    if let Some(f) = folded_body.get_mut(b) {
                        *f = fold && b != c.blocks.start;
                    }
                }
            }

            // `$$` blocks: shown as source while the selection touches them; rendered, the first
            // line shows the formula and the others are hidden.
            let maths = math::blocks(doc);
            let mut math_of: Vec<Option<usize>> = vec![None; doc.blocks.len()];
            for (k, mb) in maths.iter().enumerate() {
                let touched =
                    live && mode != Mode::Reading && mb.blocks.start <= sel_b.block && sel_a.block < mb.blocks.end;
                let rendered = mode != Mode::Source && !touched;
                let hash = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    mb.tex.hash(&mut h);
                    h.finish()
                };
                for b in mb.blocks.clone() {
                    let first = b == mb.blocks.start;
                    if let Some(slot) = kind_of.get_mut(b) {
                        *slot = Some(Kind::Math { first, active: touched, hash });
                    }
                    if let Some(slot) = math_of.get_mut(b) {
                        *slot = Some(k);
                    }
                    if let Some(f) = folded_body.get_mut(b) {
                        *f = rendered && !first;
                    }
                }
            }

            // Reading view: a code block shows its code, not its ``` fences.
            if mode == Mode::Reading {
                use pyrite_engine::model::line::{fence_closes, fence_open};
                let mut open = None;
                for (i, b) in doc.blocks.iter().enumerate() {
                    if b.kind != pyrite_engine::model::BlockKind::CodeBlock {
                        open = None;
                        continue;
                    }
                    let fence = match open {
                        None => {
                            open = fence_open(&b.text);
                            open.is_some()
                        }
                        Some(o) => {
                            let closes = fence_closes(&b.text, o);
                            if closes {
                                open = None;
                            }
                            closes
                        }
                    };
                    if fence && let Some(h) = folded_body.get_mut(i) {
                        *h = true;
                    }
                }
            }

            // Mermaid fences: shown as their diagram (on their first line) unless the selection
            // touches them in Live Preview, or in Source mode.
            let mut diagram_of: Vec<Option<String>> = vec![None; doc.blocks.len()];
            if mode != Mode::Source {
                for f in mermaid::fences(doc) {
                    let touched =
                        live && mode != Mode::Reading && f.blocks.start <= sel_b.block && sel_a.block < f.blocks.end;
                    if touched {
                        continue;
                    }
                    for b in f.blocks.clone() {
                        if let Some(h) = folded_body.get_mut(b) {
                            *h = b != f.blocks.start;
                        }
                    }
                    if let Some(slot) = diagram_of.get_mut(f.blocks.start) {
                        *slot = Some(f.source(doc));
                    }
                }
            }

            // Reading view: footnotes numbered, their definitions gathered at the end of the
            // note under a rule, in the order of their first reference.
            let notes = (mode == Mode::Reading).then(|| footnote::footnotes(doc)).filter(|n| !n.def_lines.is_empty());
            let gathered: Vec<usize> = notes.as_ref().map_or(Vec::new(), |n| n.notes.iter().map(|f| f.def).collect());
            let in_place: Vec<usize> =
                (0..doc.blocks.len()).filter(|i| !notes.as_ref().is_some_and(|n| n.is_def(*i))).collect();
            let rule_at = (!gathered.is_empty()).then_some(in_place.len());
            let order = in_place.into_iter().map(|i| (i, false)).chain(gathered.into_iter().map(|i| (i, true)));
            let mut rule = None;

            for (k, (i, at_end)) in order.enumerate() {
                let Some(block) = doc.blocks.get(i) else { continue };
                if rule_at == Some(k) {
                    let st = look.style(&[EDITOR, Node::with("hr", &["footnotes"])]);
                    y += st.margin.top;
                    let h = st.border_width.top + st.padding.top + st.padding.bottom + st.border_width.bottom;
                    let r = Rect::from_min_size(pos2(left, y), vec2(wrap, h.max(1.0)));
                    y = r.bottom() + st.margin.bottom;
                    rule = Some((r, st));
                }
                let hidden_here =
                    hidden.get(i).copied().unwrap_or(false) || folded_body.get(i).copied().unwrap_or(false);
                if hidden_here && !at_end {
                    continue;
                }
                let diagram = diagram_of.get(i).and_then(Option::as_ref).filter(|_| !at_end).map(|src| {
                    let st = crate::mermaid::frame_style(look, true);
                    let w = wrap - st.padding.left - st.padding.right - st.border_width.left - st.border_width.right;
                    let w = w.max(40.0);
                    (self.diagrams.get(ui, look, src, w), w)
                });
                let row = row_of.get(i).copied().flatten().filter(|_| !at_end);
                let (kind, active, cols) = match row {
                    Some((ti, role)) => {
                        let (active, cols) = grids.get(ti).map_or((false, None), |(a, c)| (*a, c.as_ref()));
                        // A rendered table shows no delimiter row.
                        if cols.is_some() && role == table::Role::Delimiter {
                            continue;
                        }
                        (Kind::Row(role), active, cols)
                    }
                    None if at_end => (Kind::Footnote, false, None),
                    None if diagram.is_some() => {
                        (Kind::Diagram(diagram.as_ref().is_some_and(|(d, _)| d.is_error())), false, None)
                    }
                    None => {
                        let kind = kind_of.get(i).copied().flatten().unwrap_or(Kind::Line);
                        let active = match kind {
                            Kind::Math { active, .. } => active,
                            _ => live && mode != Mode::Reading && i >= sel_a.block && i <= sel_b.block,
                        };
                        (kind, active, None)
                    }
                };
                let tex = math_of
                    .get(i)
                    .copied()
                    .flatten()
                    .filter(|_| !at_end)
                    .and_then(|k| maths.get(k))
                    .map_or("", |m| m.tex.as_str());
                let l = self.layout(ui, look, block, kind, tex, mode, active, wrap, cols, notes.as_ref());
                let st = &l.style;
                // A line the theme hides (`display: none`) still shows while it holds the
                // caret or the selection: what is being edited never disappears.
                if st.hidden && !(active || (i >= sel_a.block && i <= sel_b.block)) {
                    continue;
                }
                let (pad, border) = (st.padding, st.border_width);
                y += st.margin.top;
                let origin = pos2(left + pad.left + border.left, y + border.top + pad.top);
                // Embeds show under the line (Source mode shows only the text); a line of
                // nothing but embeds shows them in its place while the caret is elsewhere.
                let rendered = mode != Mode::Source && !active;
                let found = if mode == Mode::Source || matches!(kind, Kind::Row(_)) {
                    Vec::new()
                } else {
                    crate::embeds::of_line(&block.text, &l.links)
                };
                let hide_text = diagram.is_some()
                    || (rendered && !found.is_empty() && crate::embeds::only_embeds(&block.text, &l.links));
                let inner_w = (wrap - pad.left - pad.right - border.left - border.right).max(40.0);
                let mut placed = Vec::new();
                let mut ey = if hide_text { origin.y } else { origin.y + l.galley.size().y + 4.0 };
                if let Some((d, _)) = diagram {
                    let shown = crate::embeds::Shown::Diagram(d, inner_w);
                    let size = shown.size();
                    placed.push((Rect::from_min_size(pos2(origin.x, ey), size), shown));
                    ey += size.y + 6.0;
                }
                for (_, target) in &found {
                    if let Some(shown) = self.embeds.show(ui, look, s, target, inner_w) {
                        let size = shown.size();
                        placed.push((Rect::from_min_size(pos2(origin.x, ey), size), shown));
                        ey += size.y + 6.0;
                    }
                }
                let text_h = if hide_text && !placed.is_empty() { 0.0 } else { l.galley.size().y };
                let embeds_h = if placed.is_empty() { 0.0 } else { ey - origin.y - text_h - 6.0 };
                let frame = Rect::from_min_size(
                    pos2(left, y),
                    vec2(wrap, text_h + embeds_h.max(0.0) + border.top + pad.top + pad.bottom + border.bottom),
                );
                y = frame.bottom() + st.margin.bottom;
                let hide_text = hide_text && !placed.is_empty();
                lines.push(Line { block: i, layout: l, origin, frame, rendered, embeds: placed, hide_text });
            }
            self.cache.retain(|_, c| c.used);
            self.measured.retain(|_, m| m.used);
            let content =
                Rect::from_min_max(pos2(ui.max_rect().left(), top), pos2(ui.max_rect().right(), y + pad.bottom + room));
            let resp = ui.allocate_rect(content, Sense::click_and_drag());
            if let (Some(name), Some(rect)) = (view.title, title_rect)
                && let Some(new) = self.title_field(ui, look, &title_style, rect, view.tab, name)
            {
                asked = Some(new);
            }
            let painter = ui.painter();
            let clip = ui.clip_rect();

            // Focus Mode dims every paragraph but the caret's (the theme's `--focus-dim`).
            let fade = editor_style
                .var("--focus-dim")
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|f| f.is_finite())
                .unwrap_or(0.35)
                .clamp(0.05, 1.0);
            let mut faded = painter.clone();
            faded.multiply_opacity(fade);
            if let Some((r, st)) = &rule {
                paint_box(painter, *r, st);
            }
            for line in lines.iter().filter(|l| l.frame.intersects(clip)) {
                let ls = &line.layout.style;
                let painter =
                    if self.dim && (line.block < sel_a.block || line.block > sel_b.block) { &faded } else { painter };
                paint_box(painter, line.frame, ls);
                let text = doc.block(line.block).map_or("", |b| b.text.as_str());
                // The selection, under the text.
                if !sel.is_collapsed() && line.block >= sel_a.block && line.block <= sel_b.block {
                    let from = if line.block == sel_a.block { sel_a.off } else { 0 };
                    let to = if line.block == sel_b.block { sel_b.off } else { text.len() };
                    paint_selection(
                        painter,
                        line,
                        text,
                        from,
                        to,
                        line.block < sel_b.block,
                        tint(line.layout.selection.background, &line.layout.selection),
                    );
                }
                if !line.hide_text {
                    painter.galley(line.origin, Arc::clone(line.galley()), color(ls.color));
                    for b in &line.layout.boxes {
                        paint_checkbox(painter, line, b);
                    }
                    for ic in &line.layout.icons {
                        crate::icons::paint(ic.name, painter, icon_rect(line, ic), color(ic.style.color));
                    }
                    for m in &line.layout.maths {
                        paint_math(painter, line.origin + m.origin, m);
                    }
                }
                for (r, shown) in &line.embeds {
                    paint_embed(painter, *r, shown);
                }
            }

            // The caret (Reading view has none: it doesn't edit).
            let caret_line =
                if mode == Mode::Reading || !live { None } else { lines.iter().find(|l| l.block == sel.focus.block) };
            if let Some(line) = caret_line {
                let text = doc.block(line.block).map_or("", |b| b.text.as_str());
                let r = line.caret_rect(text, sel.focus.off);
                let ls = &line.layout.style;
                painter.line_segment([r.left_top(), r.left_bottom()], Stroke::new(caret_width, tint(ls.caret(), ls)));
                if self.reveal {
                    let align = if self.typewriter { Some(egui::Align::Center) } else { None };
                    ui.scroll_to_rect(r.expand(24.0), align);
                    self.reveal = false;
                }
                ui.ctx().output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: egui::IMEPurpose::Normal,
                        rect: content,
                        cursor_rect: r,
                        should_interrupt_composition: false,
                    });
                });
            }

            // What is under the pointer: a box, a link (on a rendered line, or with Mod), text.
            let mods = ui.input(|i| i.modifiers);
            if let Some(p) = resp.hover_pos() {
                let target = target_at(&lines, doc, p, mods.command, mode, notes.as_ref());
                ui.ctx().set_cursor_icon(match target {
                    Some(Target::Box(_) | Target::Link(..) | Target::Fold(_) | Target::Jump(_)) => {
                        egui::CursorIcon::PointingHand
                    }
                    _ => egui::CursorIcon::Text,
                });
            }
            // Another pane: a click makes it the active one.
            if !live {
                if resp.clicked() || resp.drag_started() {
                    asked = Some(Action::Focus);
                }
                self.lines = lines;
                return;
            }
            // Mouse: a click on a box toggles it, on a link follows it; otherwise press places
            // the caret (Shift extends) and drag extends.
            if let Some(p) = resp.interact_pointer_pos()
                && let Some(at) = hit_lines(&lines, doc, p)
            {
                let target =
                    if resp.clicked() { target_at(&lines, doc, p, mods.command, mode, notes.as_ref()) } else { None };
                asked = match target {
                    Some(Target::Box(block)) => Some(Action::ToggleTask(block)),
                    Some(Target::Fold(block)) => {
                        Some(Action::Run("format.toggleCalloutFold", serde_json::json!({"block": block})))
                    }
                    Some(Target::Jump(to)) => {
                        if let Some(l) = lines.iter().find(|l| l.block == to) {
                            ui.scroll_to_rect(l.frame.expand(24.0), Some(egui::Align::Center));
                        }
                        self.jumped = Some(Jump { to });
                        None
                    }
                    Some(Target::Link(pos, rendered)) => Some(Action::FollowLink(pos, rendered && mods.command)),
                    None if resp.drag_started() || (resp.clicked() && !resp.dragged()) => {
                        Some(Action::Select(if mods.shift {
                            Selection { anchor: sel.anchor, focus: at }
                        } else {
                            Selection::caret(at)
                        }))
                    }
                    None if resp.dragged() => Some(Action::Select(Selection { anchor: sel.anchor, focus: at })),
                    None => None,
                };
            }
            // Right click: outside the selection it moves the caret there first (inside, the
            // selection stays for the menu to act on).
            if resp.secondary_clicked()
                && let Some(p) = resp.interact_pointer_pos()
                && let Some(at) = hit_lines(&lines, doc, p)
            {
                let (a, b) = sel.ordered();
                if sel.is_collapsed() || at < a || at > b {
                    asked = Some(Action::Select(Selection::caret(at)));
                }
            }
            resp.context_menu(|ui| {
                if let Some((id, params)) = crate::menu::editor(ui, look, s) {
                    asked = Some(Action::Run(id, params));
                }
            });
            self.lines = lines;
        });
        self.viewport_h = scroll.inner_rect.height();
        if asked.is_some() {
            self.goal_x = None;
        }
        asked
    }

    /// The note's title on top, editable: Enter or leaving the field renames the note (Escape
    /// gives up); while it isn't being edited it follows the file's name.
    fn title_field(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        style: &pyrite_engine::style::ComputedStyle,
        rect: Rect,
        tab: u64,
        name: &str,
    ) -> Option<Action> {
        let id = ui.id().with(("inline-title", tab));
        let editing = ui.memory(|m| m.has_focus(id));
        if !editing || self.title.0 != tab {
            self.title = (tab, name.to_string());
        }
        let edit = egui::TextEdit::singleline(&mut self.title.1)
            .id(id)
            .font(look.font(style))
            .text_color(crate::look::color(style.color))
            .frame(egui::Frame::NONE)
            .desired_width(rect.width())
            .margin(egui::Margin::ZERO);
        let resp = ui.put(rect, edit);
        self.title_rect = Some(rect);
        // bugs/Nom de fichier : a character a name can't hold never enters the field (it used
        // to, and the rename then failed and the title went back to the old name).
        // Only what is typed: a name that already holds one (made elsewhere) shows as it is.
        if resp.changed()
            && let Some(c) = pyrite_engine::model::forbidden_name_char(&self.title.1)
        {
            self.title.1.retain(|c| !pyrite_engine::model::FORBIDDEN_NAME_CHARS.contains(&c) && !c.is_control());
            self.title_notice = Some(format!("A name can't contain {c} (nor / \\ : * ? \" < > |)."));
        }
        if let Some(notice) = self.title_notice.as_ref().filter(|_| resp.has_focus()) {
            egui::Area::new(id.with("notice")).order(egui::Order::Tooltip).fixed_pos(rect.left_bottom()).show(
                ui.ctx(),
                |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| ui.colored_label(ui.visuals().error_fg_color, notice));
                },
            );
        }
        if resp.lost_focus() {
            self.title_notice = None;
            let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let new = self.title.1.trim().to_string();
            self.title = (tab, name.to_string());
            if !escaped && !new.is_empty() && new != name {
                return Some(Action::Rename(new));
            }
        }
        None
    }

    /// The position one visual row up or down from `from` (or a page, `page: true`), keeping
    /// the caret's x. `None` when the layout doesn't know the position yet.
    pub fn vertical(&mut self, doc: &Document, from: Pos, down: bool, page: bool) -> Option<Pos> {
        let li = self.lines.iter().position(|l| l.block == from.block)?;
        let line = self.lines.get(li)?;
        let text = doc.block(from.block).map_or("", |b| b.text.as_str());
        let caret = line.caret_rect(text, from.off);
        let x = *self.goal_x.get_or_insert(caret.left());
        let step = if page { (self.viewport_h - 40.0).max(40.0) } else { caret.height().max(1.0) * 0.5 + 2.0 };
        // A point just past the caret's row, then the row there.
        let mut y = if down {
            caret.bottom() + if page { step } else { 2.0 }
        } else {
            caret.top() - if page { step } else { 2.0 }
        };
        if !page {
            // Within this galley, find the next row's middle.
            let row_y = |l: &Line, r: &egui::epaint::text::PlacedRow| l.origin.y + r.pos.y + r.row.size.y / 2.0;
            let rows: Vec<f32> = line.galley().rows.iter().map(|r| row_y(line, r)).collect();
            let next = if down {
                rows.iter().copied().find(|ry| *ry > caret.bottom())
            } else {
                rows.iter().rev().copied().find(|ry| *ry < caret.top())
            };
            y = match next {
                Some(ry) => ry,
                None => {
                    let other = if down {
                        self.lines.get(li.saturating_add(1))
                    } else {
                        li.checked_sub(1).and_then(|j| self.lines.get(j))
                    };
                    let Some(o) = other else {
                        return Some(if down { doc.end() } else { doc.start() });
                    };
                    let r = if down { o.galley().rows.first() } else { o.galley().rows.last() };
                    r.map_or(o.rect().center().y, |r| row_y(o, r))
                }
            };
        }
        let first = self.lines.first()?;
        let last = self.lines.last()?;
        if y < first.rect().top() {
            return Some(doc.start());
        }
        if y > last.rect().bottom() {
            return Some(doc.end());
        }
        hit_lines(&self.lines, doc, pos2(x, y))
    }
}

/// A clickable thing under the pointer.
enum Target {
    Box(usize),
    /// A foldable callout's title (its icon or chevron; in Reading view, the whole line).
    Fold(usize),
    /// A footnote's reference or its way back: the line to go to.
    Jump(usize),
    /// A link, and whether its line is rendered (a plain click follows it there; Mod+click
    /// opens it in a new tab).
    Link(Pos, bool),
}

/// Where an icon is painted on screen: a square over its em space.
fn icon_rect(line: &Line, ic: &Icon) -> Rect {
    let g = line.galley();
    let r0 = g.pos_from_cursor(CCursor::new(ic.at));
    let r1 = g.pos_from_cursor(CCursor::new(ic.at.saturating_add(1)));
    let em = ic.style.font_size.max(4.0);
    let w = if (r1.top() - r0.top()).abs() < 0.5 && r1.left() > r0.left() { r1.left() - r0.left() } else { em };
    let size = (em * 1.1).min(w.max(8.0) * 1.1);
    Rect::from_center_size(pos2(r0.left() + w / 2.0, r0.center().y), Vec2::splat(size)).translate(line.origin.to_vec2())
}

fn target_at(
    lines: &[Line],
    doc: &Document,
    p: Pos2,
    command: bool,
    mode: Mode,
    notes: Option<&Footnotes>,
) -> Option<Target> {
    let line = lines.iter().find(|l| l.frame.contains(p))?;
    // A foldable callout's title: its icons, or (Reading view) the whole line.
    let foldable = line.layout.icons.iter().any(|ic| ic.role == IconRole::Fold);
    for ic in &line.layout.icons {
        if !icon_rect(line, ic).expand(3.0).contains(p) {
            continue;
        }
        match ic.role {
            IconRole::Back => {
                let note = notes.and_then(|n| n.defined_at(line.block));
                return note.map(|n| Target::Jump(n.first_ref.0));
            }
            _ if foldable => return Some(Target::Fold(line.block)),
            _ => {}
        }
    }
    if foldable && mode == Mode::Reading {
        return Some(Target::Fold(line.block));
    }
    let c = line.galley().cursor_from_pos(p - line.origin).index.0;
    // Reading view: a footnote's number leads to its definition at the end.
    if let Some(n) = notes.filter(|_| mode == Mode::Reading) {
        let text = doc.block(line.block).map_or("", |b| b.text.as_str());
        if let Some(def) = n.ref_at(text, line.offset_of(text, c)) {
            return Some(Target::Jump(def));
        }
    }
    // A box spans its placeholder: the click lands on either side of its first character.
    if line.layout.boxes.iter().any(|b| c >= b.shown.start && c <= b.shown.end) {
        return Some(Target::Box(line.block));
    }
    if !(line.rendered || command) {
        return None;
    }
    let text = doc.block(line.block).map_or("", |b| b.text.as_str());
    let off = line.offset_of(text, c);
    line.layout
        .links
        .iter()
        .find(|l| l.range.start < off && off < l.range.end || (l.range.start == off && c > 0))
        .map(|l| Target::Link(Pos::new(line.block, l.range.start.max(off).min(l.range.end)), line.rendered))
}

/// The source position under a screen point: the line whose box is nearest vertically.
fn hit_lines(lines: &[Line], doc: &Document, p: Pos2) -> Option<Pos> {
    let line = lines.iter().min_by(|a, b| {
        let d = |l: &Line| {
            let r = l.rect();
            if p.y < r.top() {
                r.top() - p.y
            } else if p.y > r.bottom() {
                p.y - r.bottom()
            } else {
                0.0
            }
        };
        d(a).total_cmp(&d(b))
    })?;
    let text = doc.block(line.block).map_or("", |b| b.text.as_str());
    let off = line.hit(text, p);
    Some(doc.clamp(Pos::new(line.block, off)))
}

/// Selection rectangles of `from..to` in one line, row by row; `to_eol` extends the last row
/// to show that the line break is selected.
fn paint_selection(
    painter: &egui::Painter,
    line: &Line,
    text: &str,
    from: usize,
    to: usize,
    to_eol: bool,
    fill: egui::Color32,
) {
    let (a, b) = (line.cursor_of(text, from), line.cursor_of(text, to));
    let mut idx = 0usize;
    for row in &line.galley().rows {
        let n = row.char_count_including_newline().0;
        let (r0, r1) = (idx, idx.saturating_add(row.char_count_excluding_newline().0));
        idx = idx.saturating_add(n);
        let (s0, s1) = (a.max(r0), b.min(r1));
        let last_row = idx >= b && b <= r1;
        if s0 > s1 || (s0 == s1 && !(to_eol && last_row)) {
            continue;
        }
        let x0 = row.pos.x + row.x_offset(s0.saturating_sub(r0).into());
        let mut x1 = row.pos.x + row.x_offset(s1.saturating_sub(r0).into());
        if to_eol && b >= r1 && idx >= line.galley().end().index.0 {
            x1 += 6.0;
        }
        let rect = Rect::from_min_max(pos2(x0, row.pos.y), pos2(x1, row.pos.y + row.row.size.y));
        painter.rect_filled(rect.translate(line.origin.to_vec2()), 2.0, fill);
    }
}

/// A to-do checkbox, drawn over its placeholder: a rounded square, a check when done.
fn paint_checkbox(painter: &egui::Painter, line: &Line, b: &Checkbox) {
    let r0 = line.galley().pos_from_cursor(CCursor::new(b.shown.start));
    let size = (b.style.font_size * 0.85).max(8.0);
    let min = pos2(r0.left() + 1.0, r0.center().y - size / 2.0) + line.origin.to_vec2();
    let rect = Rect::from_min_size(min, Vec2::splat(size));
    let c = color(b.style.color);
    let stroke = Stroke::new((size / 9.0).max(1.2), c);
    if b.checked {
        painter.rect_filled(rect, size / 5.0, c);
        let ink = Stroke::new((size / 7.0).max(1.4), color(pyrite_engine::style::Rgba::rgb(255, 255, 255)));
        let p = |x: f32, y: f32| pos2(rect.left() + x * size, rect.top() + y * size);
        painter.line_segment([p(0.22, 0.52), p(0.42, 0.72)], ink);
        painter.line_segment([p(0.42, 0.72), p(0.78, 0.30)], ink);
    } else {
        painter.rect_stroke(rect, size / 5.0, stroke, egui::StrokeKind::Inside);
    }
}

/// Paint an embed in its place: a picture, or a note's text (or a missing name) in its frame.
fn paint_embed(painter: &egui::Painter, r: Rect, shown: &crate::embeds::Shown) {
    use crate::embeds::Shown;
    match shown {
        Shown::Image(tex, _) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(*tex, r, uv, egui::Color32::WHITE);
        }
        Shown::Note(g, st) | Shown::Missing(g, st) => {
            paint_box(painter, r, st);
            painter.galley(r.min + vec2(st.padding.left, st.padding.top), Arc::clone(g), color(st.color));
        }
        Shown::Diagram(d, _) => d.paint(painter, r, egui::Color32::GRAY),
    }
}

/// Markdown text laid out as in Reading view, for small views such as a canvas's text cards:
/// each line's runs styled by the theme (headings, emphasis, code, links, tasks…), fonts
/// scaled by `scale`, wrapped at `wrap`. No boxes, icons or embeds.
pub fn markdown_job(look: &mut Look, text: &str, wrap: f32, scale: f32) -> LayoutJob {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(wrap.max(10.0)), ..LayoutJob::default() };
    let Ok(doc) = Document::from_text(text) else { return job };
    let code_lines = code::lines(&doc);
    for (i, block) in doc.blocks.iter().enumerate() {
        let kind = code_lines.get(i).copied().flatten().map_or(Kind::Line, Kind::Code);
        let (pieces, line_style, _, rl) = pieces(look, block, kind, "", Mode::Reading, false, None);
        let done = rl.elem.classes.contains(&"done");
        if i > 0 {
            let mut f = look.text_format(&line_style);
            f.font_id.size *= scale;
            job.append("\n", 0.0, f);
        }
        for p in pieces.iter().filter(|p| p.display != Display::Hidden) {
            let mut f = p.format.clone();
            f.font_id.size = (f.font_id.size * scale).max(1.0);
            let text = if p.is_box { if done { "☑ " } else { "☐ " } } else { p.text.as_str() };
            job.append(text, 0.0, f);
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_headings_hide_their_section() {
        let mut d = Document::from_text("# A\na\n## B\nb\n# C\nc").unwrap_or_default();
        let _ = d.update_blocks(Pos::new(0, 0), Pos::new(0, 0), |b| b.folded = true);
        assert_eq!(folded_blocks(&d), vec![false, true, true, true, false, false]);
    }

    #[test]
    fn shown_and_source_offsets_map_both_ways() {
        // "**b** x" in Live Preview, inactive: shown "b x".
        let segs = vec![
            Seg { shown: 0..0, source: 0..2, verbatim: false },
            Seg { shown: 0..1, source: 2..3, verbatim: true },
            Seg { shown: 1..1, source: 3..5, verbatim: false },
            Seg { shown: 1..3, source: 5..7, verbatim: true },
        ];
        let text = "**b** x";
        assert_eq!(cursor_of(&segs, text, 0), 0);
        assert_eq!(cursor_of(&segs, text, 3), 1);
        assert_eq!(cursor_of(&segs, text, 7), 3);
        assert_eq!(offset_of(&segs, text, 0), 2);
        assert_eq!(offset_of(&segs, text, 2), 6);
        assert_eq!(offset_of(&segs, text, 3), 7);
    }
}
