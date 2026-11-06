//! The graph view: the engine's graph (`Session::graph_query`, `graph_view::build`) drawn
//! live, its force simulation advanced one tick per frame so the dots unfold and settle.
//! Thin: the filters are `graph.openGlobal` / `graph.openLocal` parameters, a click asks for
//! `file.open` or `link.followLink`; the picture's colours and sizes come from the theme's
//! `graph`, `node` and `link` nodes.
//!
//! The mouse: drag a dot to move it (its neighbours follow), drag the background to pan,
//! scroll to zoom around the pointer, hover a dot to light up its links, click to open it
//! (Mod+click: in a new tab), right-click for its menu (open in a new tab, rename, move, copy
//! its path, delete), double-click the background to fit everything in view again. The zoom
//! commands (`graph.zoomIn`, `graph.zoomOut`, `graph.zoomToFit`: Mod+=, Mod+-, Mod+0, or +, -
//! and 0 over the graph) ease the view in and out.
//!
//! Without a vault, the view shows what it will be: a constellation drawn in code, and a
//! button to open a vault.

use pyrite_engine::graph_view::settings::{self, ColorGroup, GraphSettings};
use pyrite_i18n::tr;
use std::sync::Arc;

use egui::{Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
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
    /// A note's context menu asked for something (on this vault path).
    Note(crate::menu::NoteAsk, String),
    /// Choose a vault (the view has none to show).
    OpenVault,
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
/// Below this zoom a graph's arrows are too small to read, and are left out.
const ARROW_ZOOM: f32 = 0.4;
/// An arrow head's length, in pixels.
const ARROW_SIZE: f32 = 7.0;
/// How warm a change of the forces makes the simulation.
const REHEAT: f32 = 0.5;
/// What the settings' sections leave of the panel's height for the rest.
const CONTROLS_ROOM: f32 = 250.0;
/// The least height the settings' sections get.
const SETTINGS_MIN: f32 = 80.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Node(usize),
    Pan,
}

/// The graph view's state between frames.
pub struct GraphPane {
    /// In the side panel: the active note's local graph, without filters or time-lapse.
    side: bool,
    /// What the dots' colours were worked out from: the files' version and the groups.
    coloured: Option<(u64, Vec<ColorGroup>)>,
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
    /// The dot the context menu is about (`None`: the background's menu).
    menu: Option<usize>,
    /// The tab and serial number of the last zoom command applied.
    zoom_seen: Option<(u64, u64)>,
    /// The zoom the view eases toward (after a zoom command).
    zoom_goal: Option<f32>,
    /// The time-lapse being played, if any.
    pub film: Option<crate::film::Film>,
    /// The tab and serial number of the last time-lapse started.
    film_seen: Option<(u64, u64)>,
}

impl Default for GraphPane {
    fn default() -> Self {
        GraphPane {
            side: false,
            coloured: None,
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
            menu: None,
            zoom_seen: None,
            zoom_goal: None,
            film: None,
            film_seen: None,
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

/// What one picture of the graph is painted from.
struct Scene<'a> {
    r: Rect,
    st: &'a Styles,
    /// Each dot's radius in the theme, before its links grow it.
    base: &'a [f32],
    /// The open note's dot.
    current: Option<usize>,
    /// The time-lapse's frame, when one plays.
    film: Option<&'a crate::film::Frame>,
    settings: &'a GraphSettings,
    /// The dots the focus lights up ([`GraphPane::near_focus`]).
    near: Vec<bool>,
    /// How much of their colour the other dots keep.
    dim: f32,
    /// The rectangle outside which nothing is drawn.
    view: Rect,
}

impl Scene<'_> {
    fn lit(&self, i: usize) -> bool {
        self.near.get(i).copied().unwrap_or(false)
    }
}

/// A dot's name, to put under it.
struct Label<'a> {
    at: Pos2,
    text: &'a str,
    alpha: f32,
    hovered: bool,
}

