//! The graph view: the engine's graph (`Session::graph_query`, `graph_view::build`) drawn
//! live, its force simulation advanced one tick per frame so the dots unfold and settle.
//! Thin: the filters are `graph.openGlobal` / `graph.openLocal` parameters, a click asks for
//! `file.open` or `link.followLink`; the picture's colours and sizes come from the theme's
//! `graph`, `node` and `link` nodes.
//!
//! The mouse: drag a dot to move it (its neighbours follow), drag the background to pan,
//! scroll to zoom around the pointer, hover a dot to light up its links, click to open it
//! (Mod+click: in a new tab), double-click the background to fit everything in view again.

use std::sync::Arc;

use egui::{Align2, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::graph_view::{self, GraphData, GraphLook, GraphQuery, Layout, NodeKind};
use pyrite_engine::style::{ComputedStyle, Node, State};
use serde_json::{Value, json};

use crate::look::{Look, color, paint_box, tint};

pub const GRAPH: Node<'static> = Node::new("graph");

/// What the graph view asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphAsk {
    /// Open a note (its vault path), in a new tab if asked.
    Open(String, bool),
    /// Follow a link to a missing note (it creates it).
    Follow(String),
    /// Run a command (the filters).
    Run(&'static str, Value),
}

/// Closest and farthest zoom.
const ZOOM: (f32, f32) = (0.02, 8.0);
/// Below this zoom labels are hidden; they fade in over the next [`LABEL_FADE`]. Dots with
/// more links show theirs sooner (the zoom counts times their growth).
const LABEL_ZOOM: f32 = 1.1;
const LABEL_FADE: f32 = 0.4;
/// Pixels around a dot that still count as pointing at it.
const HIT_SLOP: f32 = 4.0;
/// How dim the dots and lines away from the hovered one get, 0 to 1.
const DIM: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Node(usize),
    Pan,
}

/// The graph view's state between frames.
pub struct GraphPane {
    /// What `data` was built from: the link index's version, and the query.
    key: Option<(u64, GraphQuery)>,
    data: GraphData,
    layout: Layout,
    /// The graph point at the centre of the view, and pixels per graph unit.
    center: Vec2,
    zoom: f32,
    /// The view follows the layout (fits it) until the user pans or zooms.
    follow: bool,
    hover: Option<usize>,
    drag: Option<Drag>,
    /// How lit the hovered dot's neighbourhood is (eased in and out).
    focus: f32,
    /// The last dot hovered, kept while `focus` fades out.
    focused: Option<usize>,
    /// The search field's text.
    search: String,
    /// Where the graph was last drawn.
    rect: Rect,
}

impl Default for GraphPane {
    fn default() -> Self {
        GraphPane {
            key: None,
            data: GraphData::default(),
            layout: Layout::default(),
            center: Vec2::ZERO,
            zoom: 1.0,
            follow: true,
            hover: None,
            drag: None,
            focus: 0.0,
            focused: None,
            search: String::new(),
            rect: Rect::NOTHING,
        }
    }
}

/// The styles of the picture, read once per frame.
struct Styles {
    graph: Arc<ComputedStyle>,
    link: Arc<ComputedStyle>,
    link_active: Arc<ComputedStyle>,
    /// `node` with no class, `.unresolved`, `.tag`, `.is-active`, `.group-1` … `.group-6`.
    nodes: Vec<Arc<ComputedStyle>>,
    hover: Arc<ComputedStyle>,
}

impl Styles {
    fn read(look: &mut Look) -> Self {
        let classes: [&[&str]; 10] = [
            &[],
            &["unresolved"],
            &["tag"],
            &["is-active"],
            &["group-1"],
            &["group-2"],
            &["group-3"],
            &["group-4"],
            &["group-5"],
            &["group-6"],
        ];
        Styles {
            graph: look.style(&[GRAPH]),
            link: look.style(&[GRAPH, Node::new("link")]),
            link_active: look.style(&[GRAPH, Node::with("link", &["is-active"])]),
            nodes: classes.iter().map(|c| look.style(&[GRAPH, Node::with("node", c)])).collect(),
            hover: look.style(&[GRAPH, Node::new("node").state(State::HOVER)]),
        }
    }

    fn node(&self, n: &graph_view::GraphNode, current: bool) -> Option<&Arc<ComputedStyle>> {
        let i = if current {
            3
        } else {
            match n.kind {
                NodeKind::Unresolved => 1,
                NodeKind::Tag => 2,
                NodeKind::Note if n.group > 0 => 3usize.saturating_add(usize::from(n.group)),
                NodeKind::Note => 0,
            }
        };
        self.nodes.get(i).or(self.nodes.first())
    }
}

