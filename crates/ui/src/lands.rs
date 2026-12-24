//! The map under the graph's dots: its lands and their coasts, the names over them, and the question asked
//! of it. Only painting: what is where comes from the engine ([`pyrite_engine::vault_map`]).
//!
//! **Names at every zoom.** From afar the biggest regions are named; closer, the smaller ones, then the parts
//! of each; closer still, the notes. One rule makes it: names are placed the biggest first, and one that
//! would cover another waits until there is room ([`Room`]).

use std::sync::Arc;

use egui::{Color32, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use pyrite_engine::atlas::coast::Land;
use pyrite_engine::atlas::place::ROOM;
use pyrite_engine::atlas::{Atlas, Named};
use pyrite_engine::graph_view::REGION_CLASSES;
use pyrite_engine::style::{ComputedStyle, Node};
use pyrite_engine::vault_map::Question;

use crate::look::{Look, tint};

/// The graph's node in the style tree when it is laid out by subject.
pub(crate) const MAP: Node<'static> = Node::with("graph", &["is-map"]);

/// Smallest name painted, in points.
const LEAST_NAME: f32 = 10.0;
/// A name takes at most this many times its region's radius across.
const NAME_WIDTH: f32 = 2.3;
/// The radius on screen from which a region shows its other words, and a part its name.
const TELLS_MORE: f32 = 55.0;
const TELLS_PARTS: f32 = 60.0;
/// The disc of a question: its radius at least, and for how spread the notes that answer are.
const DISC: f32 = 6.0 * ROOM;
const DISC_SPREAD: f32 = 1.8;
/// Points of the line of a coast this near on screen are one.
const COAST_STEP: f32 = 2.0;

/// The styles of the map, read once per frame.
pub(crate) struct MapStyles {
    pub regions: Vec<Arc<ComputedStyle>>,
    part: Arc<ComputedStyle>,
    question: Arc<ComputedStyle>,
    name: FontId,
    part_name: FontId,
    asked: FontId,
    halo: Color32,
}

impl MapStyles {
    pub(crate) fn read(look: &mut Look) -> MapStyles {
        let regions: Vec<_> = REGION_CLASSES.iter().map(|c| look.style(&[MAP, Node::with("region", c)])).collect();
        let part = look.style(&[MAP, Node::with("region", &["part"])]);
        let question = look.style(&[MAP, Node::new("question")]);
        let sea = look.style(&[MAP]);
        MapStyles {
            name: regions.first().map(|r| look.font(r)).unwrap_or_default(),
            part_name: look.font(&part),
            asked: look.font(&question),
            halo: tint(sea.background, &sea),
            regions,
            part,
            question,
        }
    }

    /// The ring around a note that answers the question.
    pub(crate) fn answer(&self) -> Stroke {
        Stroke::new(self.question.border_width.top.max(1.0), tint(self.question.border_color.top, &self.question))
    }
}

/// How the map lies on the screen.
#[derive(Clone, Copy)]
pub(crate) struct View {
    /// Where the graph is drawn.
    pub rect: Rect,
    /// The point of the map in its middle, and pixels per unit.
    pub center: Vec2,
    pub zoom: f32,
}

impl View {
    fn at(&self, (x, y): (f32, f32)) -> Pos2 {
        self.rect.center() + (vec2(x, y) - self.center) * self.zoom
    }

    fn sees(&self, bounds: Rect) -> bool {
        let on_screen =
            Rect::from_min_max(self.at((bounds.min.x, bounds.min.y)), self.at((bounds.max.x, bounds.max.y)));
        on_screen.intersects(self.rect)
    }
}

/// The box around each region's land, on the map.
pub(crate) fn bounds(map: &Atlas) -> Vec<Rect> {
    let around = |land: &Land| {
        let mut out = Rect::NOTHING;
        land.coasts.iter().flatten().for_each(|(x, y)| out.extend_with(pos2(*x, *y)));
        out
    };
    map.lands.iter().map(around).collect()
}

/// The lands in view and their coasts, `shown` (0 to 1) of their colour: one mesh, then the lines.
pub(crate) fn paint(painter: &egui::Painter, st: &MapStyles, map: &Atlas, bounds: &[Rect], view: View, shown: f32) {
    let mut mesh = egui::Mesh::default();
    let mut lines = Vec::new();
    for ((region, land), bounds) in map.regions.iter().zip(&map.lands).zip(bounds) {
        let Some(style) = st.regions.get(usize::from(region.hue)).filter(|_| view.sees(*bounds)) else { continue };
        let fill = tint(style.background, style).gamma_multiply(shown);
        for corners in &land.surface {
            let Ok(i) = u32::try_from(mesh.vertices.len()) else { break };
            corners.iter().for_each(|p| mesh.colored_vertex(view.at(*p), fill));
            mesh.add_triangle(i, i + 1, i + 2);
        }
        let coast = tint(style.border_color.top, style).gamma_multiply(shown);
        let stroke = Stroke::new(style.border_width.top.max(0.5), coast);
        lines.extend(land.coasts.iter().map(|line| egui::Shape::closed_line(thinned(line, view), stroke)));
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.extend(lines);
}

/// A coast on the screen, without the points too near for the eye.
fn thinned(line: &[(f32, f32)], view: View) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::new();
    for p in line {
        let p = view.at(*p);
        if out.last().is_none_or(|q| q.distance(p) >= COAST_STEP) {
            out.push(p);
        }
    }
    out
}

/// The room taken by what is written: a name goes where there is none.
#[derive(Default)]
pub(crate) struct Room(Vec<Rect>);

impl Room {
    /// Take `rect` if nothing is there.
    pub(crate) fn take(&mut self, rect: Rect) -> bool {
        let free = !self.0.iter().any(|r| r.intersects(rect));
        if free {
            self.0.push(rect);
        }
        free
    }
}

/// A name on the screen: its box, and its region, which a click on it shows whole.
pub(crate) type Spot = (Rect, usize);

/// The names of the regions, then of their parts, as the zoom leaves them room; where they are.
pub(crate) fn names(
    painter: &egui::Painter,
    st: &MapStyles,
    map: &Atlas,
    view: View,
    shown: f32,
    room: &mut Room,
) -> Vec<Spot> {
    let mut order: Vec<usize> = (0..map.regions.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(map.regions.get(*i).map_or(0, |r| r.named.notes)));
    let whole = map.notes.len().max(1) as f32;
    let halo = st.halo.gamma_multiply(shown);
    let mut placed: Vec<(Name, Rect)> = Vec::new();
    let mut spots = Vec::new();
    for i in order {
        let Some(region) = map.regions.get(i) else { continue };
        let Some(style) = st.regions.get(usize::from(region.hue)) else { continue };
        let radius = radius(&region.named) * view.zoom;
        let share = (region.named.notes as f32 / whole).sqrt();
        // Over a region that fills the view, its name would hide its notes.
        let near = 1.0 - 0.65 * ((radius / view.rect.width().max(1.0) - 0.35) * 4.0).clamp(0.0, 1.0);
        let ink = tint(style.color, style).gamma_multiply(shown * near);
        let font = FontId { size: st.name.size * (0.72 + share), ..st.name.clone() };
        let name = Name { named: &region.named, ink, font, width: radius * NAME_WIDTH };
        if let Some(rect) = name.first(painter, halo, view, room) {
            spots.push((rect, i));
            if radius > TELLS_MORE {
                placed.push((name, rect));
            }
        }
    }
    // Only then the other words: those of a big region don't take the place of a small one's name.
    for (name, rect) in placed {
        name.others(painter, halo, rect, room);
    }
    for region in &map.regions {
        for part in region.parts.iter().filter(|p| radius(p) * view.zoom > TELLS_PARTS) {
            let ink = st.regions.get(usize::from(region.hue)).map_or(Color32::GRAY, |s| tint(s.color, s));
            let ink = ink.gamma_multiply(shown * st.part.opacity);
            let width = radius(part) * view.zoom * NAME_WIDTH;
            Name { named: part, ink, font: st.part_name.clone(), width }.first(painter, halo, view, room);
        }
    }
    spots
}

/// About how far the notes of a region go from its middle.
fn radius(named: &Named) -> f32 {
    ROOM * 0.62 * (named.notes as f32).sqrt()
}

struct Name<'a> {
    named: &'a Named,
    ink: Color32,
    font: FontId,
    /// The room its region gives it across.
    width: f32,
}