/// The labels, each over a halo of the graph's background, so that lines don't cross it.
fn paint_labels(painter: &egui::Painter, st: &Styles, font: egui::FontId, labels: Vec<Label<'_>>) {
    let text = tint(st.graph.color, &st.graph);
    let strong = color(st.hover.background);
    let halo = tint(st.graph.background, &st.graph);
    for Label { at, text: label, alpha, hovered } in labels {
        let c = if hovered { strong } else { text };
        let galley = painter.layout_no_wrap(label.to_string(), font.clone(), c.gamma_multiply(alpha));
        let at = at - vec2(galley.size().x / 2.0, 0.0);
        if halo.a() > 0 {
            for (dx, dy) in HALO {
                let around = at + vec2(dx, dy);
                painter.galley_with_override_text_color(around, Arc::clone(&galley), halo.gamma_multiply(alpha));
            }
        }
        painter.galley(at, galley, c);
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
        let wanted = if self.side { s.side_graph_query() } else { s.graph_query() };
        let Some(q) = wanted else { return };
        let key = (s.graph.version(), q);
        self.rebuild(s, key);
        // Colours read notes when a group looks at their text: only when something changed.
        let groups = &s.options.graph.groups;
        if self.coloured.as_ref().is_none_or(|(files, g)| *files != s.files_version || g != groups) {
            for n in &mut self.data.nodes {
                n.color = None;
            }
            pyrite_engine::cmd::graph_settings::colour_nodes(s, &mut self.data);
            self.coloured = Some((s.files_version, groups.clone()));
        }
        let forces = s.options.graph.forces();
        if self.layout.forces != forces {
            self.layout.forces = forces;
            self.layout.reheat(REHEAT);
        }
    }

    /// Build the graph again if what it shows changed.
    fn rebuild(&mut self, s: &Session, key: (u64, GraphQuery)) {
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.coloured = None;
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

    /// Ease the view toward the whole layout (while it unfolds, until the user takes over),
    /// leaving `bottom` pixels free under it (the time-lapse's bar).
    fn fit(&mut self, r: Rect, snap: bool, bottom: f32) {
        let Some((x0, y0, x1, y1)) = self.layout.bounds() else { return };
        let margin = 60.0;
        let w = (x1 - x0).max(1.0) + 2.0 * margin;
        let h = (y1 - y0).max(1.0) + 2.0 * margin;
        let zoom = (r.width() / w).min((r.height() - bottom).max(40.0) / h).clamp(ZOOM.0, 2.0);
        let center = vec2((x0 + x1) / 2.0, (y0 + y1) / 2.0 + bottom / 2.0 / zoom);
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

    /// The zoom (pixels per graph unit).
    pub fn zoom(&self) -> f32 {
        self.zoom_goal.unwrap_or(self.zoom)
    }

    /// Apply a zoom command not applied yet (one per serial number, per tab).
    fn zoom_asked(&mut self, s: &Session) {
        let Some(view) = &s.tab.graph_view else { return };
        let key = (s.tab_id(), view.zoom.serial);
        let new = matches!(self.zoom_seen, Some((tab, serial)) if tab == key.0 && serial != key.1);
        self.zoom_seen = Some(key);
        if !new {
            return;
        }
        match view.zoom.step {
            0 => {
                self.zoom_goal = None;
                self.follow = true;
            }
            step => {
                let f = pyrite_engine::cmd::graph::ZOOM_STEP.powi(i32::from(step));
                self.zoom_goal = Some((self.zoom() * f).clamp(ZOOM.0, ZOOM.1));
                self.follow = false;
            }
        }
    }

    /// Start the time-lapse a command asked for (once per serial number, per tab): the layout
    /// settles first, the view fits it, and the film plays.
    fn film_asked(&mut self, s: &Session) {
        let Some(view) = &s.tab.graph_view else { return };
        let key = (s.tab_id(), view.timelapse);
        let new = matches!(self.film_seen, Some((tab, serial)) if tab == key.0 && serial != key.1);
        self.film_seen = Some(key);
        if new {
            if !self.layout.settled() {
                self.layout.settle(&self.data, graph_view::SETTLE_TICKS);
            }
            self.follow = true;
            self.hover = None;
            self.drag = None;
            self.film = Some(crate::film::Film::new(s, &self.data));
        }
    }

    /// Play or pause the time-lapse (Space).
    pub fn toggle_film(&mut self) -> bool {
        let Some(f) = self.film.as_mut() else { return false };
        f.playing = !f.playing;
        true
    }

    /// Draw the graph in `ui`'s remaining space; what the user asked for, if anything.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
        if s.vault_root.is_none() {
            return no_vault(ui, look);
        }
        self.show_graph(ui, look, s)
    }

    /// The side panel's graph: the active note's, or a word about what it needs.
    pub fn show_side(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
        self.side = true;
        if s.side_graph_query().is_none() {
            crate::panels::hint(ui, look, crate::shell::BACKLINKS, "Open a note of a vault");
            return None;
        }
        self.show_graph(ui, look, s)
    }

    fn show_graph(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
        self.sync(s);
        if !self.side {
            self.zoom_asked(s);
            self.film_asked(s);
        }
        let filming = self.film.is_some();
        let st = Styles::read(look);
        let r = ui.available_rect_before_wrap();
        self.rect = r;
        let resp = ui.allocate_rect(r, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(r);
        paint_box(&painter, r, &st.graph);
        let current = s.graph_query().and_then(|q| q.center).or_else(|| {
            s.tab.path.as_ref().and_then(|p| pyrite_engine::vault::note_path(s, p)).map(|n| n.as_str().to_string())
        });
        let current_i = current.as_deref().and_then(|c| self.data.index_of(c));
        let base: Vec<f32> = self
            .data
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| st.node(n, Some(i) == current_i).map_or(4.0, |s| s.padding.top.max(1.0)))
            .map(|size| size * s.options.graph.node_size)
            .collect();

        // The mouse.
        let mut ask = None;
        let pointer = if filming { None } else { resp.hover_pos() };
        if self.drag.is_none() {
            self.hover = pointer.and_then(|p| self.hit(r, &base, p));
        }
        if let (Some(i), Some(p)) = (self.hover, pointer)
            && let Some(n) = self.data.nodes.get(i).filter(|n| n.kind == NodeKind::Note)
            && self.drag.is_none()
        {
            let around = egui::Rect::from_center_size(p, egui::vec2(24.0, 24.0));
            crate::preview::hovering(ui.ctx(), n.id.clone(), around, true);
        }
        if resp.drag_started() && !filming {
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
                self.zoom_goal = None;
                // Keep the point under the pointer in place.
                let before = self.to_graph(r, p);
                self.zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
                let after = self.to_graph(r, p);
                self.center += before - after;
                self.follow = false;
            }
        }
        if resp.secondary_clicked() {
            self.menu = self.hover;
        }
        let mut menu_ask = None;
        resp.context_menu(|ui| menu_ask = self.context_menu(ui, look, s));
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

        self.advance(ui, r, filming, dt);
        let mut font = look.font(&st.graph);
        font.size = (font.size * self.zoom.sqrt().clamp(0.8, 1.6)).clamp(6.0, 40.0);
        let frame = self.film_frame(ui, dt);
        self.paint(&painter, r, &st, &base, current_i, font, frame.as_ref(), &s.options.graph);
        self.film_controls(ui, look, r);
        if self.hover.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if self.drag == Some(Drag::Pan) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if self.side {
            return ask.or(menu_ask);
        }
        let local = s.tab.graph_view.as_ref().is_some_and(|v| v.local);
        let controls = self.controls(ui, look, r, s, local);
        ask.or(menu_ask).or(controls)
    }

    /// One frame of life: the simulation moves, the view follows or eases to its zoom, the
    /// hovered neighbourhood lights up and the rest dims.
    fn advance(&mut self, ui: &egui::Ui, r: Rect, filming: bool, dt: f32) {
        // A tick per frame (two for small graphs, which settle quicker); the time-lapse plays
        // on the settled picture.
        if !self.layout.settled() && !filming {
            let ticks = if self.data.nodes.len() < 2000 { 2 } else { 1 };
            for _ in 0..ticks {
                self.layout.tick(&self.data);
            }
            ui.ctx().request_repaint();
        }
        if self.follow {
            let first = self.key.is_some() && self.zoom == 1.0 && self.center == Vec2::ZERO;
            self.fit(r, first, if filming { crate::film::BAR_ROOM } else { 0.0 });
        } else if let Some(goal) = self.zoom_goal {
            self.zoom += (goal - self.zoom) * (dt * 14.0).min(1.0);
            if (goal - self.zoom).abs() < goal * 1e-3 {
                self.zoom = goal;
                self.zoom_goal = None;
            }
            ui.ctx().request_repaint();
        }
        if self.hover.is_some() {
            self.focused = self.hover;
        }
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
    }

    /// The time-lapse's picture at this frame, `None` once it is over.
    fn film_frame(&mut self, ui: &egui::Ui, dt: f32) -> Option<crate::film::Frame> {
        let film = self.film.as_mut()?;
        let over = film.advance(dt);
        ui.ctx().request_repaint();
        if over {
            self.film = None;
            return None;
        }
        self.film.as_ref().map(|f| f.frame(&self.data, &self.layout))
    }

    /// The time-lapse's bar: play, pause, seek, close.
    fn film_controls(&mut self, ui: &mut egui::Ui, look: &mut Look, r: Rect) {
        let Some(f) = &self.film else { return };
        match crate::film::overlay(ui, look, r, f) {
            Some(crate::film::FilmAsk::Toggle) => {
                self.toggle_film();
            }
            Some(crate::film::FilmAsk::Seek(at)) => {
                if let Some(f) = self.film.as_mut() {
                    f.seek(at);
                    f.playing = false;
                }
            }
            Some(crate::film::FilmAsk::Close) => self.film = None,
            None => {}
        }
    }

    /// The context menu: a note's (open, rename, move, copy its path, delete), a missing
    /// note's (create it), or the background's (zoom).
    fn context_menu(&self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
        let node = self.menu.and_then(|i| self.data.nodes.get(i));
        match node {
            Some(n) if n.kind == NodeKind::Note => {
                crate::menu::note(ui, look, s, &n.label).map(|a| GraphAsk::Note(a, n.id.clone()))
            }
            Some(n) => {
                let icon = if n.kind == NodeKind::Tag { "hash" } else { "file-text" };
                crate::menu::title(ui, look, icon, &n.label);
                if n.kind == NodeKind::Unresolved {
                    ui.separator();
                    if crate::menu::item(ui, look, "new", tr("Create this note"), "", &[], true).clicked() {
                        ui.close();
                        return Some(GraphAsk::Follow(n.id.clone()));
                    }
                }
                None
            }
            None => {
                let mut ask = None;
                for id in ["graph.timelapse", "graph.zoomIn", "graph.zoomOut", "graph.zoomToFit"] {
                    if crate::menu::command(ui, look, s, id, None) {
                        ask = Some(GraphAsk::Run(id, json!({})));
                    }
                }
                if ask.is_some() {
                    ui.close();
                }
                ask
            }
        }
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        r: Rect,
        st: &Styles,
        base: &[f32],
        current: Option<usize>,
        font: egui::FontId,
        film: Option<&crate::film::Frame>,
        settings: &GraphSettings,
    ) {
        let scene = Scene {
            r,
            st,
            base,
            current,
            film,
            settings,
            near: self.near_focus(),
            dim: 1.0 - (1.0 - DIM) * self.focus,
            view: r.expand(40.0),
        };
        self.paint_lines(painter, &scene);
        let labels = self.paint_dots(painter, &scene);
        paint_labels(painter, st, font, labels);
    }

    /// Which dots the focused one lights up: itself and its neighbours (none when no dot is).
    fn near_focus(&self) -> Vec<bool> {
        let Some(f) = self.focused else { return Vec::new() };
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

    /// Where dot `i` is on the screen. In a time-lapse, dots not born yet are nowhere.
    fn dot_at(&self, scene: &Scene, i: usize) -> Option<Pos2> {
        match scene.film {
            Some(f) => f.pos.get(i).copied().flatten().map(|g| self.to_screen(scene.r, g.x, g.y)),
            None => Some(self.to_screen(scene.r, *self.layout.x.get(i)?, *self.layout.y.get(i)?)),
        }
    }

    /// The radius of dot `i` before a time-lapse scales it.
    fn radius_of(&self, scene: &Scene, i: usize) -> f32 {
        self.data.nodes.get(i).map_or(0.0, |n| self.dot_radius(scene.base.get(i).copied().unwrap_or(4.0), n.degree))
    }

    /// The links, under the dots: one mesh for all (a shape each made 170,000 shapes a frame).
    fn paint_lines(&self, painter: &egui::Painter, scene: &Scene) {
        let Scene { st, film, settings, .. } = *scene;
        let focused = self.focused;
        let width =
            |s: &ComputedStyle| (s.border_width.top * settings.link_width * self.zoom.sqrt().clamp(0.5, 2.0)).max(0.5);
        let arrows = settings.arrows && self.zoom >= ARROW_ZOOM;
        let mut lines = LineBatch::default();
        for (k, &(a, b)) in self.data.links.iter().enumerate() {
            let (a, b) = (a as usize, b as usize);
            let (Some(mut pa), Some(mut pb)) = (self.dot_at(scene, a), self.dot_at(scene, b)) else { continue };
            if let Some((grown, from_a)) = film.and_then(|f| f.links.get(k).copied()) {
                // A line grows from the older dot toward the newborn one.
                if grown <= 0.0 {
                    continue;
                }
                if from_a {
                    pb = pa + (pb - pa) * grown;
                } else {
                    pa = pb + (pa - pb) * grown;
                }
            }
            if !scene.view.intersects(Rect::from_two_pos(pa, pb)) {
                continue;
            }
            let active = focused.is_some_and(|f| f == a || f == b);
            let s = if active { &st.link_active } else { &st.link };
            let mut c = tint(s.border_color.top, s);
            if !active && focused.is_some() {
                c = c.gamma_multiply(scene.dim);
            } else if active {
                // The lit lines fade in with the focus.
                let plain = tint(st.link.border_color.top, &st.link);
                c = lerp_color(plain, c, self.focus);
            }
            lines.add(pa, pb, width(s), c);
            if arrows && film.is_none() {
                let way = self.data.ways.get(k).copied().unwrap_or(0);
                if way & graph_view::FORWARD != 0 {
                    lines.arrow(pa, pb, self.radius_of(scene, b), c);
                }
                if way & graph_view::BACKWARD != 0 {
                    lines.arrow(pb, pa, self.radius_of(scene, a), c);
                }
            }
        }
        painter.add(lines.into_shape());
    }

    /// The dots in view. The answer is the labels to put on top of them all.
    fn paint_dots<'a>(&'a self, painter: &egui::Painter, scene: &Scene) -> Vec<Label<'a>> {
        let Scene { st, current, film, .. } = *scene;
        let mut labels = Vec::new();
        for (i, n) in self.data.nodes.iter().enumerate() {
            let Some(p) = self.dot_at(scene, i) else { continue };
            if !scene.view.contains(p) {
                continue;
            }
            let is_current = Some(i) == current;
            let Some(s) = st.node(n, is_current) else { continue };
            let (scale, glow) = film.map_or((1.0, 0.0), |f| {
                (f.scale.get(i).copied().unwrap_or(1.0), f.glow.get(i).copied().unwrap_or(0.0))
            });
            let radius = self.radius_of(scene, i) * scale.max(0.0);
            let hovered = self.hover == Some(i);
            let fill_style = if hovered && !is_current { &st.hover } else { s };
            let mut fill = tint(fill_style.background, fill_style);
            // A colour group's, but for what the theme marks: the open note, the pointer.
            if let Some([r, g, b]) = n.color.filter(|_| !is_current && !hovered) {
                fill = egui::Color32::from_rgb(r, g, b);
            }
            if self.focused.is_some() && !scene.lit(i) {
                fill = fill.gamma_multiply(scene.dim);
            }
            if s.border_width.top > 0.0 {
                let ring = tint(s.border_color.top, s);
                painter.circle_filled(p, radius + s.border_width.top, ring);
            }
            crate::film::paint_glow(painter, p, radius, glow, tint(st.link_active.border_color.top, &st.link_active));
            painter.circle_filled(p, radius, fill);
            let alpha = self.label_alpha(scene, i, n.degree, hovered || is_current, glow);
            if alpha > 0.02 {
                labels.push(Label { at: p + vec2(0.0, radius + 2.0), text: n.label.as_str(), alpha, hovered });
            }
        }
        labels
    }

    /// How much a dot's label shows: more as the view comes closer, and for the dots of more
    /// links; fully on the open note and under the pointer (`marked`), with a dot's glow or the
    /// focus's light when they are stronger, and dimmed with the dots out of the focus.
    fn label_alpha(&self, scene: &Scene, i: usize, degree: u32, marked: bool, glow: f32) -> f32 {
        let grown = GraphLook::radius(1.0, degree);
        let alpha = ((self.zoom * grown - LABEL_ZOOM + scene.settings.text_fade) / LABEL_FADE).clamp(0.0, 1.0);
        if marked {
            1.0
        } else if glow > 0.0 {
            alpha.max(glow)
        } else if scene.lit(i) {
            alpha.max(self.focus)
        } else if self.focused.is_some() {
            alpha * scene.dim
        } else {
            alpha
        }
    }

    /// What the dots' colours mean, for the legend: a style of [`Styles::nodes`] and its
    /// name (the top-level folders of each colour group, missing notes, tags), for the
    /// colours the graph shows.
    pub(crate) fn legend(&self) -> Vec<(usize, String)> {
        let mut folders: std::collections::BTreeMap<u8, std::collections::BTreeSet<&str>> = Default::default();
        let (mut missing, mut tags) = (false, false);
        for n in &self.data.nodes {
            match n.kind {
                NodeKind::Note if n.group > 0 && n.color.is_none() => {
                    if let Some((top, _)) = n.id.split_once('/') {
                        folders.entry(n.group).or_default().insert(top);
                    }
                }
                NodeKind::Unresolved => missing = true,
                NodeKind::Tag => tags = true,
                NodeKind::Note => {}
            }
        }
        let mut out: Vec<(usize, String)> = folders
            .into_iter()
            .map(|(g, names)| (3usize.saturating_add(usize::from(g)), names.into_iter().collect::<Vec<_>>().join(", ")))
            .collect();
        if missing {
            out.push((1, tr("Missing notes").to_string()));
        }
        if tags {
            out.push((2, tr("Tags").to_string()));
        }
        out
    }

    /// The filters, over the top right corner of the graph: the commands they run.
    fn controls(&mut self, ui: &mut egui::Ui, look: &mut Look, r: Rect, s: &Session, local: bool) -> Option<GraphAsk> {
        let frame_style = look.style(&[Node::new("palette")]);
        let hint = look.style(&[Node::new("palette"), Node::with("span", &["location"])]);
        let view = s.tab.graph_view.as_ref()?;
        let q = &view.query;
        let id = if local { "graph.openLocal" } else { "graph.openGlobal" };
        let mut ask = None;
        let w = 210.0f32.min(r.width() - 16.0).max(60.0);
        let area = Rect::from_min_size(pos2(r.right() - w - 12.0, r.top() + 12.0), vec2(w, r.height() - 24.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let shown = crate::look::frame(&frame_style).show(ui, |ui| {
                ui.set_width(w - frame_style.padding.left - frame_style.padding.right);
                ui.horizontal(|ui| {
                    if ui.selectable_label(!local, tr("Vault")).clicked() && local {
                        ask = Some(GraphAsk::Run("graph.openGlobal", json!({})));
                    }
                    let can_local = pyrite_engine::cmd::graph::active_note(s).is_some();
                    let resp = ui.add_enabled(can_local, egui::Button::selectable(local, tr("This note")));
                    if resp.clicked() && !local {
                        ask = Some(GraphAsk::Run("graph.openLocal", json!({})));
                    }
                });
                let edit = egui::TextEdit::singleline(&mut self.search).hint_text(tr("Filter by path…"));
                if ui.add(edit).changed() {
                    ask = Some(GraphAsk::Run(id, json!({"search": self.search})));
                }
                for (label, key, on) in [
                    ("Tags", "tags", q.tags),
                    ("Missing notes", "unresolved", q.unresolved),
                    ("Orphans", "orphans", q.orphans),
                ] {
                    let mut v = on;
                    ui.horizontal(|ui| {
                        let name = ui.add(egui::Label::new(tr(label)).sense(Sense::click()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::switch::switch(ui, look, &mut v, tr(label)).changed() || name.clicked() {
                                ask = Some(GraphAsk::Run(id, json!({ key: v != name.clicked() })));
                            }
                        });
                    });
                }
                if local {
                    let mut depth = q.depth;
                    let slider = egui::Slider::new(&mut depth, 1..=graph_view::MAX_DEPTH).text(tr("depth"));
                    if ui.add(slider).changed() {
                        ask = Some(GraphAsk::Run(id, json!({"depth": depth})));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Replay")).on_hover_text(tr("Unfold the graph again")).clicked() {
                        self.replay();
                    }
                    for id in ["graph.timelapse", "graph.zoomOut", "graph.zoomIn", "graph.zoomToFit"] {
                        if icon_button(ui, look, s, id).clicked() {
                            ask = Some(GraphAsk::Run(id, json!({})));
                        }
                    }
                });
                let room = (r.height() - CONTROLS_ROOM).max(SETTINGS_MIN);
                egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ask = groups_section(ui, s).or(ask.take());
                    ask = display_section(ui, look, s).or(ask.take());
                    ask = forces_section(ui, s).or(ask.take());
                });
                let (n, l) = (self.data.nodes.len(), self.data.links.len());
                let more = if self.data.truncated { tr(" (truncated)") } else { "" };
                ui.label(
                    egui::RichText::new(pyrite_i18n::fill(
                        tr("{n} dots · {l} links{more}"),
                        &[("n", &n), ("l", &l), ("more", &more)],
                    ))
                    .font(look.font(&hint))
                    .color(color(hint.color)),
                );
                // The colours' legend: a dot and what it stands for.
                let legend = self.legend();
                if !legend.is_empty() {
                    ui.separator();
                    let st = Styles::read(look);
                    for (style, name) in legend {
                        ui.horizontal(|ui| {
                            let side = hint.font_size;
                            let (dot, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                            if let Some(ns) = st.nodes.get(style) {
                                ui.painter().circle_filled(dot.center(), side * 0.35, tint(ns.background, ns));
                            }
                            let text = egui::RichText::new(name).font(look.font(&hint)).color(color(hint.color));
                            ui.add(egui::Label::new(text).truncate());
                        });
                    }
                }
            });
            crate::look::paint_borders(ui.painter(), shown.response.rect, &frame_style);
        });
        ask
    }
}

