//! Where a note's lines go: their heights (measured, or guessed until they are laid out), which
//! lines to place (those in view and around the caret), and each line laid out in its place with
//! what it embeds. A frame costs the same on a page and on 200,000 lines.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::{Pos2, Rect, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::model::line::Direction;
use pyrite_engine::model::{Block, Document};
use pyrite_engine::render::mermaid::FenceKind;
use pyrite_engine::render::{Mode, table};
use pyrite_engine::style::{ComputedStyle, Node};

use super::layout::{Columns, Kind, Layout, Line};
use super::pieces::Showing;
use super::run::{MIN_TEXT_WIDTH, Room};
use super::structure::{self, LineInfo, Structure};
use super::{EDITOR, Editor, View, paint, spelling};
use crate::look::Look;

/// The note a frame shows: what each of its steps reads.
#[derive(Clone, Copy)]
pub(super) struct Note<'a> {
    pub(super) s: &'a Session,
    pub(super) st: &'a Structure,
    pub(super) view: View<'a>,
    pub(super) mode: Mode,
}

/// The column grid of each rendered table met in a frame, by its index (`None`: not one).
type Grids = HashMap<usize, Option<Columns>>;

/// Room between a line's text and what it embeds, under it.
const EMBED_TOP: f32 = 4.0;
/// Room between two things a line embeds.
const EMBED_GAP: f32 = 6.0;

/// The rule above the footnotes gathered at the end (Reading view).
pub(super) struct Rule {
    pub(super) style: Arc<ComputedStyle>,
    /// All the height it takes, margins included.
    pub(super) room: f32,
}

impl Rule {
    /// Its box, placed at `y`, which is moved past it.
    fn placed(&self, at: &Geometry, y: &mut f32) -> Rect {
        let rs = &self.style;
        *y += rs.margin.top;
        let h = rs.border_width.top + rs.padding.top + rs.padding.bottom + rs.border_width.bottom;
        let r = Rect::from_min_size(pos2(at.left, *y), vec2(at.wrap, h.max(1.0)));
        *y = r.bottom() + rs.margin.bottom;
        r
    }
}

/// Where the lines go this frame: the text's left edge, its width, and the first line's top
/// (below the inline title); and the room the pane has across, readable line or not (where a
/// wide table can go: Settings › Editor › Wide tables).
#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub(super) left: f32,
    pub(super) wrap: f32,
    pub(super) first_top: f32,
    pub(super) room_left: f32,
    pub(super) room: f32,
}

impl Geometry {
    /// The same, `need` wide (no wider than the pane's room), centred on the text where the
    /// pane leaves room for it.
    fn widened(&self, need: f32) -> Geometry {
        let wrap = need.min(self.room).max(self.wrap);
        let centre = self.left + self.wrap / 2.0;
        let left = (centre - wrap / 2.0).clamp(self.room_left, (self.room_left + self.room - wrap).max(self.room_left));
        Geometry { left, wrap, ..*self }
    }
}

/// A line laid out and placed ([`Editor::place_line`]): what a [`Line`] is made of.
struct Placed {
    layout: Arc<Layout>,
    kind: Kind,
    origin: Pos2,
    frame: Rect,
    open: Option<std::ops::Range<usize>>,
    embeds: Vec<(Rect, crate::embeds::Shown)>,
    hide_text: bool,
    code_label: Option<Arc<egui::Galley>>,
    misspelled: spelling::Words,
}

impl Placed {
    /// The line `block` of the note, the `seq`-th of those it shows, in run `run`.
    fn line(self, block: usize, seq: usize, run: usize) -> Line {
        let Placed { layout, origin, frame, open, embeds, hide_text, code_label, misspelled, .. } = self;
        Line { block, seq, run, layout, origin, frame, open, embeds, hide_text, code_label, misspelled }
    }
}