impl Name<'_> {
    fn lay(&self, painter: &egui::Painter, text: String, size: f32) -> Arc<egui::Galley> {
        painter.layout_no_wrap(text, FontId { size, ..self.font.clone() }, self.ink)
    }

    /// Write its first word if it can be read and covers no other; its box.
    fn first(&self, painter: &egui::Painter, halo: Color32, view: View, room: &mut Room) -> Option<Rect> {
        let word = self.named.words.first()?;
        let at = view.at(self.named.middle);
        if !view.rect.expand(40.0).contains(at) {
            return None;
        }
        let mut galley = self.lay(painter, word.clone(), self.font.size);
        if galley.size().x > self.width {
            let size = (self.font.size * self.width / galley.size().x).max(LEAST_NAME);
            galley = self.lay(painter, word.clone(), size.floor());
        }
        let rect = Rect::from_center_size(at, galley.size());
        if !room.take(rect.expand(3.0)) {
            return None;
        }
        outlined(painter, rect.min, &galley, self.ink, halo);
        Some(rect)
    }

    /// Its other words, smaller, under the first (in `rect`), if there is room.
    fn others(&self, painter: &egui::Painter, halo: Color32, rect: Rect, room: &mut Room) {
        let others: Vec<&str> = self.named.words.iter().skip(1).map(String::as_str).collect();
        if others.is_empty() {
            return;
        }
        let more = self.lay(painter, others.join(" · "), (self.font.size * 0.6).max(LEAST_NAME));
        let below = Rect::from_min_size(pos2(rect.center().x - more.size().x / 2.0, rect.bottom()), more.size());
        // (The first word took a little more than its own height.)
        if more.size().x <= self.width * 1.2 && room.take(below.shrink(1.0).translate(vec2(0.0, 4.0))) {
            outlined(painter, below.min, &more, self.ink.gamma_multiply(0.85), halo);
        }
    }
}

