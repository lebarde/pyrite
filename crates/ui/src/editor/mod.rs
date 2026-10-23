//! The note editor: each block laid out from its render runs and the CSS theme, the caret and
//! the selection painted over it, and the geometry the keyboard and the mouse need (visual
//! rows, click to position). It holds no document logic: every change it asks for is a
//! command (`select.set`, `text.insert`…), run by the app.
//!
//! What is shown is not always the source (Live Preview hides `**`, `[[…|`, `## `…): each line
//! keeps a map from shown characters to source bytes, so positions go both ways.

mod heights;
mod hit;
mod layout;
mod paint;
mod structure;

pub use paint::markdown_job;

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::text::cursor::CCursor;
use egui::{Pos2, Rect, Sense, Stroke, pos2, vec2};
use pyrite_engine::model::{Document, Pos};
use pyrite_engine::render::{Mode, table};
use pyrite_engine::style::Node;
use pyrite_engine::{Selection, Session};

use crate::look::{Look, color, paint_box, tint};
use heights::Heights;
use hit::{Target, hit_lines, icon_rect, target_at};
use layout::{Cached, Columns, Kind, Line, Measured};
use paint::{paint_checkbox, paint_embed, paint_math, paint_selection};
use structure::Structure;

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
    /// What each line of the note is ([`Structure`]), kept while the note doesn't change.
    structure: Option<Structure>,
    /// Where each line sits ([`Heights`]).
    heights: Heights,
    /// The height of a plain one-row line, learnt from those laid out: the guess for the
    /// others.
    typical_row: f32,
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