/// A setting's slider, its name above it: it applies as it moves, and is saved when let go.
fn slider(
    ui: &mut egui::Ui,
    value: f32,
    range: (f32, f32),
    name: &str,
    id: &'static str,
    key: &str,
) -> Option<GraphAsk> {
    let mut v = value;
    ui.label(tr(name));
    let w = ui.available_width();
    let r = ui.scope(|ui| {
        ui.spacing_mut().slider_width = (w - ui.spacing().interact_size.x - 8.0).max(40.0);
        ui.add(egui::Slider::new(&mut v, range.0..=range.1))
    });
    let moved = r.inner;
    (moved.changed() || moved.drag_stopped()).then(|| {
        let save = !moved.dragged() || moved.drag_stopped();
        GraphAsk::Run(id, json!({ key: v, "save": save }))
    })
}

/// The colour groups: for each, its colour, its search, a way to remove it.
fn groups_section(ui: &mut egui::Ui, s: &Session) -> Option<GraphAsk> {
    let mut ask = None;
    egui::CollapsingHeader::new(tr("Groups")).id_salt("graph-groups").show(ui, |ui| {
        for (i, g) in s.options.graph.groups.iter().enumerate() {
            ui.horizontal(|ui| {
                let mut rgb = GraphSettings::rgb(&g.color).unwrap_or([128, 128, 128]);
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    let [r, g, b] = rgb;
                    let color = format!("#{r:02x}{g:02x}{b:02x}");
                    ask = Some(GraphAsk::Run("graph.setGroup", json!({"index": i, "color": color})));
                }
                let mut query = g.query.clone();
                let room = (ui.available_width() - ui.spacing().interact_size.y - 8.0).max(40.0);
                let edit = egui::TextEdit::singleline(&mut query).hint_text(tr("Search")).desired_width(room);
                let field = ui.add(edit);
                if field.changed() {
                    ask = Some(GraphAsk::Run("graph.setGroup", json!({"index": i, "query": query, "save": false})));
                } else if field.lost_focus() {
                    ask = Some(GraphAsk::Run("graph.setGroup", json!({"index": i})));
                }
                if ui.small_button("×").on_hover_text(tr("Remove Colour Group")).clicked() {
                    ask = Some(GraphAsk::Run("graph.removeGroup", json!({"index": i})));
                }
            });
        }
        if ui.button(tr("New Colour Group")).clicked() {
            ask = Some(GraphAsk::Run("graph.addGroup", json!({"query": ""})));
        }
    });
    ask
}