impl GraphPane {
    /// The graph's dots and lines (tests, the status line).
    pub fn data(&self) -> &GraphData {
        &self.data
    }

    /// Where a dot (by id) was last drawn on screen.
    pub fn screen_pos(&self, id: &str) -> Option<Pos2> {
        let i = self.data.index_of(id)?;
        Some(self.to_screen(self.rect, *self.layout.x.get(i)?, *self.layout.y.get(i)?))
    }

    /// Whether the simulation is still moving.
    pub fn moving(&self) -> bool {
        !self.layout.settled()
    }

    /// Rebuild the graph when the vault's links or the filters changed; the dots already shown
    /// stay where they are.
    fn sync(&mut self, s: &Session) {
        let Some(q) = s.graph_query() else { return };
        let key = (s.graph.version(), q);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let data = graph_view::build(&s.graph, &key.1);
        let local_moved = self.key.as_ref().is_some_and(|(_, old)| old.center != key.1.center);
        self.layout = if self.key.is_none() || self.data.nodes.is_empty() {
            Layout::new(data.nodes.len())
        } else {
            Layout::carry(&self.layout, &self.data, &data)
        };
        if local_moved {
            // A local graph around another note: frame it again.
            self.follow = true;
        }
        self.search.clone_from(&key.1.search);
        self.data = data;
        self.key = Some(key);
        self.hover = None;
        self.focused = None;
        self.drag = None;
    }

    /// Start the simulation over from the spiral: the graph unfolds again.
    pub fn replay(&mut self) {
        self.layout = Layout::new(self.data.nodes.len());
        self.follow = true;
    }

    fn to_screen(&self, r: Rect, x: f32, y: f32) -> Pos2 {
        r.center() + (vec2(x, y) - self.center) * self.zoom
    }

    fn to_graph(&self, r: Rect, p: Pos2) -> Vec2 {
        (p - r.center()) / self.zoom + self.center
    }

