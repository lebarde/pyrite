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
//! Laid out by subject (`graph.openMap`, `M` over the graph), the dots lie on the vault's map
//! (`crate::lands`) and stay there: a dot dragged would no longer say what its note does, so a drag
//! moves the view. The dots glide from one layout to the other, so that the eye follows them.
//!
//! Without a vault, the view shows what it will be: a constellation drawn in code, and a
//! button to open a vault.

use pyrite_engine::atlas::Atlas;
use pyrite_engine::graph_view::settings::{self, ColorGroup, GraphLayout, GraphSettings};
use pyrite_engine::vault_map;
use pyrite_i18n::tr;
use std::sync::Arc;

use egui::{Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::graph_view::{self, GraphData, GraphLook, GraphQuery, Layout, NodeKind};
use pyrite_engine::style::{ComputedStyle, Node, State};
use serde_json::{Value, json};

use crate::lands::{self, MapStyles};
use crate::lines::LineBatch;
use crate::look::{Look, color, paint_box, tint};

/// The graph's node in the style tree.
pub const GRAPH: Node<'static> = Node::new("graph");

/// What the graph view asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphAsk {
    /// Open a note (its vault path), in a new tab if asked.
    Open(String, bool),
    /// Follow a link to a missing note (it creates it), in a new tab if asked.
    Follow(String, bool),
    /// Run a command (the filters).
    Run(&'static str, Value),
    /// A note's context menu asked for something (on this vault path).
    Note(crate::menu::NoteAsk, String),
    /// Choose a vault (the view has none to show).
    OpenVault,
}

/// A model reading this many notes or fewer (an edit) isn't worth a word at the foot of the map.
const FEW_NOTES: usize = 20;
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
/// Lines put in triangles by one thread: fewer wouldn't be worth starting it.
const LINES_AT_ONCE: usize = 12_000;
/// Seconds the dots take from one layout to the other.
const GLIDE: f32 = 0.8;
/// On the map the dots are close together: their labels wait for this much more zoom.
const MAP_LABELS: f32 = 1.1;
/// Seconds without a letter typed before the map answers.
const ASK_PAUSE: f64 = 0.3;
/// The filters' panel, over the graph's top right corner: its width, and its margin from the
/// graph's edges.
const CONTROLS_WIDTH: f32 = 210.0;
const CONTROLS_MARGIN: f32 = 12.0;
/// What the settings' sections leave of the panel's height for the rest.
const CONTROLS_ROOM: f32 = 250.0;
/// The least height the settings' sections get.
const SETTINGS_MIN: f32 = 80.0;

/// The question's field.
const QUESTION: &str = "graph-question";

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
    /// The map the dots lie on, when they are laid out by subject.
    map: Option<OnMap>,
    /// The dots on their way to another layout.
    glide: Option<Glide>,
    /// How far along the map being drawn is, 0 to 1 (the window says).
    pub drawing: Option<f32>,
    /// The question's field, and when it changed if it wasn't asked yet.
    asking: (String, Option<f64>),
    /// The question's field takes the keyboard once it shows.
    focus_question: bool,
}

/// [`OnMap::version`] once the dots are others than those it was made for.
const REBUILT: u64 = u64::MAX;

/// The map under the dots.
struct OnMap {
    map: Arc<Atlas>,
    /// The session's number for it.
    version: u64,
    /// The box around each region's land.
    bounds: Vec<Rect>,
    /// Each dot's region's colour.
    hues: Vec<Option<u8>>,
    /// The regions' names as last painted.
    names: Vec<lands::Spot>,
    /// The question the view last went to, and which dots answer it.
    seen: Option<String>,
    answers: Vec<bool>,
}

/// The dots going from where they were to where they are to be.
struct Glide {
    from: Vec<(f32, f32)>,
    to: Vec<(f32, f32)>,
    /// 0 at the start, 1 there.
    at: f32,
    /// The lands come into view meanwhile: the dots were laid out by their links.
    unveils: bool,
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
            map: None,
            glide: None,
            drawing: None,
            asking: (String::new(), None),
            focus_question: false,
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
    fn read(look: &mut Look, on_map: bool) -> Self {
        let graph = if on_map { lands::MAP } else { GRAPH };
        Styles {
            graph: look.style(&[graph]),
            link: look.style(&[graph, Node::new("link")]),
            link_active: look.style(&[graph, Node::with("link", &["is-active"])]),
            nodes: graph_view::NODE_CLASSES.iter().map(|c| look.style(&[graph, Node::with("node", c)])).collect(),
            hover: look.style(&[graph, Node::new("node").state(State::HOVER)]),
        }
    }