/// What a line shows besides its text: a fence's drawing, the pictures and notes it embeds.
struct Beneath {
    placed: Vec<(Rect, crate::embeds::Shown)>,
    /// They show in the text's place, not under it.
    hide_text: bool,
    /// The height the text takes, then what they take.
    text: f32,
    below: f32,
}

/// What a drawn fence shows.
enum Figure {
    Diagram(Arc<crate::mermaid::Drawn>),
    Query(Arc<crate::query_block::Results>),
    /// What a module draws; `true`: only why it can't.
    Widget(Arc<crate::widgets::Shot>, bool),
}

impl Figure {
    /// It says why it can't be shown.
    fn is_error(&self) -> bool {
        match self {
            Figure::Diagram(d) => d.is_error(),
            Figure::Query(q) => q.is_error(),
            Figure::Widget(_, error) => *error,
        }
    }

    /// It as shown in a line, `width` wide.
    fn shown(self, width: f32) -> crate::embeds::Shown {
        match self {
            Figure::Diagram(d) => crate::embeds::Shown::Diagram(d, width),
            Figure::Query(q) => crate::embeds::Shown::Query(q, width),
            Figure::Widget(shot, _) => crate::embeds::Shown::Widget(shot),
        }
    }
}

/// The way a rendered table goes: its first header cell's (its first strong character's; a
/// cell without one left to right), as in Obsidian 1.15.1. Its cells each go their own way.
pub(super) fn table_way(doc: &Document, t: &table::Table) -> Direction {
    let Some(head) = doc.block(t.blocks.start) else { return Direction::Ltr };
    let first = table::cells(&head.text).into_iter().next().and_then(|r| head.text.get(r));
    first.and_then(pyrite_engine::model::line::direction).unwrap_or(Direction::Ltr)
}

impl Note<'_> {
    /// The part of line `i` the selection touches, whose syntax Live Preview shows (`None`:
    /// none, or a line that shows its source some other way).
    fn reveal(&self, i: usize, block: &Block, kind: Kind, active: bool) -> Option<(usize, usize)> {
        let (a, b) = self.view.sel.ordered();
        let selected = self.view.active && self.selects(i);
        let edited = (active && kind == Kind::Line) || (selected && matches!(kind, Kind::Row(_)));
        (edited && self.mode == Mode::LivePreview).then(|| {
            let from = if a.block == i { a.off } else { 0 };
            let to = if b.block == i { b.off } else { block.text.len() };
            (from, to)
        })
    }

    /// Whether the selection goes through line `i`.
    fn selects(&self, i: usize) -> bool {
        let (a, b) = self.view.sel.ordered();
        i >= a.block && i <= b.block
    }
}

impl Editor {
    /// The note's structure, made again only when the note (or the view mode) changed, and
    /// not even then when only plain lines changed; `true`: it may have changed.
    pub(super) fn structure_of(&mut self, s: &Session, doc: &Document, mode: Mode) -> (Structure, bool) {
        let version = s.plugins.version;
        let nested = self.nested;
        let made = || Structure::with_modules(doc, mode, version, |info| !nested && s.draws_block(info));
        match self.structure.take().filter(|st| st.drawn_by() == version) {
            Some(st) if st.current(doc, mode) => (st, false),
            Some(mut st) => {
                if !st.follow(doc, mode) {
                    st = made();
                }
                (st, true)
            }
            None => (made(), true),
        }
    }