    /// Ease the view toward the whole layout (while it unfolds, until the user takes over).
    fn fit(&mut self, r: Rect, snap: bool) {
        let Some((x0, y0, x1, y1)) = self.layout.bounds() else { return };
        let margin = 60.0;
        let w = (x1 - x0).max(1.0) + 2.0 * margin;
        let h = (y1 - y0).max(1.0) + 2.0 * margin;
        let zoom = (r.width() / w).min(r.height() / h).clamp(ZOOM.0, 2.0);
        let center = vec2((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let t = if snap { 1.0 } else { 0.12 };
        self.zoom += (zoom - self.zoom) * t;
        self.center += (center - self.center) * t;
    }

    /// The dot under `p`, if any.
    fn hit(&self, r: Rect, base: &[f32], p: Pos2) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in self.data.nodes.iter().enumerate() {
            let (Some(x), Some(y)) = (self.layout.x.get(i), self.layout.y.get(i)) else { continue };
            let at = self.to_screen(r, *x, *y);
            let radius = self.dot_radius(base.get(i).copied().unwrap_or(4.0), n.degree) + HIT_SLOP;
            let d = at.distance(p);
            if d <= radius && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    /// A dot's radius on screen: the theme's, grown by its links, scaled gently with the zoom.
    fn dot_radius(&self, base: f32, degree: u32) -> f32 {
        (GraphLook::radius(base, degree) * self.zoom.sqrt().clamp(0.4, 3.0)).max(1.5)
    }

    /// Draw the graph in `ui`'s remaining space; what the user asked for, if anything.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
        self.sync(s);
        let st = Styles::read(look);
        let r = ui.available_rect_before_wrap();
        self.rect = r;
        let resp = ui.allocate_rect(r, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(r);
        paint_box(&painter, r, &st.graph);
        let current = s.graph_query().and_then(|q| q.center).or_else(|| {
            s.path.as_ref().and_then(|p| pyrite_engine::vault::note_path(s, p)).map(|n| n.as_str().to_string())
        });
        let current_i = current.as_deref().and_then(|c| self.data.index_of(c));
        let base: Vec<f32> = self
            .data
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| st.node(n, Some(i) == current_i).map_or(4.0, |s| s.padding.top.max(1.0)))
            .collect();

        // The mouse.
        let mut ask = None;
        let pointer = resp.hover_pos();
        if self.drag.is_none() {
            self.hover = pointer.and_then(|p| self.hit(r, &base, p));
        }
        if resp.drag_started() {
            self.drag = Some(match self.hover {
                Some(i) => Drag::Node(i),
                None => Drag::Pan,
            });
        }
        match self.drag {
            Some(Drag::Node(i)) if resp.dragged() => {
                if let Some(p) = resp.interact_pointer_pos() {
                    let g = self.to_graph(r, p);
                    self.layout.pinned = Some((i, g.x, g.y));
                    self.layout.alpha_target = 0.3;
                    self.layout.reheat(0.3);
                }
            }
            Some(Drag::Pan) if resp.dragged() => {
                self.center -= resp.drag_delta() / self.zoom;
                self.follow = false;
            }
            _ => {}
        }
        if resp.drag_stopped() {
            self.drag = None;
            self.layout.pinned = None;
            self.layout.alpha_target = 0.0;
        }
        if resp.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll * 0.0015).exp() * pinch;
            if (factor - 1.0).abs() > 1e-4
                && let Some(p) = pointer
            {
                // Keep the point under the pointer in place.
                let before = self.to_graph(r, p);
                self.zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
                let after = self.to_graph(r, p);
                self.center += before - after;
                self.follow = false;
            }
        }
        if resp.double_clicked() && self.hover.is_none() {
            self.follow = true;
        } else if resp.clicked()
            && let Some(n) = self.hover.and_then(|i| self.data.nodes.get(i))
        {
            let new_tab = ui.input(|i| i.modifiers.command);
            ask = match n.kind {
                NodeKind::Note => Some(GraphAsk::Open(n.id.clone(), new_tab)),
                NodeKind::Unresolved => Some(GraphAsk::Follow(n.id.clone())),
                NodeKind::Tag => None,
            };
        }

        // The simulation: a tick per frame (two for small graphs, which settle quicker).
        if !self.layout.settled() {
            let ticks = if self.data.nodes.len() < 2000 { 2 } else { 1 };
            for _ in 0..ticks {
                self.layout.tick(&self.data);
            }
            ui.ctx().request_repaint();
        }
        if self.follow {
            let first = self.key.is_some() && self.zoom == 1.0 && self.center == Vec2::ZERO;
            self.fit(r, first);
        }
        // The hovered neighbourhood lights up and the rest dims, eased.
        if self.hover.is_some() {
            self.focused = self.hover;
        }
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
        let goal = if self.hover.is_some() { 1.0 } else { 0.0 };
        if (self.focus - goal).abs() > 1e-3 {
            self.focus += (goal - self.focus) * (dt * 12.0).min(1.0);
            ui.ctx().request_repaint();
        } else {
            self.focus = goal;
            if goal == 0.0 {
                self.focused = None;
            }
        }
        let mut font = look.font(&st.graph);
        font.size = (font.size * self.zoom.sqrt().clamp(0.8, 1.6)).clamp(6.0, 40.0);
        self.paint(&painter, r, &st, &base, current_i, font);
        if self.hover.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if self.drag == Some(Drag::Pan) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let local = s.graph_view.as_ref().is_some_and(|v| v.local);
        let controls = self.controls(ui, look, r, s, local);
        ask.or(controls)
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        r: Rect,
        st: &Styles,
        base: &[f32],
        current: Option<usize>,
        font: egui::FontId,
    ) {
        let focused = self.focused;
        let near: Vec<bool> = match focused {
            Some(f) => {
                let mut v = vec![false; self.data.nodes.len()];
                if let Some(x) = v.get_mut(f) {
                    *x = true;
                }
                for j in self.data.neighbours(f) {
                    if let Some(x) = v.get_mut(j) {
                        *x = true;
                    }
                }
                v
            }
            None => Vec::new(),
        };
        let lit = |i: usize| near.get(i).copied().unwrap_or(false);
        let dim = 1.0 - (1.0 - DIM) * self.focus;
        let pos =
            |i: usize| -> Option<Pos2> { Some(self.to_screen(r, *self.layout.x.get(i)?, *self.layout.y.get(i)?)) };
        let view = r.expand(40.0);

        // Lines, under the dots.
        let width = |s: &ComputedStyle| (s.border_width.top * self.zoom.sqrt().clamp(0.5, 2.0)).max(0.5);
        for &(a, b) in &self.data.links {
            let (a, b) = (a as usize, b as usize);
            let (Some(pa), Some(pb)) = (pos(a), pos(b)) else { continue };
            if !view.intersects(Rect::from_two_pos(pa, pb)) {
                continue;
            }
            let active = focused.is_some_and(|f| f == a || f == b);
            let s = if active { &st.link_active } else { &st.link };
            let mut c = tint(s.border_color.top, s);
            if !active && focused.is_some() {
                c = c.gamma_multiply(dim);
            } else if active {
                // The lit lines fade in with the focus.
                let plain = tint(st.link.border_color.top, &st.link);
                c = lerp_color(plain, c, self.focus);
            }
            painter.line_segment([pa, pb], Stroke::new(width(s), c));
        }

        // Dots, then labels on top.
        let mut labels: Vec<(Pos2, &str, f32, bool)> = Vec::new();
        for (i, n) in self.data.nodes.iter().enumerate() {
            let Some(p) = pos(i) else { continue };
            if !view.contains(p) {
                continue;
            }
            let is_current = Some(i) == current;
            let Some(s) = st.node(n, is_current) else { continue };
            let radius = self.dot_radius(base.get(i).copied().unwrap_or(4.0), n.degree);
            let hovered = self.hover == Some(i);
            let fill_style = if hovered && !is_current { &st.hover } else { s };
            let mut fill = tint(fill_style.background, fill_style);
            if focused.is_some() && !lit(i) {
                fill = fill.gamma_multiply(dim);
            }
            if s.border_width.top > 0.0 {
                let ring = tint(s.border_color.top, s);
                painter.circle_filled(p, radius + s.border_width.top, ring);
            }
            painter.circle_filled(p, radius, fill);
            let grown = GraphLook::radius(1.0, n.degree);
            let label_alpha = ((self.zoom * grown - LABEL_ZOOM) / LABEL_FADE).clamp(0.0, 1.0);
            let a = if hovered || is_current {
                1.0
            } else if lit(i) {
                label_alpha.max(self.focus)
            } else if focused.is_some() {
                label_alpha * dim
            } else {
                label_alpha
            };
            if a > 0.02 {
                labels.push((p + vec2(0.0, radius + 2.0), n.label.as_str(), a, hovered));
            }
        }
        let text = tint(st.graph.color, &st.graph);
        let strong = color(st.hover.background);
        for (p, label, a, hovered) in labels {
            let c = if hovered { strong } else { text };
            painter.text(p, Align2::CENTER_TOP, label, font.clone(), c.gamma_multiply(a));
        }
    }