    fn node(&self, n: &graph_view::GraphNode, current: bool) -> Option<&Arc<ComputedStyle>> {
        self.nodes.get(graph_view::node_look(n, current)).or(self.nodes.first())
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
    /// The map's styles, when the dots lie on it.
    map: Option<&'a MapStyles>,
    /// The dots that answer the question asked of the map.
    answers: &'a [bool],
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

    /// Whether the dots are still moving.
    pub fn moving(&self) -> bool {
        !self.layout.settled() || self.glide.is_some()
    }

    /// Whether they lie on the vault's map.
    pub fn on_map(&self) -> bool {
        self.map.is_some()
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
        self.follow_map(s);
        let forces = s.options.graph.forces();
        if self.layout.forces != forces {
            self.layout.forces = forces;
            if self.map.is_none() {
                self.layout.reheat(REHEAT);
            }
        }
    }

    /// Lay the dots on the vault's map, or take them off it, as the setting says; again when either
    /// changed.
    fn follow_map(&mut self, s: &Session) {
        let wanted = !self.side && s.options.graph.layout == GraphLayout::Subjects;
        let map = if wanted { vault_map::shown(s) } else { None };
        let Some(map) = map else {
            if self.map.take().is_some() {
                // The links take over, from where the dots are.
                self.glide = None;
                self.layout.reheat(1.0);
                self.follow = true;
            }
            return;
        };
        let version = s.vault_map.version;
        let dots = self.data.nodes.len();
        if self.map.as_ref().is_some_and(|m| m.version == version && m.hues.len() == dots) {
            return;
        }
        let goal = graph_view::on_map(&self.data, &map);
        let to: Vec<(f32, f32)> = goal.x.iter().copied().zip(goal.y.iter().copied()).collect();
        let from: Vec<(f32, f32)> = self.layout.x.iter().copied().zip(self.layout.y.iter().copied()).collect();
        // The filters changed the dots: they are at once where the map has them.
        let is_first = self.map.is_none();
        let same_dots = self.map.as_ref().is_none_or(|m| m.version != REBUILT) && from.len() == dots;
        let forces = self.layout.forces;
        self.layout = goal;
        self.layout.forces = forces;
        self.glide = None;
        if same_dots && from != to && self.key.is_some() {
            self.glide = Some(Glide { from, to, at: 0.0, unveils: is_first });
            self.glide_on(0.0);
        }
        let hue = |r: Option<u16>| map.regions.get(usize::from(r?)).map(|r| r.hue);
        let hues = graph_view::regions(&self.data, &map).into_iter().map(hue).collect();
        let seen = self.map.take().and_then(|m| m.seen);
        let answers = answers(&self.data, s);
        self.map = Some(OnMap { bounds: lands::bounds(&map), version, hues, names: Vec::new(), seen, answers, map });
        self.follow |= is_first;
    }

    /// Move the dots on by `dt` seconds towards their layout; whether they are still going.
    fn glide_on(&mut self, dt: f32) -> bool {
        let Some(g) = &mut self.glide else { return false };
        g.at = (g.at + dt / GLIDE).min(1.0);
        let t = g.at * g.at * (3.0 - 2.0 * g.at);
        let step = |a: &(f32, f32), b: &(f32, f32)| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        (self.layout.x, self.layout.y) = g.from.iter().zip(&g.to).map(|(a, b)| step(a, b)).unzip();
        if g.at >= 1.0 {
            self.glide = None;
        }
        self.glide.is_some()
    }

    /// How much of the map shows while the dots come to it.
    fn lands_shown(&self) -> f32 {
        self.glide.as_ref().filter(|g| g.unveils).map_or(1.0, |g| g.at)
    }

    /// The view goes to the question asked last, once.
    fn go_to_question(&mut self, s: &Session, r: Rect) {
        let Some(m) = &mut self.map else { return };
        let text = s.vault_map.question.as_ref().map(|q| q.text.clone());
        if m.seen == text {
            return;
        }
        m.seen = text;
        m.answers = answers(&self.data, s);
        let Some(q) = &s.vault_map.question else { return };
        let at = vec2(q.spot.at.0, q.spot.at.1);
        if !r.shrink(80.0).contains(r.center() + (at - self.center) * self.zoom) {
            self.center = at;
            self.follow = false;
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
        // (The dots are others: the map is asked again where they go.)
        if let Some(m) = &mut self.map {
            m.version = REBUILT;
        }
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
            crate::panels::hint(ui, look, crate::shell::BACKLINKS, tr("Open a note of a vault"));
            return None;
        }
        self.show_graph(ui, look, s)
    }

    /// The dot under the pointer; a note's shows its page preview.
    fn point(&mut self, ui: &egui::Ui, r: Rect, sizes: &[f32], pointer: Option<Pos2>) {
        if self.drag.is_some() {
            return;
        }
        self.hover = pointer.and_then(|p| self.hit(r, sizes, p));
        if let Some((i, p)) = self.hover.zip(pointer)
            && let Some(n) = self.data.nodes.get(i).filter(|n| n.kind == NodeKind::Note)
        {
            let around = egui::Rect::from_center_size(p, egui::vec2(24.0, 24.0));
            crate::preview::hovering(ui.ctx(), n.id.clone(), around, "graph");
        }
    }

    /// A drag: from a dot, it follows the pointer and the others settle around it; from the
    /// ground, the view moves.
    fn drag(&mut self, ui: &egui::Ui, resp: &egui::Response, r: Rect, sizes: &[f32], filming: bool) {
        if resp.drag_started() && !filming {
            // The dot where the button went down: egui calls it a drag only once the pointer
            // has moved a few points, often off a small dot by then (owner's bug, 2026-12-14).
            let origin = ui.input(|i| i.pointer.press_origin());
            let under = origin.map_or(self.hover, |p| self.hit(r, sizes, p));
            // (On the map a dot's place says what its note does: it isn't one's to change.)
            self.drag = Some(under.filter(|_| self.map.is_none()).map_or(Drag::Pan, Drag::Node));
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
    }

    /// The wheel or two fingers zoom, the point under the pointer staying in place.
    fn wheel(&mut self, ui: &egui::Ui, r: Rect, pointer: Option<Pos2>) {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = (scroll * 0.0015).exp() * pinch;
        if (factor - 1.0).abs() > 1e-4
            && let Some(p) = pointer
        {
            self.zoom_goal = None;
            let before = self.to_graph(r, p);
            self.zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
            let after = self.to_graph(r, p);
            self.center += before - after;
            self.follow = false;
        }
    }

    /// A click on a dot opens its note, or follows it to one not written yet; a double click on
    /// the ground shows the whole graph again.
    fn clicked(&mut self, resp: &egui::Response) -> Option<GraphAsk> {
        if resp.double_clicked() && self.hover.is_none() {
            self.follow = true;
            return None;
        }
        let new_tab = crate::shell::opens(resp)?;
        if self.hover.is_none() {
            self.show_region(resp.interact_pointer_pos()?);
        }
        let n = self.hover.and_then(|i| self.data.nodes.get(i))?;
        match n.kind {
            NodeKind::Note => Some(GraphAsk::Open(n.id.clone(), new_tab)),
            NodeKind::Unresolved => Some(GraphAsk::Follow(n.id.clone(), new_tab)),
            NodeKind::Tag => None,
        }
    }

    /// A click on a region's name shows the region whole.
    fn show_region(&mut self, p: Pos2) {
        let Some(m) = &self.map else { return };
        let named = m.names.iter().find(|(rect, _)| rect.contains(p));
        let Some(land) = named.and_then(|(_, i)| m.bounds.get(*i)).filter(|b| b.is_positive()) else { return };
        let zoom = (self.rect.width() / land.width()).min(self.rect.height() / land.height()) * 0.8;
        self.center = land.center().to_vec2();
        self.zoom_goal = Some(zoom.clamp(ZOOM.0, ZOOM.1));
        self.follow = false;
    }

    fn show_graph(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<GraphAsk> {
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
        self.sync(s);
        if !self.side {
            self.zoom_asked(s);
            self.film_asked(s);
        }
        let filming = self.film.is_some();
        let map_styles = self.map.is_some().then(|| MapStyles::read(look));
        let st = Styles::read(look, map_styles.is_some());
        let r = ui.available_rect_before_wrap();
        self.rect = r;
        self.go_to_question(s, r);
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

        let pointer = if filming { None } else { resp.hover_pos() };
        self.point(ui, r, &base, pointer);
        self.drag(ui, &resp, r, &base, filming);
        if resp.hovered() {
            self.wheel(ui, r, pointer);
        }
        if resp.secondary_clicked() {
            self.menu = self.hover;
        }
        let mut menu_ask = None;
        crate::menu::show(egui::Popup::context_menu(&resp), |ui| menu_ask = self.context_menu(ui, look, s));
        let ask = self.clicked(&resp);

        self.advance(ui, r, filming, dt);
        let mut font = look.font(&st.graph);
        font.size = (font.size * self.zoom.sqrt().clamp(0.8, 1.6)).clamp(6.0, 40.0);
        let frame = self.film_frame(ui, dt);
        let scene = self.scene(r, &st, map_styles.as_ref(), &base, current_i, frame.as_ref(), s);
        let names = self.paint(&painter, &scene, font, s);
        if let Some(m) = &mut self.map {
            m.names = names;
        }
        self.paint_progress(&painter, look, r, s);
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
        if self.glide_on(dt) {
            ui.ctx().request_repaint();
        }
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
                crate::menu::note(ui, look, s, &n.label, Some(&n.id)).map(|a| GraphAsk::Note(a, n.id.clone()))
            }
            Some(n) => {
                let icon = if n.kind == NodeKind::Tag { "hash" } else { "file-text" };
                crate::menu::title(ui, look, icon, &n.label);
                if n.kind == NodeKind::Unresolved {
                    ui.separator();
                    if crate::menu::item(ui, look, "new", tr("Create this note"), "", &[], true).clicked() {
                        ui.close();
                        return Some(GraphAsk::Follow(n.id.clone(), false));
                    }
                }
                None
            }
            None => {
                let mut ask = None;
                for id in BACKGROUND_MENU {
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

    /// What this frame's picture is painted from.
    fn scene<'a>(
        &'a self,
        r: Rect,
        st: &'a Styles,
        map: Option<&'a MapStyles>,
        base: &'a [f32],
        current: Option<usize>,
        film: Option<&'a crate::film::Frame>,
        s: &'a Session,
    ) -> Scene<'a> {
        let near = self.near_focus();
        let dim = 1.0 - (1.0 - DIM) * self.focus;
        let answers = self.map.as_ref().map_or(&[][..], |m| &m.answers);
        Scene { r, st, base, current, film, settings: &s.options.graph, map, answers, near, dim, view: r.expand(40.0) }
    }

    /// The picture; where the regions' names are.
    fn paint(&self, painter: &egui::Painter, scene: &Scene, font: egui::FontId, s: &Session) -> Vec<lands::Spot> {
        let on_map = self.map.as_ref().zip(scene.map);
        let view = lands::View { rect: scene.r, center: self.center, zoom: self.zoom };
        let question = s.vault_map.question.as_ref();
        if let Some((m, st)) = on_map {
            lands::paint(painter, st, &m.map, &m.bounds, view, self.lands_shown());
            if let Some(q) = question {
                lands::disc(painter, st, q, view);
            }
        }
        self.paint_lines(painter, scene);
        let mut labels = self.paint_dots(painter, scene);
        let mut names = Vec::new();
        if let Some((m, st)) = on_map {
            let mut room = lands::Room::default();
            if let Some(q) = question {
                lands::asked(painter, st, q, view, &mut room);
            }
            names = lands::names(painter, st, &m.map, view, self.lands_shown(), &mut room);
            // The dots stand close together: a label that would cover another waits for more zoom.
            labels.sort_by(|a, b| {
                (b.hovered, b.alpha).partial_cmp(&(a.hovered, a.alpha)).unwrap_or(std::cmp::Ordering::Equal)
            });
            labels.retain(|l| {
                let size = painter.layout_no_wrap(l.text.to_string(), font.clone(), egui::Color32::WHITE).size();
                room.take(Rect::from_min_size(l.at - vec2(size.x / 2.0, 0.0), size)) || l.hovered
            });
        }
        paint_labels(painter, scene.st, font, labels);
        names
    }

    /// A word at the foot of the graph while its map is drawn, or why there is none.
    fn paint_progress(&self, painter: &egui::Painter, look: &mut Look, r: Rect, s: &Session) {
        if self.side || s.options.graph.layout != GraphLayout::Subjects {
            return;
        }
        let text = match (self.drawing, vault_map::refused(s)) {
            (_, Some(reason)) => tr(reason).to_string(),
            (Some(at), _) if self.map.is_none() => {
                let percent = (at * 100.0).round();
                pyrite_i18n::fill(tr("Drawing the map… {n} %"), &[("n", &percent)])
            }
            _ => match s.embeddings.reading.filter(|(_, all)| *all > FEW_NOTES) {
                Some((done, all)) => {
                    pyrite_i18n::fill(tr("The model reads the notes: {n} of {all}"), &[("n", &done), ("all", &all)])
                }
                None => return,
            },
        };
        let style = look.style(&[GRAPH]);
        let galley = painter.layout_no_wrap(text, look.font(&style), tint(style.color, &style));
        let at = pos2(r.center().x - galley.size().x / 2.0, r.bottom() - 28.0);
        painter.galley(at, galley, tint(style.color, &style));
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
    /// What is the same for every link (each dot's place on the screen, the two kinds of
    /// line's width and colour) is worked out once, not twice per link.
    fn paint_lines(&self, painter: &egui::Painter, scene: &Scene) {
        let Scene { st, film, settings, .. } = *scene;
        let focused = self.focused;
        let width =
            |s: &ComputedStyle| (s.border_width.top * settings.link_width * self.zoom.sqrt().clamp(0.5, 2.0)).max(0.5);
        let plain = tint(st.link.border_color.top, &st.link);
        // Out of the focus, lines dim; the lit ones fade in with it.
        let plain_shown = if focused.is_some() { plain.gamma_multiply(scene.dim) } else { plain };
        let lit = lerp_color(plain, tint(st.link_active.border_color.top, &st.link_active), self.focus);
        let (plain_width, lit_width) = (width(&st.link), width(&st.link_active));
        let arrows = settings.arrows && self.zoom >= ARROW_ZOOM;
        let dots: Vec<Option<Pos2>> = (0..self.data.nodes.len()).map(|i| self.dot_at(scene, i)).collect();
        // Each part of the lines by a core: they are half of a big graph's frame.
        let parts: Vec<usize> = (0..self.data.links.len()).step_by(LINES_AT_ONCE).collect();
        let batch = |from: &usize| {
            let links = self.data.links.iter().enumerate().skip(*from).take(LINES_AT_ONCE);
            let mut lines = LineBatch::with_room(links.len());
            for (k, &(a, b)) in links {
                let (a, b) = (a as usize, b as usize);
                let (Some(&Some(mut pa)), Some(&Some(mut pb))) = (dots.get(a), dots.get(b)) else { continue };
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
                let (c, w) = if active { (lit, lit_width) } else { (plain_shown, plain_width) };
                lines.add(pa, pb, w, c);
                if arrows && film.is_none() {
                    let way = self.data.ways.get(k).copied().unwrap_or(0);
                    if way & graph_view::FORWARD != 0 {
                        arrow_head(&mut lines, pa, pb, self.radius_of(scene, b), c);
                    }
                    if way & graph_view::BACKWARD != 0 {
                        arrow_head(&mut lines, pb, pa, self.radius_of(scene, a), c);
                    }
                }
            }
            lines.into_shape()
        };
        painter.extend(pyrite_engine::parallel::map_from(&parts, 2, &batch));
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
            if n.color.is_none()
                && !is_current
                && !hovered
                && let Some(c) = self.region_ink(scene, i)
            {
                fill = c;
            }
            let answers = scene.answers.get(i) == Some(&true);
            if self.focused.is_some() && !scene.lit(i) {
                fill = fill.gamma_multiply(scene.dim);
            }
            if s.border_width.top > 0.0 {
                let ring = tint(s.border_color.top, s);
                painter.circle_filled(p, radius + s.border_width.top, ring);
            }
            crate::film::paint_glow(painter, p, radius, glow, tint(st.link_active.border_color.top, &st.link_active));
            painter.circle_filled(p, radius, fill);
            if let Some(st) = scene.map.filter(|_| answers) {
                painter.circle_stroke(p, radius + 2.5, st.answer());
            }
            let alpha = self.label_alpha(scene, i, n.degree, hovered || is_current || answers, glow);
            if alpha > 0.02 {
                labels.push(Label { at: p + vec2(0.0, radius + 2.0), text: n.label.as_str(), alpha, hovered });
            }
        }
        labels
    }

    /// On the map, a note's dot has its region's colour (a colour group's goes first); one alone in its kind,
    /// the theme's.
    fn region_ink(&self, scene: &Scene, i: usize) -> Option<egui::Color32> {
        if self.data.nodes.get(i)?.kind != NodeKind::Note {
            return None;
        }
        let (m, st) = self.map.as_ref().zip(scene.map)?;
        let Some(hue) = m.hues.get(i).copied().flatten() else {
            return scene.st.nodes.first().map(|s| tint(s.background, s));
        };
        st.regions.get(usize::from(hue)).map(|s| tint(s.border_color.top, s))
    }

    /// How much a dot's label shows: more as the view comes closer, and for the dots of more
    /// links; fully on the open note and under the pointer (`marked`), with a dot's glow or the
    /// focus's light when they are stronger, and dimmed with the dots out of the focus.
    fn label_alpha(&self, scene: &Scene, i: usize, degree: u32, marked: bool, glow: f32) -> f32 {
        // (On the map, where the dots are close, the zoom alone counts.)
        let on_map = scene.map.is_some();
        let grown = if on_map { 1.0 } else { GraphLook::radius(1.0, degree) };
        let least = if on_map { LABEL_ZOOM + MAP_LABELS } else { LABEL_ZOOM };
        let alpha = ((self.zoom * grown - least + scene.settings.text_fade) / LABEL_FADE).clamp(0.0, 1.0);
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
                // (On the map the dots have their regions' colours, which are named on it.)
                NodeKind::Note if n.group > 0 && n.color.is_none() && self.map.is_none() => {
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

    /// Have the question's field take the keyboard (`map.search` without a question).
    pub(crate) fn focus_question(&mut self) {
        self.focus_question = true;
    }

    /// The question asked of the map: answered once typing pauses, or at once with Enter; emptied, it goes.
    fn question_field(&mut self, ui: &mut egui::Ui, s: &Session) -> Option<GraphAsk> {
        // Asked elsewhere (the palette, an agent): the field says it.
        let asked = s.vault_map.question.as_ref().map(|q| q.text.as_str());
        if let (None, Some(text)) = (self.asking.1, asked)
            && !ui.memory(|m| m.has_focus(egui::Id::new(QUESTION)))
        {
            self.asking.0 = text.to_string();
        }
        let edit = crate::mirror::field(egui::TextEdit::singleline(&mut self.asking.0));
        let field = ui.add(edit.id(egui::Id::new(QUESTION)).hint_text(tr("Ask the map…")));
        if std::mem::take(&mut self.focus_question) {
            field.request_focus();
        }
        let now = ui.input(|i| i.time);
        if field.changed() {
            self.asking.1 = Some(now);
        }
        let since = self.asking.1?;
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if now - since < ASK_PAUSE && !entered {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(ASK_PAUSE));
            return None;
        }
        self.asking.1 = None;
        Some(GraphAsk::Run("map.search", json!({"query": self.asking.0})))
    }

    /// The filters, over the top right corner of the graph: the commands they run.
    fn controls(&mut self, ui: &mut egui::Ui, look: &mut Look, r: Rect, s: &Session, local: bool) -> Option<GraphAsk> {
        let frame_style = look.style(&[Node::new("palette")]);
        let hint = look.style(&[Node::new("palette"), Node::with("span", &["location"])]);
        let view = s.tab.graph_view.as_ref()?;
        let q = &view.query;
        let id = if local { "graph.openLocal" } else { "graph.openGlobal" };
        let mut ask = None;
        // Room for two panels' width or more: the panel's own width. A narrower window (a
        // phone's) gives it the room there is, less the margins, so its names keep their words.
        let room = (r.width() - 2.0 * CONTROLS_MARGIN).max(60.0);
        let w = if room < 2.0 * CONTROLS_WIDTH { room } else { CONTROLS_WIDTH };
        let area = Rect::from_min_size(
            pos2(r.right() - w - CONTROLS_MARGIN, r.top() + CONTROLS_MARGIN),
            vec2(w, r.height() - 2.0 * CONTROLS_MARGIN),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let shown = crate::look::frame(&frame_style).show(ui, |ui| {
                ui.set_width(w - frame_style.padding.left - frame_style.padding.right);
                let hint_text =
                    |look: &Look, t: String| egui::RichText::new(t).font(look.font(&hint)).color(color(hint.color));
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
                ask = layout_row(ui, s).or(ask.take());
                if self.map.is_some() {
                    ask = self.question_field(ui, s).or(ask.take());
                }
                let edit =
                    crate::mirror::field(egui::TextEdit::singleline(&mut self.search)).hint_text(tr("Filter by path…"));
                if ui.add(edit).changed() {
                    ask = Some(GraphAsk::Run(id, json!({"search": self.search})));
                }
                for (label, key, on) in [
                    (tr("Tags"), "tags", q.tags),
                    (tr("Missing notes"), "unresolved", q.unresolved),
                    (tr("Orphans"), "orphans", q.orphans),
                ] {
                    if let Some(on) = switched(ui, look, label, on) {
                        ask = Some(GraphAsk::Run(id, json!({ key: on })));
                    }
                }
                if local {
                    let mut depth = q.depth;
                    let slider = egui::Slider::new(&mut depth, 1..=graph_view::MAX_DEPTH).text(tr("depth"));
                    if ui.add(slider).changed() {
                        ask = Some(GraphAsk::Run(id, json!({"depth": depth})));
                    }
                }
                ui.horizontal(|ui| {
                    // (The dots of the map don't unfold: they are where they are.)
                    if self.map.is_none()
                        && ui.button(tr("Replay")).on_hover_text(tr("Unfold the graph again")).clicked()
                    {
                        self.replay();
                    }
                    for id in ["graph.timelapse", "graph.zoomOut", "graph.zoomIn", "graph.zoomToFit"] {
                        if icon_button(ui, look, s, id).clicked() {
                            ask = Some(GraphAsk::Run(id, json!({})));
                        }
                    }
                });
                let room = (r.height() - CONTROLS_ROOM).max(SETTINGS_MIN);
                crate::kinetic::show(
                    ui,
                    egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]),
                    |ui| {
                        ask = groups_section(ui, s).or(ask.take());
                        ask = display_section(ui, look, s).or(ask.take());
                        if self.map.is_none() {
                            ask = forces_section(ui, s).or(ask.take());
                        }
                    },
                );
                let (n, l) = (self.data.nodes.len(), self.data.links.len());
                let more = if self.data.truncated { tr(" (truncated)") } else { "" };
                let counts = [("n", &n as &dyn std::fmt::Display), ("l", &l), ("more", &more)];
                ui.label(hint_text(look, pyrite_i18n::fill(tr("Dots: {n} · links: {l}{more}"), &counts)));
                // The colours' legend: a dot and what it stands for.
                let legend = self.legend();
                if !legend.is_empty() {
                    ui.separator();
                }
                let st = Styles::read(look, self.map.is_some());
                for (style, name) in legend {
                    ui.horizontal(|ui| {
                        let side = hint.font_size;
                        let (dot, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                        if let Some(ns) = st.nodes.get(style) {
                            ui.painter().circle_filled(dot.center(), side * 0.35, tint(ns.background, ns));
                        }
                        ui.add(egui::Label::new(hint_text(look, name)).truncate());
                    });
                }
            });
            crate::look::paint_borders(ui.painter(), shown.response.rect, &frame_style);
        });
        ask
    }
}

/// Which dots answer the question asked of the map (none when none was).
fn answers(data: &GraphData, s: &Session) -> Vec<bool> {
    let Some(q) = &s.vault_map.question else { return Vec::new() };
    data.nodes.iter().map(|n| q.near.iter().any(|(path, _)| *path == n.id)).collect()
}

/// By their links, or by what the notes say: the two ways to lay them out.
fn layout_row(ui: &mut egui::Ui, s: &Session) -> Option<GraphAsk> {
    let now = s.options.graph.layout;
    let refused = vault_map::refused(s);
    let mut ask = None;
    ui.horizontal(|ui| {
        for (label, layout) in [(tr("By links"), GraphLayout::Links), (tr("By subject"), GraphLayout::Subjects)] {
            let can = refused.is_none() || layout == GraphLayout::Links;
            let button = ui.add_enabled(can, egui::Button::selectable(now == layout, label));
            let button = button.on_disabled_hover_text(tr(refused.unwrap_or_default()));
            if button.clicked() && now != layout {
                ask = Some(GraphAsk::Run("graph.setLayout", json!({"layout": layout.as_str()})));
            }
        }
    });
    ask
}

/// A row with a switch at its end, showing `on`: what a click on it or on its name makes it.
fn switched(ui: &mut egui::Ui, look: &mut Look, label: &str, on: bool) -> Option<bool> {
    ui.horizontal(|ui| {
        let mut shown = on;
        let name = ui.add(egui::Label::new(label).sense(Sense::click()));
        let end = crate::mirror::toward_end(egui::Align::Center);
        let switch = ui.with_layout(end, |ui| crate::switch::switch(ui, look, &mut shown, label)).inner;
        (switch.changed() || name.clicked()).then_some(!on)
    })
    .inner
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
                let edit = crate::mirror::field(egui::TextEdit::singleline(&mut query))
                    .hint_text(tr("Search"))
                    .desired_width(room);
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
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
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

/// The commands of the background's menu.
const BACKGROUND_MENU: [&str; 7] = [
    "graph.toggleLayout",
    "map.search",
    "map.redraw",
    "graph.timelapse",
    "graph.zoomIn",
    "graph.zoomOut",
    "graph.zoomToFit",
];

/// Where a label's halo is drawn around it (eight copies, one point away).
pub(crate) const HALO: [(f32, f32); 8] =
    [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];

/// A small button with a command's icon (its label and shortcut on hover).
fn icon_button(ui: &mut egui::Ui, look: &mut Look, s: &Session, id: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let Some(spec) = s.registry().get(id) else { return ui.allocate_exact_size(vec2(side, side), Sense::hover()).1 };
    let button = crate::button::IconButton::new(Node::new("toolbar"), spec.icon, tr(spec.label), side);
    button.key(s.key_shown(spec)).inset(4.0).show(ui, look)
}

/// The graph view without a vault: what it will show, drawn in code (a constellation, not
/// clickable), and a button to open a vault.
fn no_vault(ui: &mut egui::Ui, look: &mut Look) -> Option<GraphAsk> {
    let r = ui.available_rect_before_wrap();
    ui.allocate_rect(r, Sense::hover());
    let graph = look.style(&[GRAPH]);
    let painter = ui.painter().with_clip_rect(r);
    paint_box(&painter, r, &graph);
    let side = r.width().min(r.height() * 0.62).clamp(80.0, 520.0);
    let art = Rect::from_center_size(pos2(r.center().x, r.top() + r.height() * 0.38), vec2(side, side * 0.62));
    constellation(&painter, look, art);
    let column = Rect::from_min_size(pos2(r.center().x - 210.0, art.bottom() + 24.0), vec2(420.0, 200.0)).intersect(r);
    let centred = egui::Layout::top_down(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(column).layout(centred), |ui| {
        let app = look.style(&[]);
        let mut big = look.font(&app);
        big.size *= 1.45;
        ui.label(egui::RichText::new(tr("Your knowledge, as a sky of stars")).font(big).color(look_text(look)));
        ui.add_space(6.0);
        let promise = tr(
            "Open a vault and every note becomes a star here, every link a line between two of them: a living map of what you know, to wander through by following its threads.",
        );
        ui.label(egui::RichText::new(promise).color(tint(graph.color, &graph)));
        ui.add_space(12.0);
        ui.button(tr("Open a vault…")).clicked().then_some(GraphAsk::OpenVault)
    })
    .inner
}

/// The dots of [`constellation`] on a unit square, each with its colour: an original, fixed
/// picture.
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

/// The lines between them.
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

/// A graph of no vault in `art`: the lines, then each dot in its group's colour, larger the
/// more lines reach it, over a soft halo.
fn constellation(painter: &egui::Painter, look: &mut Look, art: Rect) {
    let at = |x: f32, y: f32| pos2(art.left() + x * art.width(), art.top() + y * art.height());
    let line = look.style(&[GRAPH, Node::new("link")]);
    let stroke = Stroke::new(line.border_width.top.max(1.0), tint(line.border_color.top, &line));
    for (a, b) in LINES {
        let (Some(&(ax, ay, _)), Some(&(bx, by, _))) = (DOTS.get(a), DOTS.get(b)) else { continue };
        painter.line_segment([at(ax, ay), at(bx, by)], stroke);
    }
    for (i, &(x, y, group)) in DOTS.iter().enumerate() {
        let classes: &[&str] = match group {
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
        let radius = (st.padding.top.max(2.0) + degree.sqrt() * 1.6) * (art.width() / 420.0).clamp(0.6, 1.4);
        for k in [1.0, 2.0, 3.0] {
            painter.circle_filled(at(x, y), radius * (1.0 + 0.7 * k), fill.gamma_multiply(0.09 / k));
        }
        painter.circle_filled(at(x, y), radius, fill);
    }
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

/// An arrow head on the line from `a` to `b`, stopping `gap` short of `b` (its dot).
fn arrow_head(lines: &mut LineBatch, a: Pos2, b: Pos2, gap: f32, c: egui::Color32) {
    let d = b - a;
    let len = d.length();
    if !(len.is_finite() && len > gap + ARROW_SIZE) {
        return;
    }
    let along = d / len;
    let side = vec2(-along.y, along.x) * (ARROW_SIZE * 0.45);
    let tip = b - along * gap;
    let back = tip - along * ARROW_SIZE;
    lines.triangle([tip, back + side, back - side], c);
}