/// How the graph is drawn.
fn display_section(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
    let g = &s.options.graph;
    let id = "graph.setDisplay";
    let mut ask = None;
    egui::CollapsingHeader::new(tr("Display")).id_salt("graph-display").show(ui, |ui| {
        let mut on = g.arrows;
        ui.horizontal(|ui| {
            let name = ui.add(egui::Label::new(tr("Arrows")).sense(Sense::click()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::switch::switch(ui, look, &mut on, tr("Arrows")).changed() || name.clicked() {
                    ask = Some(GraphAsk::Run(id, json!({"arrows": on != name.clicked()})));
                }
            });
        });
        ask = slider(ui, g.text_fade, settings::TEXT_FADE, "Text fade", id, "textFade").or(ask.take());
        ask = slider(ui, g.node_size, settings::NODE_SIZE, "Node size", id, "nodeSize").or(ask.take());
        ask = slider(ui, g.link_width, settings::LINK_WIDTH, "Link thickness", id, "linkWidth").or(ask.take());
    });
    ask
}

/// What moves the dots.
fn forces_section(ui: &mut egui::Ui, s: &Session) -> Option<GraphAsk> {
    let g = &s.options.graph;
    let id = "graph.setForces";
    let mut ask = None;
    egui::CollapsingHeader::new(tr("Forces")).id_salt("graph-forces").show(ui, |ui| {
        ask = slider(ui, g.center, settings::CENTER, "Center force", id, "center").or(ask.take());
        ask = slider(ui, g.repel, settings::REPEL, "Repel force", id, "repel").or(ask.take());
        ask = slider(ui, g.link, settings::LINK, "Link force", id, "link").or(ask.take());
        ask = slider(ui, g.distance, settings::DISTANCE, "Link distance", id, "distance").or(ask.take());
        if ui.button(tr("Reset Graph Settings")).clicked() {
            ask = Some(GraphAsk::Run("graph.resetSettings", json!({})));
        }
    });
    ask
}