    /// Every line's height: measured, or guessed from its length until it is laid out; then
    /// the tops added up. Returns the style of the rule above the footnotes gathered at the
    /// end (Reading view) and the room it takes, when there is one.
    pub(super) fn measure(
        &mut self,
        look: &mut Look,
        editor_style: &ComputedStyle,
        note: &Note<'_>,
        rebuilt: bool,
        wrap: f32,
    ) -> Option<Rule> {
        let Note { st, view, mode, .. } = *note;
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (mode as u8, wrap.to_bits(), look.theme.version(), look.fonts_key()).hash(&mut h);
            h.finish()
        };
        // Before any plain line was measured: the editor's font and line height, and a little
        // room.
        let row_h = if self.typical_row > 4.0 {
            self.typical_row
        } else {
            editor_style.font_size.max(4.0) * editor_style.line_height.max(1.2) + 4.0
        };
        let char_w = editor_style.font_size.max(4.0) * 0.5;
        let (doc, sel, live) = (view.doc, view.sel, view.active);
        let guess = |k: usize| {
            let Some(e) = st.entries.get(k) else { return 0.0 };
            if st.line(doc, *e, sel, live).hidden {
                return 0.0;
            }
            let chars = doc.block(e.block).map_or(0, |b| b.text.chars().count()) as f32;
            row_h * (chars * char_w / wrap).ceil().max(1.0)
        };
        self.heights.sync(rebuilt, || st.ids().collect(), key, guess);
        let rule = st.rule_at.map(|_| {
            let rs = look.style(&[EDITOR, Node::with("hr", &["footnotes"])]);
            let room = rs.margin.top
                + rs.border_width.top
                + rs.padding.top
                + rs.padding.bottom
                + rs.border_width.bottom
                + rs.margin.bottom;
            Rule { style: rs, room }
        });
        self.add_up_heights(st, rule.as_ref());
        rule
    }

    /// The tops of the lines, from their heights: the note's end moves with those measured.
    pub(super) fn add_up_heights(&mut self, st: &Structure, rule: Option<&Rule>) {
        self.heights.add_up(st.rule_at.zip(rule).map(|(k, rule)| (k, rule.room)));
    }

    /// The lines to place: those in view and a view's height around them (scrolling shows them
    /// next), and the same around the caret (the keyboard moves through them), merged into
    /// runs. `above`: from the scrolled content's top to the first line's.
    pub(super) fn runs(&self, note: &Note<'_>, viewport: Rect, above: f32) -> Vec<Range<usize>> {
        let Note { st, view, .. } = *note;
        let n = st.entries.len();
        let over = viewport.height().max(200.0);
        let around = |a: f32, b: f32| self.heights.at(a)..(self.heights.at(b) + 1).min(n);
        let mut runs = vec![around(viewport.min.y - above - over, viewport.max.y - above + over)];
        if let Some(k) = st.entry_of(view.sel.focus.block).filter(|_| view.active) {
            let at = self.heights.top(k);
            runs.push(around(at - over, at + over));
        }
        runs.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for r in runs {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        merged
    }

    /// Lay out and place the lines of each run, measuring them as they go; and the rule
    /// above the gathered footnotes, if a run reaches it.
    pub(super) fn place(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        at: &Geometry,
        runs: Vec<Range<usize>>,
        rule: Option<&Rule>,
    ) -> (Vec<Line>, Option<Rect>) {
        let st = note.st;
        let mut lines = Vec::new();
        let mut grids: Grids = HashMap::new();
        let mut rule_rect = None;
        for (run, range) in runs.into_iter().enumerate() {
            let mut y = at.first_top + self.heights.top(range.start);
            if st.rule_at == Some(range.start) {
                y -= rule.map_or(0.0, |rule| rule.room);
            }
            for k in range {
                let Some(&entry) = st.entries.get(k) else { continue };
                if let Some(rule) = rule.filter(|_| st.rule_at == Some(k)) {
                    rule_rect = Some(rule.placed(at, &mut y));
                }
                let top = y;
                let joined = self.joins(note, &lines, run, entry);
                let placed = self.place_line(ui, look, note, at, &mut grids, entry, joined, &mut y);
                let height = (y - top).max(0.0);
                if let Some(p) = &placed {
                    self.learn_row(k, p, y - top);
                }
                self.heights.measured(k, if placed.is_some() { height } else { 0.0 });
                lines.extend(placed.map(|p| p.line(entry.block, k, run)));
            }
        }
        (lines, rule_rect)
    }

    /// Plain one-row lines teach the guess for the lines not laid out yet: line `k`, `height`
    /// tall, if it is one not measured yet.
    fn learn_row(&mut self, k: usize, p: &Placed, height: f32) {
        let plain = p.kind == Kind::Line && p.embeds.is_empty();
        if plain && p.layout.galley.rows.len() == 1 && !self.heights.known(k) {
            self.typical_row = if self.typical_row > 4.0 { self.typical_row * 0.9 + height * 0.1 } else { height };
        }
    }

    /// Strict line breaks in Reading view: where line `entry` goes on with the paragraph of
    /// the line placed just before it (Markdown joins a paragraph's lines): its first row
    /// starts after that line's text, on its last row (`lead`, in the galley), at `top` on
    /// screen; a lead too far right starts it on the next row. `None`: it starts a line.
    fn joins(&self, note: &Note<'_>, lines: &[Line], run: usize, entry: structure::Entry) -> Option<(f32, f32)> {
        let Note { s, st, view, mode } = *note;
        if !s.options.strict_line_breaks || mode != Mode::Reading || entry.at_end {
            return None;
        }
        let prev = lines.last().filter(|l| l.run == run && l.block.checked_add(1) == Some(entry.block))?;
        let joinable = |i: usize| st.line(view.doc, structure::Entry { block: i, at_end: false }, view.sel, false).kind;
        if !prev.embeds.is_empty()
            || prev.hide_text
            || joinable(prev.block) != Kind::Line
            || joinable(entry.block) != Kind::Line
        {
            return None;
        }
        let (a, b) = (view.doc.block(prev.block)?, view.doc.block(entry.block)?);
        // A right-to-left line starts a row of its own: its rows go from the right.
        if prev.layout.bidi.is_some() || crate::bidi::has_rtl(&b.text) {
            return None;
        }
        if !pyrite_engine::render::joins_next(a, b) {
            return None;
        }
        let row = prev.galley().rows.last()?;
        let space = prev.layout.style.font_size.max(4.0) * 0.3;
        let lead = row.rect().max.x + space;
        // The column's width, from the line's text start; a few em must be left on the row.
        let room = prev.frame.right() - prev.origin.x;
        Some(if lead + space * 10.0 < room {
            // (Its rows' places count its half leading above; the line's own is added again.)
            (lead, prev.origin.y + row.rect().min.y - prev.layout.above)
        } else {
            (0.0, prev.origin.y + row.rect().max.y - prev.layout.above)
        })
    }

    /// One line laid out and placed at `y` (moved past it). `None`: the line doesn't show
    /// (hidden by the structure, a rendered table's delimiter row, or the theme's
    /// `display: none` away from the selection).
    fn place_line(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        at: &Geometry,
        grids: &mut Grids,
        entry: structure::Entry,
        joined: Option<(f32, f32)>,
        y: &mut f32,
    ) -> Option<Placed> {
        let Note { s, st, view, mode } = *note;
        let i = entry.block;
        let block = view.doc.blocks.get(i)?;
        let info = st.line(view.doc, entry, view.sel, view.active);
        if info.hidden {
            return None;
        }
        let figure = self.figure(ui, look, note, &info, at.wrap);
        let kind = match &figure {
            // In place of the fence's code (else under it, while it is edited).
            Some(figure) if info.diagram.is_some() => Kind::Diagram(figure.is_error()),
            _ => info.kind,
        };
        let cols = self.grid(ui, look, note, &info, at, grids);
        // A rendered table shows no delimiter row.
        if cols.is_some() && kind == Kind::Row(table::Role::Delimiter) {
            return None;
        }
        // A table wider than the readable line takes the room it needs.
        let need = cols.map(|c| c.total() + c.inset).filter(|need| *need > at.wrap + 0.5);
        let at = &need.map_or(*at, |need| at.widened(need));
        let reveal = note.reveal(i, block, kind, info.active);
        let tex = info.math.map_or("", |m| st.tex(m));
        let dressers = Some(s).filter(|s| s.dresses_lines());
        let line = Showing { block, kind, tex, mode, active: info.active, reveal, notes: st.notes.as_ref(), dressers };
        let dir = self.way(note, i, block, kind, info.table.filter(|_| cols.is_some()));
        let room = Room { lead: joined.map_or(0.0, |(lead, _)| lead), wrap: at.wrap, cols, dir };
        let l = self.layout(ui, look, block, &line, &room);
        let ls = &l.style;
        // A line the theme hides (`display: none`) still shows while it holds the caret or the
        // selection: what is being edited never disappears.
        if ls.hidden && !(info.active || note.selects(i)) {
            return None;
        }
        let (pad, border) = (ls.padding, ls.border_width);
        // A line going on with the paragraph above sits on that paragraph's last row (or the
        // row under it), without margins between them.
        let top = match joined {
            Some((_, top)) => top - border.top - pad.top,
            None => *y + ls.margin.top,
        };
        let mut origin = pos2(at.left + pad.left + border.left, top + border.top + pad.top);
        let beneath = self.beneath(ui, look, note, &line, &l, figure, origin, at.wrap);
        // A rendered table row is as wide as its columns (its borders close the table there).
        let width = match l.cells.iter().map(|(x, w, _)| x + w).reduce(f32::max) {
            Some(right) => (pad.left + border.left + right + pad.right + border.right).min(at.wrap),
            None => at.wrap,
        };
        // A right-to-left table sits at the right.
        let shift = if !l.cells.is_empty() && dir == Direction::Rtl { (at.wrap - width).max(0.0) } else { 0.0 };
        origin.x += shift;
        let height = beneath.text + beneath.below.max(0.0) + border.top + pad.top + pad.bottom + border.bottom;
        let frame = Rect::from_min_size(pos2(at.left + shift, top), vec2(width, height));
        *y = frame.bottom() + ls.margin.bottom;
        Some(Placed {
            kind,
            origin,
            frame,
            open: if mode == Mode::Source { Some(pyrite_engine::render::ALL) } else { reveal.map(|(a, b)| a..b) },
            embeds: beneath.placed,
            hide_text: beneath.hide_text,
            code_label: info.code_label.as_deref().and_then(|name| paint::code_label(ui, look, name)),
            misspelled: self.spelling.of(s, block, mode != Mode::Reading && !view.preview),
            layout: l,
        })
    }

    /// What the fence a line starts (shown drawn) or ends (being edited) draws: its diagram,
    /// or the notes its search or its base finds.
    fn figure(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        info: &LineInfo,
        wrap: f32,
    ) -> Option<Figure> {
        let fence = info.diagram.or(info.diagram_under)?;
        let (kind, source) = note.st.drawn_source(fence, note.view.doc)?;
        let frame = crate::mermaid::frame_style(look, true);
        let (pad, border) = (frame.padding, frame.border_width);
        let width = (wrap - pad.left - pad.right - border.left - border.right).max(MIN_TEXT_WIDTH);
        Some(match kind {
            FenceKind::Diagram => Figure::Diagram(self.diagrams.get(ui, look, &source, width)),
            FenceKind::Query => Figure::Query(self.queries.get(ui, look, note.s, &source, width)),
            FenceKind::Base => {
                let source = crate::query_block::BaseSource::Yaml(&source);
                Figure::Query(self.queries.base(ui, look, note.s, source, None, width))
            }
            FenceKind::Extension => {
                let info = note.st.drawn_info(fence, note.view.doc);
                let subject = pyrite_engine::plugins::Subject::Block { info, source };
                let at = note.view.path.and_then(|p| pyrite_engine::vault::note_path(note.s, p));
                let at = at.map(|p| Arc::from(p.as_str()));
                let widget = self.drawings.tree(ui.ctx(), note.s, subject, at)?;
                let laid = self.drawings.laid(ui, look, note.s, EDITOR, &widget, (width, false));
                Figure::Widget(Arc::new(laid.shot()), widget.is_error())
            }
        })
    }

    /// The column grid of the rendered table a row is in (measured over all its rows), in the
    /// pane's width when it may go past the readable line (Wide tables). `None`: no table, or
    /// one that shows its source.
    fn grid<'g>(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        info: &LineInfo,
        at: &Geometry,
        grids: &'g mut Grids,
    ) -> Option<&'g Columns> {
        let t = info.table.filter(|_| note.mode != Mode::Source && !info.active)?;
        let room = if note.s.options.wide_tables { at.room } else { at.wrap };
        grids
            .entry(t)
            .or_insert_with(|| note.st.table(t).map(|tb| self.columns(ui, look, note.view.doc, tb, note.mode, room)))
            .as_ref()
    }

    /// The way line `i` goes. A rendered table (`table`) goes the way of its first header
    /// cell; code from the left; in Reading view a line without a strong character goes left
    /// to right, not the way of the line before (Obsidian 1.15.1).
    fn way(&mut self, note: &Note<'_>, i: usize, block: &Block, kind: Kind, table: Option<usize>) -> Direction {
        let doc = note.view.doc;
        match table.and_then(|t| note.st.table(t)) {
            Some(t) => table_way(doc, t),
            None if matches!(kind, Kind::Code { .. }) => Direction::Ltr,
            None if note.mode == Mode::Reading => {
                pyrite_engine::model::line::direction(&block.text).unwrap_or(Direction::Ltr)
            }
            None => self.ways.of(doc, i),
        }
    }

    /// What `line`, laid out as `l` with its text at `origin`, shows besides its text: the
    /// drawing of its fence, and its embeds. They go under the text (Source mode shows only the
    /// text); a line of nothing but embeds shows them in its place while the caret is elsewhere.
    fn beneath(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        line: &Showing<'_>,
        l: &Layout,
        figure: Option<Figure>,
        origin: Pos2,
        wrap: f32,
    ) -> Beneath {
        let Showing { block, kind, mode, active, .. } = *line;
        let (pad, border) = (l.style.padding, l.style.border_width);
        let width = (wrap - pad.left - pad.right - border.left - border.right).max(MIN_TEXT_WIDTH);
        let found = if mode == Mode::Source || matches!(kind, Kind::Row(_)) {
            Vec::new()
        } else {
            crate::embeds::of_line(&block.text, &l.links)
        };
        let only_embeds = !found.is_empty() && crate::embeds::only_embeds(&block.text, &l.links);
        let in_place = matches!(kind, Kind::Diagram(_)) || (mode != Mode::Source && !active && only_embeds);
        let mut shown: Vec<_> = figure.map(|figure| figure.shown(width)).into_iter().collect();
        for (_, target) in &found {
            shown.extend(self.embeds.show_in(ui, look, note.s, target, width, note.view.path));
        }
        // A formula previewed under the text is part of it (see `Layout::preview`).
        let text = l.galley.size().y + l.preview.as_ref().map_or(0.0, |p| p.height);
        if shown.is_empty() {
            return Beneath { placed: Vec::new(), hide_text: false, text, below: 0.0 };
        }
        let mut y = if in_place { origin.y } else { origin.y + text + EMBED_TOP };
        let mut placed = Vec::with_capacity(shown.len());
        for embed in shown {
            let size = embed.size();
            placed.push((Rect::from_min_size(pos2(origin.x, y), size), embed));
            y += size.y + EMBED_GAP;
        }
        let text = if in_place { 0.0 } else { text };
        Beneath { placed, hide_text: in_place, text, below: y - origin.y - text - EMBED_GAP }
    }
}