/// A text over a halo of what is behind, which keeps it readable on dots and lines.
fn outlined(painter: &egui::Painter, at: Pos2, galley: &Arc<egui::Galley>, ink: Color32, halo: Color32) {
    let halo = halo.gamma_multiply(0.8);
    for (dx, dy) in crate::graph::HALO {
        painter.galley_with_override_text_color(at + vec2(dx, dy) * 1.5, Arc::clone(galley), halo);
    }
    painter.galley_with_override_text_color(at, Arc::clone(galley), ink);
}

/// The disc around where a question belongs, fading out: under the dots.
pub(crate) fn disc(painter: &egui::Painter, st: &MapStyles, question: &Question, view: View) {
    const TURNS: u32 = 64;
    const RINGS: u32 = 10;
    let center = view.at(question.spot.at);
    let radius = (question.spot.around * DISC_SPREAD).max(DISC) * view.zoom;
    let color = tint(st.question.background, &st.question);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    for ring in 1..=RINGS {
        let t = ring as f32 / RINGS as f32;
        let faded = color.gamma_multiply((1.0 - t * t) * (1.0 - t * t));
        for turn in 0..TURNS {
            let a = turn as f32 / TURNS as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(center + vec2(a.cos(), a.sin()) * radius * t, faded);
        }
    }
    // Vertex `turn` of ring `ring` (from 1), after the one in the middle.
    let at = |ring: u32, turn: u32| 1 + (ring - 1) * TURNS + turn % TURNS;
    for turn in 0..TURNS {
        mesh.add_triangle(0, at(1, turn), at(1, turn + 1));
        for ring in 1..RINGS {
            mesh.add_triangle(at(ring, turn), at(ring + 1, turn), at(ring + 1, turn + 1));
            mesh.add_triangle(at(ring, turn), at(ring + 1, turn + 1), at(ring, turn + 1));
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The place itself and the question's words, over everything.
pub(crate) fn asked(painter: &egui::Painter, st: &MapStyles, question: &Question, view: View, room: &mut Room) {
    let at = view.at(question.spot.at);
    let line = st.answer();
    painter.circle_stroke(at, 7.0, line);
    painter.circle_filled(at, 2.0, line.color);
    let words: String = question.text.chars().take(60).collect();
    let ink = tint(st.question.color, &st.question);
    let galley = painter.layout_no_wrap(words, st.asked.clone(), ink);
    let rect = Rect::from_min_size(at - vec2(galley.size().x / 2.0, galley.size().y + 12.0), galley.size());
    room.take(rect);
    outlined(painter, rect.min, &galley, ink, st.halo);
}