pub const EDITOR: Node<'static> = Node::new("editor");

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

    /// Paint the document (only the visible lines); returns what the mouse asks for, if any.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Action> {
        // The title on top: the note's file name, without `.md` (Settings › Show inline title).
        let title = s.tab.path.as_deref().filter(|_| s.appearance.inline_title).and_then(|p| p.file_stem()?.to_str());
        let view = View { doc: &s.tab.doc, sel: s.tab.sel, tab: s.tab_id(), active: true, title };
        self.show_view(ui, look, s, view)
    }

    /// Paint a document: the active tab's (`view.active`: caret, editing) or another pane's
    /// (no caret; a click asks to focus it).
    ///
    /// Only the lines in view are laid out and painted, with those around the caret (the
    /// keyboard moves through them): the note's [`Structure`] says what each line is, the
    /// [`Heights`] where it sits. A frame costs the same on a page and on 200,000 lines.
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
        // The note's structure, made again only when the note (or the view mode) changed.
        let (st, rebuilt) = match self.structure.take() {
            Some(st) if st.current(doc, mode) => (st, false),
            // Typing in a plain line keeps the structure; anything else makes it again.
            Some(mut st) => {
                if !st.follow(doc, mode) {
                    st = Structure::new(doc, mode);
                }
                (st, true)
            }
            None => (Structure::new(doc, mode), true),
        };

        // Each tab keeps its own scroll position.
        let scroll = egui::ScrollArea::vertical().id_salt(view.tab).auto_shrink([false, false]).show_viewport(
            ui,
            |ui, viewport| {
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
                let first_top = y;

                // Every line's height: measured, or guessed from its length until it is laid out.
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (mode as u8, wrap.to_bits(), look.theme.version(), look.fonts_ready).hash(&mut h);
                    h.finish()
                };
                // Before any plain line was measured: the editor's font and line height, and a little room.
                let row_h = if self.typical_row > 4.0 {
                    self.typical_row
                } else {
                    editor_style.font_size.max(4.0) * editor_style.line_height.max(1.2) + 4.0
                };
                let char_w = editor_style.font_size.max(4.0) * 0.5;
                let guess = |k: usize| {
                    let Some(e) = st.entries.get(k) else { return 0.0 };
                    if st.line(doc, *e, sel, live).hidden {
                        return 0.0;
                    }
                    let chars = doc.block(e.block).map_or(0, |b| b.text.chars().count()) as f32;
                    row_h * (chars * char_w / wrap).ceil().max(1.0)
                };
                self.heights.sync(rebuilt, || st.ids().collect(), key, guess);
                // Reading view: the rule above the footnotes gathered at the end.
                let rule_style = st.rule_at.map(|_| look.style(&[EDITOR, Node::with("hr", &["footnotes"])]));
                let rule_room = rule_style.as_ref().map_or(0.0, |st| {
                    st.margin.top
                        + st.border_width.top
                        + st.padding.top
                        + st.padding.bottom
                        + st.border_width.bottom
                        + st.margin.bottom
                });
                self.heights.add_up(st.rule_at.map(|k| (k, rule_room)));

                // The lines to place: those in view, a view's height around it (scrolling shows
                // them next), and the same around the caret (the keyboard moves through them).
                let n = st.entries.len();
                let over = viewport.height().max(200.0);
                let (shown_top, shown_bottom) = (top + viewport.min.y - first_top, top + viewport.max.y - first_top);
                let around = |a: f32, b: f32| self.heights.at(a)..(self.heights.at(b) + 1).min(n);
                let mut runs = vec![around(shown_top - over, shown_bottom + over)];
                if let Some(k) = st.entry_of(sel.focus.block).filter(|_| live) {
                    let at = self.heights.top(k);
                    runs.push(around(at - over, at + over));
                }
                runs.sort_by_key(|r| r.start);
                let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
                for r in runs {
                    match merged.last_mut() {
                        Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                        _ => merged.push(r),
                    }
                }

                let mut lines = Vec::new();
                let mut grids: HashMap<usize, Option<Columns>> = HashMap::new();
                let mut rule = None;
                for (run, range) in merged.into_iter().enumerate() {
                    y = first_top + self.heights.top(range.start);
                    if st.rule_at == Some(range.start) {
                        y -= rule_room;
                    }
                    for k in range {
                        let Some(&entry) = st.entries.get(k) else { continue };
                        let i = entry.block;
                        if let (Some(r), Some(rs)) = (st.rule_at.filter(|r| *r == k), rule_style.as_ref()) {
                            let _ = r;
                            y += rs.margin.top;
                            let h = rs.border_width.top + rs.padding.top + rs.padding.bottom + rs.border_width.bottom;
                            let r = Rect::from_min_size(pos2(left, y), vec2(wrap, h.max(1.0)));
                            y = r.bottom() + rs.margin.bottom;
                            rule = Some((r, rs.clone()));
                        }
                        let Some(block) = doc.blocks.get(i) else { continue };
                        let info = st.line(doc, entry, sel, live);
                        if info.hidden {
                            self.heights.measured(k, 0.0);
                            continue;
                        }
                        let line_top = y;
                        let diagram = info.diagram.and_then(|f| st.diagram_source(f, doc)).map(|src| {
                            let fs = crate::mermaid::frame_style(look, true);
                            let w = wrap
                                - fs.padding.left
                                - fs.padding.right
                                - fs.border_width.left
                                - fs.border_width.right;
                            let w = w.max(40.0);
                            (self.diagrams.get(ui, look, &src, w), w)
                        });
                        let mut kind = info.kind;
                        if let Some((d, _)) = &diagram {
                            kind = Kind::Diagram(d.is_error());
                        }
                        // A rendered table gets its column grid (measured over all its rows).
                        let cols = match info.table {
                            Some(t) if mode != Mode::Source && !info.active => grids
                                .entry(t)
                                .or_insert_with(|| st.table(t).map(|tb| self.columns(ui, look, doc, tb, mode)))
                                .as_ref(),
                            _ => None,
                        };
                        // A rendered table shows no delimiter row.
                        if cols.is_some() && kind == Kind::Row(table::Role::Delimiter) {
                            self.heights.measured(k, 0.0);
                            continue;
                        }
                        let active = info.active;
                        let tex = info.math.map_or("", |m| st.tex(m));
                        let l = self.layout(ui, look, block, kind, tex, mode, active, wrap, cols, st.notes.as_ref());
                        let st_line = &l.style;
                        // A line the theme hides (`display: none`) still shows while it holds the
                        // caret or the selection: what is being edited never disappears.
                        if st_line.hidden && !(active || (i >= sel_a.block && i <= sel_b.block)) {
                            self.heights.measured(k, 0.0);
                            continue;
                        }
                        let (pad, border) = (st_line.padding, st_line.border_width);
                        y += st_line.margin.top;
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
                        y = frame.bottom() + st_line.margin.bottom;
                        // Plain one-row lines teach the guess for the lines not laid out yet.
                        if kind == Kind::Line && placed.is_empty() && l.galley.rows.len() == 1 && !self.heights.known(k)
                        {
                            let h = y - line_top;
                            self.typical_row =
                                if self.typical_row > 4.0 { self.typical_row * 0.9 + h * 0.1 } else { h };
                        }
                        self.heights.measured(k, y - line_top);
                        let hide_text = hide_text && !placed.is_empty();
                        lines.push(Line {
                            block: i,
                            seq: k,
                            run,
                            layout: l,
                            origin,
                            frame,
                            rendered,
                            embeds: placed,
                            hide_text,
                        });
                    }
                }
                // The measures change the heights: the note's end moves with them.
                self.heights.add_up(st.rule_at.map(|k| (k, rule_room)));
                let y = first_top + self.heights.total();
                self.cache.retain(|_, c| c.used);
                self.measured.retain(|_, m| m.used);
                let content = Rect::from_min_max(
                    pos2(ui.max_rect().left(), top),
                    pos2(ui.max_rect().right(), y + pad.bottom + room),
                );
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
                    let painter = if self.dim && (line.block < sel_a.block || line.block > sel_b.block) {
                        &faded
                    } else {
                        painter
                    };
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
                let caret_line = if mode == Mode::Reading || !live {
                    None
                } else {
                    lines.iter().find(|l| l.block == sel.focus.block)
                };
                if let Some(line) = caret_line {
                    let text = doc.block(line.block).map_or("", |b| b.text.as_str());
                    let r = line.caret_rect(text, sel.focus.off);
                    let ls = &line.layout.style;
                    painter
                        .line_segment([r.left_top(), r.left_bottom()], Stroke::new(caret_width, tint(ls.caret(), ls)));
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
                    let target = target_at(&lines, doc, p, mods.command, mode, st.notes.as_ref());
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
                    let target = if resp.clicked() {
                        target_at(&lines, doc, p, mods.command, mode, st.notes.as_ref())
                    } else {
                        None
                    };
                    asked = match target {
                        Some(Target::Box(block)) => Some(Action::ToggleTask(block)),
                        Some(Target::Fold(block)) => {
                            Some(Action::Run("format.toggleCalloutFold", serde_json::json!({"block": block})))
                        }
                        Some(Target::Jump(to)) => {
                            // The line jumped to may be out of view, not laid out: its place is known.
                            let at = match lines.iter().find(|l| l.block == to) {
                                Some(l) => Some(l.frame),
                                None => st.entry_of(to).map(|k| {
                                    let y = first_top + self.heights.top(k);
                                    Rect::from_min_size(
                                        pos2(left, y),
                                        vec2(wrap, self.heights.h.get(k).copied().unwrap_or(20.0)),
                                    )
                                }),
                            };
                            if let Some(r) = at {
                                ui.scroll_to_rect(r.expand(24.0), Some(egui::Align::Center));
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
            },
        );
        self.structure = Some(st);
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
                    // The next line placed, if it follows this one (lines are placed in runs).
                    let other = if down {
                        self.lines.get(li.saturating_add(1))
                    } else {
                        li.checked_sub(1).and_then(|j| self.lines.get(j))
                    }
                    .filter(|o| o.run == line.run);
                    let Some(o) = other else {
                        return Some(if down { doc.end() } else { doc.start() });
                    };
                    let r = if down { o.galley().rows.first() } else { o.galley().rows.last() };
                    r.map_or(o.rect().center().y, |r| row_y(o, r))
                }
            };
        }
        // Past the first or the last line of the note (the lines placed may be only some).
        let first = self.lines.first()?;
        let last = self.lines.last()?;
        let shown = self.structure.as_ref().map_or(0, |st| st.entries.len());
        let ends = (0..first.seq).all(|k| self.heights.h.get(k).is_some_and(|h| *h == 0.0));
        if y < first.rect().top() && ends {
            return Some(doc.start());
        }
        let ends = (last.seq + 1..shown).all(|k| self.heights.h.get(k).is_some_and(|h| *h == 0.0));
        if y > last.rect().bottom() && ends {
            return Some(doc.end());
        }
        hit_lines(&self.lines, doc, pos2(x, y))
    }
}
