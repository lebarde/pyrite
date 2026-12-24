//! The panes in the central area: the tree of splits (`engine::panes`), each pane with its tab
//! bar (unless the title bar has it) and the tab it shows: the focused one in the editor, the
//! others painted read-only; an empty tab offers what to do.

use egui::{Align2, Sense, Stroke, vec2};
use pyrite_engine::Session;
use pyrite_engine::style::Node;
use pyrite_i18n::tr;

use crate::editor::Action;
use crate::look::color;
use crate::tabs::TabAsk;
use crate::{App, editor, graph, look, shell, tabs, titlebar};

/// What the panes asked for while they were drawn.
#[derive(Default)]
pub(crate) struct PaneAsks {
    pub(crate) tab: Option<TabAsk>,
    pub(crate) graph: Option<graph::GraphAsk>,
    pub(crate) empty: Option<&'static str>,
    /// A pane without the focus was clicked: the tab it shows.
    pub(crate) focus: Option<u64>,
    /// The line between two panes was dragged: the split (its path) and its new sizes.
    pub(crate) resize: Option<(Vec<usize>, Vec<f64>)>,
}
/// What an empty tab offers: each action's label, its command's shortcut named as everywhere
/// else (Ctrl+N, or ⌘N on macOS; none for a `finger`, which has no keyboard), its command. As
/// Obsidian 1.15.1: a new note, Go to file and Close; on a touch screen (#35, M36), a new note,
/// base or canvas and Go to file (a tab closes from the tab list).
pub(crate) fn empty_tab_actions(s: &Session, finger: bool) -> Vec<(&'static str, String, &'static str)> {
    let actions: &[(&str, &str)] = if finger {
        &[
            ("Create new note", "file.new"),
            ("New Base", "bases.new"),
            ("New Canvas", "canvas.new"),
            ("Go to file", "nav.quickSwitcher"),
            ("Open terminal", "terminal.openHere"),
        ]
    } else {
        &[
            ("Create new note", "file.new"),
            ("Go to file", "nav.quickSwitcher"),
            ("Open terminal", "terminal.openHere"),
            ("Close", "workspace.closeTab"),
        ]
    };
    // Not what this build can't do (a terminal on the web).
    actions
        .iter()
        .filter(|(_, id)| s.registry().get(id).is_some_and(|spec| s.why_off(spec).is_none()))
        .map(|&(label, id)| {
            let key = if finger { "" } else { s.registry().get(id).map(|c| s.shortcut(c)).unwrap_or_default() };
            (label, if key.is_empty() { String::new() } else { crate::bars::key_label(key) }, id)
        })
        .collect()
}

impl App {
    /// An empty tab (a new tab, nothing opened in it yet) in a vault: it shows what to do
    /// instead of an editor.
    pub(crate) fn shows_empty_tab(&self) -> bool {
        self.session.vault_root.is_some() && self.session.tab_is_empty()
    }