    /// The filters, over the top right corner of the graph: the commands they run.
    fn controls(&mut self, ui: &mut egui::Ui, look: &mut Look, r: Rect, s: &Session, local: bool) -> Option<GraphAsk> {
        let frame_style = look.style(&[Node::new("palette")]);
        let hint = look.style(&[Node::new("palette"), Node::with("span", &["location"])]);
        let view = s.graph_view.as_ref()?;
        let q = &view.query;
        let id = if local { "graph.openLocal" } else { "graph.openGlobal" };
        let mut ask = None;
        let w = 210.0f32.min(r.width() - 16.0).max(60.0);
        let area = Rect::from_min_size(pos2(r.right() - w - 12.0, r.top() + 12.0), vec2(w, r.height() - 24.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let shown = crate::look::frame(&frame_style).show(ui, |ui| {
                ui.set_width(w - frame_style.padding.left - frame_style.padding.right);
                ui.horizontal(|ui| {
                    if ui.selectable_label(!local, "Vault").clicked() && local {
                        ask = Some(GraphAsk::Run("graph.openGlobal", json!({})));
                    }
                    let can_local = pyrite_engine::cmd::graph::active_note(s).is_some();
                    let resp = ui.add_enabled(can_local, egui::Button::selectable(local, "This note"));
                    if resp.clicked() && !local {
                        ask = Some(GraphAsk::Run("graph.openLocal", json!({})));
                    }
                });
                let edit = egui::TextEdit::singleline(&mut self.search).hint_text("Filter by path…");
                if ui.add(edit).changed() {
                    ask = Some(GraphAsk::Run(id, json!({"search": self.search})));
                }
                for (label, key, on) in [
                    ("Tags", "tags", q.tags),
                    ("Missing notes", "unresolved", q.unresolved),
                    ("Orphans", "orphans", q.orphans),
                ] {
                    let mut v = on;
                    if ui.checkbox(&mut v, label).changed() {
                        ask = Some(GraphAsk::Run(id, json!({ key: v })));
                    }
                }
                if local {
                    let mut depth = q.depth;
                    let slider = egui::Slider::new(&mut depth, 1..=graph_view::MAX_DEPTH).text("depth");
                    if ui.add(slider).changed() {
                        ask = Some(GraphAsk::Run(id, json!({"depth": depth})));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button("Replay").on_hover_text("Unfold the graph again").clicked() {
                        self.replay();
                    }
                    if ui.button("Fit").on_hover_text("Everything in view (double-click)").clicked() {
                        self.follow = true;
                    }
                });
                let (n, l) = (self.data.nodes.len(), self.data.links.len());
                let more = if self.data.truncated { " (truncated)" } else { "" };
                ui.label(
                    egui::RichText::new(format!("{n} dots · {l} links{more}"))
                        .font(look.font(&hint))
                        .color(color(hint.color)),
                );
            });
            crate::look::paint_borders(ui.painter(), shown.response.rect, &frame_style);
        });
        ask
    }
}

fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgba_premultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}
