//! The graph's time-lapse (`graph.timelapse`): the vault grows again on screen, note after
//! note, in the order they were made ([`graph_view::timeline`]). Each dot is born out of the
//! linked note it grew from, with a little overshoot and a ring of light; its lines grow
//! toward it; the date runs at the bottom, over a bar to scrub through the film. Thin: the
//! order and the dates come from the engine; this is only the motion.

use egui::{Rect, Sense, Stroke, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::clock::{self, DateTime};
use pyrite_engine::graph_view::{self, GraphData, Layout, NodeKind, Timeline};
use pyrite_engine::style::{Node, State};
use pyrite_i18n::tr;

use crate::look::{Look, color, paint_box, tint};

/// Seconds a dot takes to glide from its parent to its place.
const GLIDE: f32 = 0.9;
/// Seconds of a dot's pop (it overshoots, then settles).
const POP: f32 = 0.5;
/// Seconds a newborn dot glows.
const GLOW: f32 = 1.4;
/// Seconds a line takes to grow.
const GROW: f32 = 0.6;
/// Seconds the finished picture stays before the film ends by itself.
const HOLD: f32 = 3.0;
/// Pixels the bar takes at the bottom of the graph (the view fits the graph above it).
pub const BAR_ROOM: f32 = 120.0;

/// A film being played.
pub struct Film {
    timeline: Timeline,
    /// Its length, in seconds.
    length: f32,
    /// Where it is, in seconds.
    pub t: f32,
    pub playing: bool,
    /// `timeline.appear` of the dots in order, and how many notes are out by then.
    appear_sorted: Vec<f32>,
    notes_by: Vec<usize>,
}

/// One frame of the film: where each born dot is (graph units), how big (1 = its size), how
/// much it glows (0 to 1); how much of each line has grown (0 to 1) and whether it grows from
/// its first end.
pub struct Frame {
    pub pos: Vec<Option<Vec2>>,
    pub scale: Vec<f32>,
    pub glow: Vec<f32>,
    pub links: Vec<(f32, bool)>,
}

/// What the film's bar asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilmAsk {
    Toggle,
    /// Go to this point (0 to 1).
    Seek(f32),
    Close,
}