/// Where a label's halo is drawn around it (eight copies, one point away).
const HALO: [(f32, f32); 8] =
    [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];

/// A small button with a command's icon (its label and shortcut on hover).
fn icon_button(ui: &mut egui::Ui, look: &mut Look, s: &Session, id: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let Some(spec) = s.registry().get(id) else { return resp };
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let style = look.style(&[Node::new("toolbar"), Node::new("button").state(state)]);
    paint_box(ui.painter(), rect, &style);
    crate::icons::paint(spec.icon, ui.painter(), rect.shrink(4.0), tint(style.color, &style));
    let (label, key) = (tr(spec.label), s.shortcut(spec));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp.on_hover_text(if key.is_empty() {
        label.to_string()
    } else {
        format!("{label} ({})", crate::bars::key_label(key))
    })
}

/// The graph view without a vault: what it will show, drawn in code (a constellation, not
/// clickable), and a button to open a vault.
fn no_vault(ui: &mut egui::Ui, look: &mut Look) -> Option<GraphAsk> {
    // Dots on a unit square and the lines between them: an original, fixed picture.
    const DOTS: [(f32, f32, u8); 16] = [
        (0.50, 0.46, 0),
        (0.33, 0.30, 1),
        (0.22, 0.52, 1),
        (0.36, 0.70, 2),
        (0.62, 0.24, 3),
        (0.78, 0.36, 3),
        (0.70, 0.62, 4),
        (0.86, 0.72, 4),
        (0.55, 0.82, 2),
        (0.12, 0.30, 1),
        (0.92, 0.18, 3),
        (0.44, 0.10, 5),
        (0.18, 0.80, 2),
        (0.96, 0.50, 6),
        (0.66, 0.94, 4),
        (0.06, 0.62, 6),
    ];
    const LINES: [(usize, usize); 20] = [
        (0, 1),
        (0, 2),
        (0, 3),
        (0, 4),
        (0, 6),
        (1, 2),
        (1, 9),
        (1, 11),
        (2, 3),
        (2, 15),
        (3, 8),
        (3, 12),
        (4, 5),
        (4, 11),
        (5, 10),
        (5, 13),
        (6, 7),
        (6, 8),
        (7, 14),
        (8, 14),
    ];
    let r = ui.available_rect_before_wrap();
    ui.allocate_rect(r, Sense::hover());
    let graph = look.style(&[GRAPH]);
    let painter = ui.painter().with_clip_rect(r);
    paint_box(&painter, r, &graph);
    let side = r.width().min(r.height() * 0.62).clamp(80.0, 520.0);
    let art = Rect::from_center_size(pos2(r.center().x, r.top() + r.height() * 0.38), vec2(side, side * 0.62));
    let at = |x: f32, y: f32| pos2(art.left() + x * art.width(), art.top() + y * art.height());
    let line = look.style(&[GRAPH, Node::new("link")]);
    for (a, b) in LINES {
        let (Some(&(ax, ay, _)), Some(&(bx, by, _))) = (DOTS.get(a), DOTS.get(b)) else { continue };
        painter.line_segment(
            [at(ax, ay), at(bx, by)],
            Stroke::new(line.border_width.top.max(1.0), tint(line.border_color.top, &line)),
        );
    }
    for (i, &(x, y, g)) in DOTS.iter().enumerate() {
        let classes: &[&str] = match g {
            0 => &["is-active"],
            1 => &["group-1"],
            2 => &["group-2"],
            3 => &["group-3"],
            4 => &["group-4"],
            5 => &["group-5"],
            _ => &["group-6"],
        };
        let st = look.style(&[GRAPH, Node::with("node", classes)]);
        let fill = tint(st.background, &st);
        let degree = LINES.iter().filter(|(a, b)| *a == i || *b == i).count() as f32;
        let radius = (st.padding.top.max(2.0) + degree.sqrt() * 1.6) * (side / 420.0).clamp(0.6, 1.4);
        // A soft halo, then the dot.
        for k in 1..=3 {
            let k = k as f32;
            painter.circle_filled(at(x, y), radius * (1.0 + 0.7 * k), fill.gamma_multiply(0.09 / k));
        }
        painter.circle_filled(at(x, y), radius, fill);
    }
    let mut ask = None;
    let hint = look.style(&[GRAPH]);
    let text = tint(hint.color, &hint);
    let column = Rect::from_min_size(pos2(r.center().x - 210.0, art.bottom() + 24.0), vec2(420.0, 200.0)).intersect(r);
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(column).layout(egui::Layout::top_down(egui::Align::Center)),
        |ui| {
            let app = look.style(&[]);
            let mut big = look.font(&app);
            big.size *= 1.45;
            ui.label(egui::RichText::new(tr("Your knowledge, as a sky of stars")).font(big).color(look_text(look)));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "Open a vault and every note becomes a star here, every link a line between two of them: \
                 a living map of what you know, to wander through by following its threads.",
                )
                .color(text),
            );
            ui.add_space(12.0);
            if ui.button(tr("Open a vault…")).clicked() {
                ask = Some(GraphAsk::OpenVault);
            }
        },
    );
    ask
}