    /// What an empty tab offers; the command asked for, if any.
    pub(crate) fn empty_tab(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let hint = self.look.style(&[editor::EDITOR, Node::with("span", &["hint"])]);
        let r = ui.available_rect_before_wrap();
        let w = 300.0f32.min(r.width());
        let col = egui::Rect::from_min_size(
            egui::pos2(r.center().x - w / 2.0, r.top() + r.height() * 0.25),
            vec2(w, r.height() * 0.6),
        );
        let mut asked = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(col), |ui| {
            ui.add_space(hint.margin.top);
            ui.label(egui::RichText::new(tr("No file is open")).font(self.look.font(&hint)).color(color(hint.color)));
            ui.add_space(hint.margin.bottom);
            for (label, key, id) in empty_tab_actions(&self.session, self.look.finger) {
                if shell::row(ui, &mut self.look, editor::EDITOR, &["action"], 0.0, tr(label), &key, None).clicked() {
                    asked = Some(id);
                }
            }
        });
        asked
    }

    /// The active tab's content: its graph, its empty page, or its note in the editor.
    pub(crate) fn active_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
    ) -> (Option<graph::GraphAsk>, Option<&'static str>) {
        self.note_room = Some(ui.available_rect_before_wrap());
        if self.session.tab.terminal.is_some() {
            let id = self.session.tab.id;
            self.terminal_pane(ui, id, true);
            return (None, None);
        }
        if self.session.tab.graph_view.is_some() {
            return (self.graph.show(ui, &mut self.look, &self.session), None);
        }
        if self.session.tab.base.is_some() {
            self.base_view.compact = self.compact;
            for ask in self.base_view.show(ui, &mut self.look, &self.session) {
                self.base_ask(ask);
            }
            return (None, None);
        }
        if self.session.tab.media.is_some() {
            for crate::media::MediaAsk::Run(id, params) in self.media_view.show(ui, &mut self.look, &self.session) {
                self.run(id, params);
            }
            return (None, None);
        }
        if self.session.tab.canvas.is_some() {
            self.board.column = self.compact;
            if let Some(ask) = self.board.show(ui, &mut self.look, &self.session) {
                self.canvas_ask(ctx, ask);
            }
            return (None, None);
        }
        // A note, or an empty tab, is where a finger may swipe (a canvas or a graph pans). Not
        // under a menu or a sheet open over it: a finger on that swipes the menu, not the note.
        let under_a_menu = egui::Popup::is_any_open(ctx);
        if !under_a_menu {
            self.swipe.rooms.push(ui.max_rect());
        }
        if self.shows_empty_tab() {
            return (None, self.empty_tab(ui));
        }
        let room = ui.max_rect();
        if self.own_view(ui) {
            return (None, None);
        }
        if let Some(action) = self.editor.show(ui, &mut self.look, &self.session) {
            self.act(ctx, action);
        }
        if self.editor.at_top && self.note_alone(ctx) {
            self.swipe.pull_room = Some(room);
        }
        (None, None)
    }

    /// The view of its own a module gives the open note (a board), in the place of its text; Source
    /// mode shows the text. Whether there is one.
    fn own_view(&mut self, ui: &mut egui::Ui) -> bool {
        use pyrite_engine::extend::Widget;
        let s = &self.session;
        if s.appearance.mode == pyrite_engine::render::Mode::Source || s.note_view().is_none() {
            return false;
        }
        let Some(note) = s.open_note() else { return false };
        // The note's text is written again only when it changed.
        let text = self.own_text.get(&s.tab.doc);
        let subject = pyrite_engine::plugins::Subject::Note { text };
        let Some(widget) = self.editor.drawings.tree(ui.ctx(), s, subject, Some(note)) else { return false };
        let style = self.look.style(&[editor::EDITOR]);
        let (drawings, look) = (&mut self.editor.drawings, &mut self.look);
        let frame = egui::Frame::NONE.fill(look::tint(style.background, &style));
        let asked = frame.show(ui, |ui| match &*widget {
            Widget::Board { lanes, moves } => {
                ui.add_space(12.0);
                drawings.board(ui, look, s, editor::EDITOR, lanes, moves)
            }
            _ => {
                let area = egui::ScrollArea::vertical().id_salt(("own-view", s.tab_id())).auto_shrink([false, false]);
                crate::kinetic::show(ui, area, |ui| drawings.show(ui, look, s, editor::EDITOR, &widget)).inner
            }
        });
        if let Some((act, new_tab)) = asked.inner {
            self.widget_ask(act, new_tab);
        }
        true
    }

    /// A part of the pane tree in `ui`'s room: a pane, or panes side by side (or one over the
    /// other) with a line between them. `top`: it touches the top of the panes' room.
    pub(crate) fn pane_node(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layout: &pyrite_engine::panes::Layout,
        node: &pyrite_engine::panes::PaneNode,
        path: &[usize],
        top: bool,
        asks: &mut PaneAsks,
    ) {
        use pyrite_engine::panes::PaneNode;
        match node {
            PaneNode::Pane(pane) => {
                let rect = ui.available_rect_before_wrap();
                // Along the top, with room enough in the title bar: its tabs go there. On a
                // narrow window, no pane has a tab bar: the title bar's button lists the tabs.
                let merged = self.compact
                    || top
                        && self
                            .title_room
                            .is_some_and(|(lo, hi)| rect.right().min(hi) - rect.left().max(lo) >= titlebar::MIN_STRIP);
                if merged && !self.compact {
                    self.top_strips.push((pane.id, rect.left(), rect.right()));
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("pane", pane.id)), |ui| {
                    self.pane(ui, ctx, layout, pane, merged, asks);
                });
            }
            PaneNode::Split { vertical, children, .. } => {
                let r = ui.available_rect_before_wrap();
                let shares = node.shares();
                let line = self.look.style(&[tabs::TABBAR]);
                let stroke = Stroke::new(1.0, look::tint(line.border_color.bottom, &line));
                let span = if *vertical { r.width() } else { r.height() }.max(1.0);
                let mut at = 0.0f32;
                for (i, child) in children.iter().enumerate() {
                    let share = shares.get(i).copied().unwrap_or(0.0);
                    let (a, b) = (at, at + share);
                    at = b;
                    let part = if *vertical {
                        let (x0, x1) = (r.left() + r.width() * a, r.left() + r.width() * b);
                        egui::Rect::from_x_y_ranges((x0 + 1.0)..=(x1 - 1.0), r.y_range())
                    } else {
                        let (y0, y1) = (r.top() + r.height() * a, r.top() + r.height() * b);
                        egui::Rect::from_x_y_ranges(r.x_range(), (y0 + 1.0)..=(y1 - 1.0))
                    };
                    if i > 0 {
                        let edge = if *vertical {
                            [egui::pos2(part.left() - 1.0, part.top()), egui::pos2(part.left() - 1.0, part.bottom())]
                        } else {
                            [egui::pos2(part.left(), part.top() - 1.0), egui::pos2(part.right(), part.top() - 1.0)]
                        };
                        ui.painter().line_segment(edge, stroke);
                        // Dragging the line between two panes moves it.
                        let grip = egui::Rect::from_two_pos(edge[0], edge[1]).expand2(if *vertical {
                            egui::vec2(look::GRAB, 0.0)
                        } else {
                            egui::vec2(0.0, look::GRAB)
                        });
                        let resp = ui.interact(grip, ui.id().with(("grip", path, i)), Sense::drag());
                        if resp.hovered() || resp.dragged() {
                            ui.ctx().set_cursor_icon(if *vertical {
                                egui::CursorIcon::ResizeColumn
                            } else {
                                egui::CursorIcon::ResizeRow
                            });
                        }
                        let delta = if *vertical { resp.drag_delta().x } else { resp.drag_delta().y } / span;
                        if delta != 0.0 {
                            let mut sizes: Vec<f64> = shares.iter().map(|x| f64::from(*x)).collect();
                            let min = f64::from(pyrite_engine::panes::MIN_SHARE) / 1000.0;
                            if let (Some(&before), Some(&after)) = (sizes.get(i - 1), sizes.get(i)) {
                                let d = f64::from(delta).clamp(min - before, after - min);
                                if let Some(x) = sizes.get_mut(i - 1) {
                                    *x = before + d;
                                }
                                if let Some(x) = sizes.get_mut(i) {
                                    *x = after - d;
                                }
                                asks.resize = Some((path.to_vec(), sizes));
                            }
                        }
                    }
                    let mut inner = path.to_vec();
                    inner.push(i);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(part).id_salt(("part", i)), |ui| {
                        // Side by side, every part touches the top; one over the other, the first.
                        self.pane_node(ui, ctx, layout, child, &inner, top && (*vertical || i == 0), asks);
                    });
                }
            }
        }
    }

    /// One pane: its tab bar (unless the title bar has it: `merged`), then the tab it shows (the focused pane's in the editor, the
    /// others painted from their parked tab; a click there gives the pane the focus).
    pub(crate) fn pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layout: &pyrite_engine::panes::Layout,
        pane: &pyrite_engine::panes::Pane,
        merged: bool,
        asks: &mut PaneAsks,
    ) {
        if !merged && let (Some(a), _) = tabs::bar(ui, &mut self.look, &self.session, pane, &mut self.drops) {
            asks.tab = Some(a);
        }
        let room = ui.available_rect_before_wrap();
        self.drops.bodies.push((pane.id, room));
        if !pane.stacked {
            self.pane_body(ui, ctx, layout, pane, asks);
            return;
        }
        // A stack: a strip for each tab, up to the one it shows on the left, the rest on the
        // right, and what it shows between them.
        let n = pane.tabs.len().max(1) as f32;
        let width = tabs::bar_height(&mut self.look).min(room.width() * 0.5 / n).max(1.0);
        let at = pane.tabs.iter().position(|t| *t == pane.shown).unwrap_or(0);
        let (left, right) = pane.tabs.split_at((at + 1).min(pane.tabs.len()));
        let mut x = room.left();
        for tab in left {
            let r = egui::Rect::from_x_y_ranges(x..=(x + width), room.y_range());
            x += width;
            let shown = *tab == pane.shown;
            asks.tab = tabs::strip(ui, &mut self.look, &self.session, r, *tab, shown, &mut self.drops).or(asks.tab);
        }
        let mut end = room.right();
        for tab in right.iter().rev() {
            let r = egui::Rect::from_x_y_ranges((end - width)..=end, room.y_range());
            end -= width;
            asks.tab = tabs::strip(ui, &mut self.look, &self.session, r, *tab, false, &mut self.drops).or(asks.tab);
        }
        let body = egui::Rect::from_x_y_ranges(x..=end, room.y_range());
        ui.scope_builder(egui::UiBuilder::new().max_rect(body).id_salt("stack-body"), |ui| {
            self.pane_body(ui, ctx, layout, pane, asks);
        });
    }

    /// What a pane shows: the focused pane's tab in the editor, the others painted from their
    /// parked tab (a click there gives the pane the focus).
    fn pane_body(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layout: &pyrite_engine::panes::Layout,
        pane: &pyrite_engine::panes::Pane,
        asks: &mut PaneAsks,
    ) {
        // The active tab's pane (the focused pane of another window shows a tab of its own).
        if pane.id == layout.focus && pane.shown == self.session.tab_id() {
            self.remote_banner(ui, pane.id);
            self.pane_formatbar(ui, pane.id);
            let (g, e) = self.active_pane(ui, ctx);
            if g.is_some() {
                asks.graph = g;
            }
            asks.empty = asks.empty.or(e);
        } else if self.other_pane(ui, pane.id, pane.shown) {
            asks.focus = Some(pane.shown);
        }
    }

    /// The formatting bar, in the focused pane's frame (the eye finds it by the note): above
    /// the note, or under it (Settings › Editor › Formatting bar; always on a narrow window,
    /// as a phone's toolbar, shown only over the keyboard), over a note being edited only (not in
    /// Reading view, where none of its buttons can act).
    pub(crate) fn pane_formatbar(&mut self, ui: &mut egui::Ui, pane: u64) {
        // A terminal on a touch screen: the keys its keyboard lacks, in the toolbar's place.
        if self.session.tab.terminal.is_some() {
            if self.look.finger {
                let style = self.look.style(&[Node::with("formatbar", &["bottom"])]);
                let r = egui::Panel::bottom(egui::Id::new(("terminal-keys", pane)))
                    .show_separator_line(false)
                    .frame(look::frame(&style))
                    .show(ui, |ui| self.terminal_keybar(ui));
                look::paint_borders(&ui.ctx().layer_painter(r.response.layer_id), r.response.rect, &style);
            }
            return;
        }
        let a = &self.session.appearance;
        let note = self.session.tab.graph_view.is_none()
            && self.session.tab.canvas.is_none()
            && self.session.tab.base.is_none()
            && self.session.tab.media.is_none()
            // A note a module shows its own way (a board) has no text to format.
            && self.session.note_view().is_none();
        let reading = a.mode == pyrite_engine::render::Mode::Reading;
        if !a.format_bar || !note || reading || self.shows_empty_tab() {
            return;
        }
        // A phone's toolbar is for typing: it shows only while the keyboard is up for the note,
        // right above it (Obsidian's; the window shrinks above the keyboard, so it sits there).
        if self.compact && self.look.finger && !self.editor.keyboard_asked() {
            return;
        }
        // On a narrow window, the phone's toolbar: under the note, over the keyboard.
        let bottom = a.format_bar_bottom || self.compact;
        let style = self.look.style(&[Node::with("formatbar", if bottom { &["bottom"] } else { &["top"] })]);
        if style.hidden {
            return;
        }
        let id = egui::Id::new(("formatbar", pane));
        let panel = if bottom { egui::Panel::bottom(id) } else { egui::Panel::top(id) };
        let r = panel
            .show_separator_line(false)
            .frame(look::frame(&style))
            .show(ui, |ui| crate::mirror::from_right(ui, crate::mirror::window(), |ui| self.formatbar(ui)));
        look::paint_borders(&ui.ctx().layer_painter(r.response.layer_id), r.response.rect, &style);
    }

    /// A pane without the focus: tab `id`'s note, read only (a graph, a canvas or an empty
    /// tab is named). Whether it was clicked.
    pub(crate) fn other_pane(&mut self, ui: &mut egui::Ui, pane: u64, id: u64) -> bool {
        let Some((doc, sel, other)) = self.session.parked_view(id) else { return false };
        if other == Some("terminal") {
            return self.terminal_pane(ui, id, false);
        }
        if let Some(kind) = other {
            let r = ui.available_rect_before_wrap();
            let resp = ui.allocate_rect(r, Sense::click());
            let hint = self.look.style(&[editor::EDITOR, Node::with("span", &["hint"])]);
            let text = match kind {
                "graph" => tr("Graph view — click to show it here"),
                "canvas" => tr("Canvas — click to show it here"),
                "base" => tr("Base — click to show it here"),
                _ => tr("New tab — click to use it"),
            };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, self.look.font(&hint), color(hint.color));
            return resp.clicked();
        }
        self.swipe.rooms.push(ui.max_rect());
        let path = self.session.parked_path(id);
        let view = editor::View {
            doc,
            sel,
            others: &[],
            tab: id,
            active: false,
            title: None,
            path,
            preview: false,
            links: false,
        };
        let ed = self.pane_editors.entry(pane).or_default();
        matches!(ed.show_view(ui, &mut self.look, &self.session, view), Some(Action::Focus))
    }
}