fn ease_out_cubic(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Overshoots a little past 1, then comes back.
fn ease_out_back(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let c = 1.70158;
    1.0 + (c + 1.0) * (x - 1.0).powi(3) + c * (x - 1.0).powi(2)
}

impl Film {
    /// A film of `data` (its dates read by the engine), playing from the start.
    pub fn new(s: &Session, data: &GraphData) -> Film {
        let born = pyrite_engine::cmd::graph::births(s, data);
        let timeline = graph_view::timeline(data, &born);
        let n = data.nodes.len() as f32;
        let length = (6.0 + 0.05 * n).clamp(8.0, 40.0);
        let mut notes = 0usize;
        let mut appear_sorted = Vec::with_capacity(timeline.order.len());
        let mut notes_by = Vec::with_capacity(timeline.order.len());
        for &i in &timeline.order {
            appear_sorted.push(timeline.appear.get(i as usize).copied().unwrap_or(0.0));
            if data.nodes.get(i as usize).is_some_and(|n| n.kind == NodeKind::Note) {
                notes += 1;
            }
            notes_by.push(notes);
        }
        Film { timeline, length, t: 0.0, playing: true, appear_sorted, notes_by }
    }

    /// How far it is, 0 to 1.
    pub fn progress(&self) -> f32 {
        (self.t / self.length).clamp(0.0, 1.0)
    }

    /// Move on by `dt` seconds while playing. Whether the film is over (held long enough).
    pub fn advance(&mut self, dt: f32) -> bool {
        if self.playing {
            self.t = (self.t + dt).min(self.length + HOLD);
        }
        self.playing && self.t >= self.length + HOLD
    }

    pub fn seek(&mut self, at: f32) {
        self.t = at.clamp(0.0, 1.0) * self.length;
    }

    /// When dot `i` is born, in seconds.
    fn birth(&self, i: usize) -> f32 {
        self.timeline.appear.get(i).copied().unwrap_or(0.0) * self.length
    }

    /// The dots out so far, and the last one's date.
    fn shown(&self) -> (usize, Option<i64>) {
        let p = self.progress();
        let k = self.appear_sorted.partition_point(|&a| a <= p);
        let notes = k.checked_sub(1).and_then(|k| self.notes_by.get(k)).copied().unwrap_or(0);
        let date = k
            .checked_sub(1)
            .and_then(|k| self.timeline.order.get(k))
            .and_then(|&i| self.timeline.born.get(i as usize).copied().flatten());
        (notes, date)
    }

    /// The picture at this point of the film, on the settled `layout`.
    pub fn frame(&self, data: &GraphData, layout: &Layout) -> Frame {
        let n = data.nodes.len();
        let at = |i: usize| -> Option<Vec2> { Some(vec2(*layout.x.get(i)?, *layout.y.get(i)?)) };
        let mut pos = vec![None; n];
        let mut scale = vec![0.0; n];
        let mut glow = vec![0.0; n];
        for i in 0..n {
            let age = self.t - self.birth(i);
            if age < 0.0 {
                continue;
            }
            let Some(end) = at(i) else { continue };
            let start = self.timeline.parent.get(i).copied().flatten().and_then(|p| at(p as usize)).unwrap_or(end);
            let p = start + (end - start) * ease_out_cubic(age / GLIDE);
            if let (Some(slot), Some(sc), Some(g)) = (pos.get_mut(i), scale.get_mut(i), glow.get_mut(i)) {
                *slot = Some(p);
                *sc = ease_out_back(age / POP);
                *g = 1.0 - (age / GLOW).clamp(0.0, 1.0);
            }
        }
        let links = data
            .links
            .iter()
            .map(|&(a, b)| {
                let (ta, tb) = (self.birth(a as usize), self.birth(b as usize));
                let age = self.t - ta.max(tb);
                (if age < 0.0 { 0.0 } else { ease_out_cubic(age / GROW) }, ta <= tb)
            })
            .collect();
        Frame { pos, scale, glow, links }
    }
}

/// The film's bar, at the bottom of the graph `r`: play or pause, the date, the notes so
/// far, a bar to scrub, close.
pub fn overlay(ui: &mut egui::Ui, look: &mut Look, r: Rect, film: &Film) -> Option<FilmAsk> {
    let frame_style = look.style(&[Node::new("palette")]);
    let accent_style = look.style(&[crate::graph::GRAPH, Node::with("link", &["is-active"])]);
    let accent = tint(accent_style.border_color.top, &accent_style);
    let text_style = look.style(&[]);
    let text = tint(text_style.color, &text_style);
    let hint = look.style(&[Node::new("palette"), Node::with("span", &["location"])]);
    let w = 460.0f32.min(r.width() - 24.0).max(120.0);
    let h = 84.0;
    let area = Rect::from_min_size(pos2(r.center().x - w / 2.0, r.bottom() - h - 18.0), vec2(w, h));
    let mut ask = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        let shown = crate::look::frame(&frame_style).show(ui, |ui| {
            let inner = w - frame_style.padding.left - frame_style.padding.right;
            ui.set_width(inner);
            let (notes, date) = film.shown();
            ui.horizontal(|ui| {
                let icon = if film.playing { "pause" } else { "play" };
                let tip = if film.playing { tr("Pause (Space)") } else { tr("Play (Space)") };
                if icon_button(ui, look, icon, tip).clicked() {
                    ask = Some(FilmAsk::Toggle);
                }
                let mut big = look.font(&text_style);
                big.size *= 1.5;
                let when = date.map_or_else(String::new, |d| clock::format("MMMM YYYY", &DateTime::from_unix(d)));
                ui.label(egui::RichText::new(when).font(big).color(text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, look, "x", tr("Stop the time-lapse")).clicked() {
                        ask = Some(FilmAsk::Close);
                    }
                    let label =
                        pyrite_i18n::fill(pyrite_i18n::trn("{n} note", "{n} notes", notes as u64), &[("n", &notes)]);
                    ui.label(egui::RichText::new(label).font(look.font(&hint)).color(color(hint.color)));
                });
            });
            // The bar: what has played in the accent colour; click or drag to go there.
            let (bar, resp) = ui.allocate_exact_size(vec2(inner, 14.0), Sense::click_and_drag());
            let track = Rect::from_center_size(bar.center(), vec2(bar.width(), 4.0));
            ui.painter().rect_filled(track, 2.0, accent.gamma_multiply(0.25));
            let done =
                Rect::from_min_max(track.min, pos2(track.left() + track.width() * film.progress(), track.bottom()));
            ui.painter().rect_filled(done, 2.0, accent);
            ui.painter().circle_filled(pos2(done.right(), track.center().y), 5.0, accent);
            if let Some(p) = resp.interact_pointer_pos()
                && (resp.clicked() || resp.dragged())
            {
                ask = Some(FilmAsk::Seek(((p.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0)));
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, tr("Time-lapse position")));
        });
        crate::look::paint_borders(ui.painter(), shown.response.rect, &frame_style);
    });
    ask
}

/// A small icon button styled like the toolbar's.
fn icon_button(ui: &mut egui::Ui, look: &mut Look, icon: &str, tip: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y + 4.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let style = look.style(&[Node::new("toolbar"), Node::new("button").state(state)]);
    paint_box(ui.painter(), rect, &style);
    crate::icons::paint(icon, ui.painter(), rect.shrink(5.0), tint(style.color, &style));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    resp.on_hover_text(tip)
}

/// A newborn dot's light: a soft disc and a ring that widens as it fades.
pub fn paint_glow(painter: &egui::Painter, p: egui::Pos2, radius: f32, glow: f32, c: egui::Color32) {
    if glow <= 0.0 {
        return;
    }
    let spread = 1.0 - glow;
    painter.circle_filled(p, radius * (1.6 + 1.4 * spread), c.gamma_multiply(0.22 * glow));
    painter.circle_stroke(p, radius * (1.2 + 3.5 * spread), Stroke::new(1.5, c.gamma_multiply(0.7 * glow)));
}