/// The app's text colour.
fn look_text(look: &mut Look) -> egui::Color32 {
    let app = look.style(&[]);
    tint(app.color, &app)
}

fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgba_premultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

/// Many straight lines drawn as one mesh: each a quad of its width, or, under a pixel wide,
/// a pixel-wide quad made fainter in proportion (as egui draws thin lines). No anti-aliased
/// edges: at the widths a graph's links have, they don't show.
#[derive(Default)]
struct LineBatch(egui::Mesh);

impl LineBatch {
    fn add(&mut self, a: Pos2, b: Pos2, width: f32, c: egui::Color32) {
        let d = b - a;
        let len = d.length();
        if !(len.is_finite() && len > 0.0) {
            return;
        }
        let (w, c) = if width < 1.0 { (1.0, c.gamma_multiply(width.max(0.0))) } else { (width, c) };
        let n = vec2(-d.y, d.x) * (w * 0.5 / len);
        let Ok(i) = u32::try_from(self.0.vertices.len()) else { return };
        for p in [a + n, a - n, b - n, b + n] {
            self.0.colored_vertex(p, c);
        }
        self.0.add_triangle(i, i + 1, i + 2);
        self.0.add_triangle(i, i + 2, i + 3);
    }

    /// An arrow head on the line from `a` to `b`, stopping `gap` short of `b` (its dot).
    fn arrow(&mut self, a: Pos2, b: Pos2, gap: f32, c: egui::Color32) {
        let d = b - a;
        let len = d.length();
        if !(len.is_finite() && len > gap + ARROW_SIZE) {
            return;
        }
        let along = d / len;
        let side = vec2(-along.y, along.x) * (ARROW_SIZE * 0.45);
        let tip = b - along * gap;
        let back = tip - along * ARROW_SIZE;
        let Ok(i) = u32::try_from(self.0.vertices.len()) else { return };
        for p in [tip, back + side, back - side] {
            self.0.colored_vertex(p, c);
        }
        self.0.add_triangle(i, i + 1, i + 2);
    }

    fn into_shape(self) -> egui::Shape {
        egui::Shape::mesh(self.0)
    }
}
