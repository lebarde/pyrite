//! A base's map view (`bases.viewMap`): the notes with a place, as pins on a map of the world.
//! The map is bundled (`assets/map/world.bin`, Natural Earth's 1:50m countries and towns, public domain):
//! nothing is fetched (the owner's decision of 2026-11-22: offline by default). Web Mercator,
//! as map sites draw it; the land and borders are painted into a picture by
//! `pyrite_engine::raster` when the view settles (while it is dragged or zoomed, the last one
//! moves with it), the names and pins over it by egui, crisp at any zoom. Dragged to move,
//! wheel or pinch to zoom; a pin's click opens its note.

use std::f64::consts::PI;
use std::sync::OnceLock;

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use pyrite_engine::bases::run::Results;
use pyrite_engine::raster::{Path, Pixmap};
use pyrite_engine::style::{ComputedStyle, Node};
use pyrite_i18n::tr;

use crate::bases::BaseAsk;
use crate::look::{Look, tint};

/// The world map: `assets/map/world.bin`, made by `assets/map/world.py`.
const WORLD: &[u8] = include_bytes!("../../../assets/map/world.bin");
/// The side of the whole world at zoom 0, in points (as map sites' tiles).
const TILE: f64 = 256.0;
/// The nearest the map goes: past it, the bundled map has no more to show.
pub const MAX_ZOOM: f64 = 10.0;
/// How near the map opens around one note.
const ONE_NOTE_ZOOM: f64 = 5.0;
/// Mercator stops short of the poles.
const MAX_LATITUDE: f64 = 85.051_128_78;
/// A pin's radius, in points.
const PIN: f32 = 6.0;
/// The largest picture of the land painted, in pixels.
const MAX_PICTURE: f32 = 4096.0;

/// A point of the world, from 0 to 1 across and down (Web Mercator).
type World = (f64, f64);

/// Where latitude `lat` and longitude `lng` are on the world map.
pub fn project(lat: f64, lng: f64) -> World {
    let lat = lat.clamp(-MAX_LATITUDE, MAX_LATITUDE).to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / PI) / 2.0;
    (((lng + 180.0) / 360.0).clamp(0.0, 1.0), y.clamp(0.0, 1.0))
}

struct Country {
    /// By language (`en`, `fr`…; `zt`: traditional Chinese).
    names: Vec<([u8; 2], String)>,
    label: World,
    min_label: u8,
    rings: Vec<Vec<World>>,
    /// Its rings' extent: left, top, right, bottom.
    bounds: (f64, f64, f64, f64),
}

struct Town {
    name: String,
    at: World,
    rank: u8,
}

/// The bundled world, read once.
struct Map {
    countries: Vec<Country>,
    towns: Vec<Town>,
}

/// Reads the bundled file; `None` if it is broken (then the map shows its pins on the sea).
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let b = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(b)
    }
    fn u8(&mut self) -> Option<u8> {
        self.bytes(1)?.first().copied()
    }
    fn u16(&mut self) -> Option<u16> {
        let b = self.bytes(2)?;
        Some(u16::from_le_bytes([*b.first()?, *b.get(1)?]))
    }
    fn i16(&mut self) -> Option<i16> {
        let b = self.bytes(2)?;
        Some(i16::from_le_bytes([*b.first()?, *b.get(1)?]))
    }
    fn text(&mut self) -> Option<String> {
        let n = usize::from(self.u8()?);
        Some(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }
    /// A longitude and a latitude in hundredths of a degree, on the world map.
    fn place(&mut self) -> Option<World> {
        let lng = f64::from(self.i16()?) / 100.0;
        let lat = f64::from(self.i16()?) / 100.0;
        Some(project(lat, lng))
    }
}

fn read(data: &[u8]) -> Option<Map> {
    let mut r = Reader { data, at: 0 };
    if r.bytes(7)? != b"PYMAP1\n" {
        return None;
    }
    let mut countries = Vec::new();
    for _ in 0..r.u16()? {
        let mut names = Vec::new();
        for _ in 0..r.u8()? {
            let lang = r.bytes(2)?;
            let lang = [*lang.first()?, *lang.get(1)?];
            names.push((lang, r.text()?));
        }
        let label = r.place()?;
        let min_label = r.u8()?;
        let mut rings = Vec::new();
        let mut bounds = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for _ in 0..r.u16()? {
            let n = r.u16()?;
            let mut ring = Vec::with_capacity(usize::from(n));
            for _ in 0..n {
                let p = r.place()?;
                bounds = (bounds.0.min(p.0), bounds.1.min(p.1), bounds.2.max(p.0), bounds.3.max(p.1));
                ring.push(p);
            }
            rings.push(ring);
        }
        countries.push(Country { names, label, min_label, rings, bounds });
    }
    let mut towns = Vec::new();
    for _ in 0..r.u16()? {
        let name = r.text()?;
        let at = r.place()?;
        let rank = r.u8()?;
        towns.push(Town { name, at, rank });
    }
    Some(Map { countries, towns })
}

fn map() -> Option<&'static Map> {
    static MAP: OnceLock<Option<Map>> = OnceLock::new();
    MAP.get_or_init(|| read(WORLD)).as_ref()
}

/// A country's name in the window's language, else in English.
fn name_of(c: &Country) -> &str {
    let code = pyrite_i18n::language().code();
    let want: [u8; 2] = match code {
        "zh-Hant" => *b"zt",
        _ => {
            let b = code.as_bytes();
            [b.first().copied().unwrap_or(b'e'), b.get(1).copied().unwrap_or(b'n')]
        }
    };
    let pick = |l: [u8; 2]| c.names.iter().find(|(k, _)| *k == l).map(|(_, n)| n.as_str());
    pick(want).or_else(|| pick(*b"en")).unwrap_or("")
}

/// The land painted for one view of the map.
struct Picture {
    texture: egui::TextureHandle,
    center: World,
    zoom: f64,
    size: Vec2,
    /// The theme's colours it was painted in.
    colors: [Color32; 3],
}

/// A base's map as the window shows it: where it looks, how near.
#[derive(Default)]
pub struct MapView {
    /// The base and view it shows; another one opens where its notes are.
    key: Option<(String, usize)>,
    center: World,
    zoom: f64,
    picture: Option<Picture>,
    /// The pins in view at the last frame: their file and where they were (tests).
    shown: Vec<(String, Pos2)>,
}

/// A note on the map.
pub struct Pin<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub at: World,
}

impl MapView {
    /// The map of base `key` in `ui`'s room; `pins`: its notes with a place; `start`: the
    /// view's own center and zoom.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        key: (String, usize),
        pins: &[Pin<'_>],
        start: (Option<(f64, f64)>, Option<f64>),
        asks: &mut Vec<BaseAsk>,
    ) {
        let rect = ui.available_rect_before_wrap();
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return;
        }
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let min_zoom = (f64::from(rect.width()) / TILE).log2().max(0.0);
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.picture = None;
            (self.center, self.zoom) = opening(pins, start, rect.size(), min_zoom);
        }
        self.steer(ui, &resp, rect, min_zoom);
        let sea = look.style(&[crate::bases::BASE, Node::new("map")]);
        let painter = ui.painter_at(rect);
        self.paint_land(ui, look, &resp, &painter, &sea);
        let (mut taken, hovered) = self.paint_pins(look, &painter, rect, pins, resp.hover_pos());
        self.paint_places(look, &painter, &sea, rect, &mut taken);
        if let Some(pin) = hovered.and_then(|i| pins.get(i)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(new_tab) = crate::shell::opens(&resp) {
                asks.push(BaseAsk::Open(pin.path.to_string(), new_tab));
            }
            // Its name, even when there was no room to write it.
            resp.clone().on_hover_text(pin.name);
        }
        // What the map is made from, and how to put notes on it.
        let small = egui::FontId::proportional(10.0);
        painter.text(
            rect.right_bottom() - vec2(6.0, 4.0),
            Align2::RIGHT_BOTTOM,
            tr("Map: Natural Earth"),
            small,
            tint(sea.color, &sea),
        );
        if pins.is_empty() {
            let text = tr("No note here has a place: give them a coordinates property, such as [48.85, 2.35]");
            painter.text(
                rect.center_top() + vec2(0.0, 16.0),
                Align2::CENTER_TOP,
                text,
                look.font(&sea),
                tint(sea.color, &sea),
            );
        }
        self.buttons(ui, look, rect, min_zoom);
    }

    /// Points per world unit at the zoom shown.
    fn scale(&self) -> f64 {
        TILE * 2f64.powf(self.zoom)
    }

    /// Where `w` shows in `rect`, at the center and zoom shown.
    fn to_screen(&self, rect: Rect, w: World) -> Pos2 {
        let s = self.scale();
        pos2(rect.center().x + ((w.0 - self.center.0) * s) as f32, rect.center().y + ((w.1 - self.center.1) * s) as f32)
    }

    /// Moved by dragging; zoomed by the wheel, a pinch or a double click, around the pointer;
    /// kept within the world.
    fn steer(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect, min_zoom: f64) {
        if resp.dragged() {
            let d = resp.drag_delta();
            let s = self.scale();
            self.center.0 -= f64::from(d.x) / s;
            self.center.1 -= f64::from(d.y) / s;
        }
        if resp.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let step = f64::from(scroll) / 200.0 + f64::from(pinch).log2();
            if step != 0.0 {
                let around = resp.hover_pos().unwrap_or(rect.center());
                self.zoom_by(step, around, rect, min_zoom);
            }
        }
        if resp.double_clicked() {
            self.zoom_by(1.0, resp.interact_pointer_pos().unwrap_or(rect.center()), rect, min_zoom);
        }
        self.zoom = self.zoom.clamp(min_zoom, MAX_ZOOM);
        let half_h = f64::from(rect.height()) / 2.0 / self.scale();
        self.center.0 = self.center.0.clamp(0.0, 1.0);
        self.center.1 = if half_h >= 0.5 { 0.5 } else { self.center.1.clamp(half_h, 1.0 - half_h) };
    }

    /// The sea, then the land: a picture painted again once the map is still, shown meanwhile
    /// where its corners are now.
    fn paint_land(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        resp: &egui::Response,
        painter: &egui::Painter,
        sea: &ComputedStyle,
    ) {
        let rect = resp.rect;
        let land = look.style(&[crate::bases::BASE, Node::new("map"), Node::new("land")]);
        painter.rect_filled(rect, 0.0, tint(sea.background, sea));
        let colors = [tint(sea.background, sea), tint(land.background, &land), tint(land.border_color.top, &land)];
        let settled = !resp.dragged() && !ui.input(|i| i.pointer.any_down() || i.smooth_scroll_delta != Vec2::ZERO);
        let stale = self.picture.as_ref().is_none_or(|p| {
            p.center != self.center || p.zoom != self.zoom || p.size != rect.size() || p.colors != colors
        });
        if stale && settled {
            let ppp = ui.ctx().pixels_per_point();
            self.picture =
                paint_land(ui.ctx(), rect.size(), ppp, self.center, self.zoom, colors, land.border_width.top)
                    .or(self.picture.take());
        }
        let Some(p) = &self.picture else { return };
        let ps = TILE * 2f64.powf(p.zoom);
        let corner = |dx: f32, dy: f32| {
            let w = (p.center.0 + f64::from(dx) / ps, p.center.1 + f64::from(dy) / ps);
            self.to_screen(rect, w)
        };
        let r = Rect::from_min_max(corner(-p.size.x / 2.0, -p.size.y / 2.0), corner(p.size.x / 2.0, p.size.y / 2.0));
        painter.image(p.texture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        if stale {
            ui.ctx().request_repaint();
        }
    }

    /// The pins in view and their names, a name never over a pin: the room they take, and the
    /// pin under the `pointer`.
    fn paint_pins(
        &mut self,
        look: &mut Look,
        painter: &egui::Painter,
        rect: Rect,
        pins: &[Pin<'_>],
        pointer: Option<Pos2>,
    ) -> (Vec<Rect>, Option<usize>) {
        let marker = look.style(&[crate::bases::BASE, Node::new("map"), Node::new("marker")]);
        let marker_hover = look.style(&[
            crate::bases::BASE,
            Node::new("map"),
            Node::new("marker").state(pyrite_engine::style::State::HOVER),
        ]);
        let seen: Vec<(usize, Pos2)> = pins
            .iter()
            .enumerate()
            .map(|(i, pin)| (i, self.to_screen(rect, pin.at)))
            .filter(|(_, p)| rect.expand(PIN).contains(*p))
            .collect();
        let hovered = pins.iter().enumerate().fold(None, |found, (i, pin)| {
            let p = self.to_screen(rect, pin.at);
            let over = rect.expand(PIN).contains(p) && pointer.is_some_and(|q| q.distance(p) <= PIN + 3.0);
            if over { Some(i) } else { found }
        });
        // Every pin's room first: a name never covers a pin.
        let mut taken: Vec<Rect> =
            seen.iter().map(|(_, p)| Rect::from_center_size(*p, Vec2::splat(PIN * 2.0))).collect();
        self.shown = seen.iter().filter_map(|(i, p)| Some((pins.get(*i)?.path.to_string(), *p))).collect();
        for &(i, p) in &seen {
            let st = if hovered == Some(i) { &marker_hover } else { &marker };
            let edge = Stroke::new(st.border_width.top.max(1.0), tint(st.border_color.top, st));
            painter.circle(p, PIN, tint(st.background, st), edge);
        }
        for &(i, p) in &seen {
            let st = if hovered == Some(i) { &marker_hover } else { &marker };
            let name = pins.get(i).map_or("", |pin| pin.name);
            if let Some(r) = place_name(painter, look, st, name, pos2(p.x + PIN + 3.0, p.y), &taken, rect) {
                taken.push(r);
            }
        }
        (taken, hovered)
    }

    /// The countries' names, then the towns' (more as the map zooms in), where `taken` leaves
    /// room.
    fn paint_places(
        &self,
        look: &mut Look,
        painter: &egui::Painter,
        sea: &ComputedStyle,
        rect: Rect,
        taken: &mut Vec<Rect>,
    ) {
        let Some(m) = map() else { return };
        for c in &m.countries {
            if self.zoom + 1.5 < f64::from(c.min_label) {
                continue;
            }
            let p = self.to_screen(rect, c.label);
            if rect.contains(p)
                && let Some(r) = place_name_centered(painter, look, sea, name_of(c), p, taken, rect)
            {
                taken.push(r);
            }
        }
        let ranks = (self.zoom * 1.6 - 1.5).max(0.0);
        for t in m.towns.iter().filter(|t| f64::from(t.rank) <= ranks) {
            let p = self.to_screen(rect, t.at);
            if !rect.contains(p) {
                continue;
            }
            let dot = Rect::from_center_size(p, Vec2::splat(4.0));
            if taken.iter().any(|r| r.intersects(dot)) {
                continue;
            }
            if let Some(r) = place_name(painter, look, sea, &t.name, pos2(p.x + 4.0, p.y), taken, rect) {
                painter.circle_filled(p, 2.0, tint(sea.color, sea));
                taken.push(r);
                taken.push(dot);
            }
        }
    }

    /// Where the pins in view were at the last frame, and the zoom (tests).
    pub fn shown(&self) -> (&[(String, Pos2)], f64) {
        (&self.shown, self.zoom)
    }

    fn zoom_by(&mut self, step: f64, around: Pos2, rect: Rect, min_zoom: f64) {
        let before = TILE * 2f64.powf(self.zoom);
        let zoom = (self.zoom + step).clamp(min_zoom, MAX_ZOOM);
        let after = TILE * 2f64.powf(zoom);
        // The point under the pointer stays under it.
        let (dx, dy) = (f64::from(around.x - rect.center().x), f64::from(around.y - rect.center().y));
        let under = (self.center.0 + dx / before, self.center.1 + dy / before);
        self.center = (under.0 - dx / after, under.1 - dy / after);
        self.zoom = zoom;
    }

    /// Zoom in and out, at the map's corner, on a card of the land's colour.
    fn buttons(&mut self, ui: &mut egui::Ui, look: &mut Look, rect: Rect, min_zoom: f64) {
        const SIDE: f32 = 26.0;
        let at = Rect::from_min_size(rect.right_top() + vec2(-SIDE - 12.0, 8.0), vec2(SIDE + 4.0, SIDE * 2.0 + 6.0));
        let land = look.style(&[crate::bases::BASE, Node::new("map"), Node::new("land")]);
        ui.painter().rect(
            at,
            4.0,
            tint(land.background, &land),
            Stroke::new(1.0, tint(land.border_color.top, &land)),
            egui::StrokeKind::Inside,
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(at.shrink(2.0)), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            let toolbar = Node::new("toolbar");
            if crate::button::IconButton::new(toolbar, "plus", tr("Zoom In"), SIDE).show(ui, look).clicked() {
                self.zoom_by(1.0, rect.center(), rect, min_zoom);
            }
            if crate::button::IconButton::new(toolbar, "minus", tr("Zoom Out"), SIDE).show(ui, look).clicked() {
                self.zoom_by(-1.0, rect.center(), rect, min_zoom);
            }
        });
    }
}

/// Where the map opens: the view's own center and zoom, else around its notes.
fn opening(pins: &[Pin<'_>], start: (Option<(f64, f64)>, Option<f64>), size: Vec2, min_zoom: f64) -> (World, f64) {
    let zoom = start.1.map(|z| z.clamp(min_zoom, MAX_ZOOM));
    if let Some((lat, lng)) = start.0 {
        return (project(lat, lng), zoom.unwrap_or(ONE_NOTE_ZOOM));
    }
    let Some(first) = pins.first() else { return ((0.5, 0.5), zoom.unwrap_or(min_zoom)) };
    let mut b = (first.at.0, first.at.1, first.at.0, first.at.1);
    for p in pins {
        b = (b.0.min(p.at.0), b.1.min(p.at.1), b.2.max(p.at.0), b.3.max(p.at.1));
    }
    let center = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
    let (w, h) = ((b.2 - b.0).max(1e-9), (b.3 - b.1).max(1e-9));
    // All of them in view, with a margin.
    let fit = (f64::from(size.x) * 0.8 / w / TILE).log2().min((f64::from(size.y) * 0.8 / h / TILE).log2());
    (center, zoom.unwrap_or(fit.min(ONE_NOTE_ZOOM).max(min_zoom)))
}

/// Paint the land seen from `center` at `zoom` in a picture of `size` points.
fn paint_land(
    ctx: &egui::Context,
    size: Vec2,
    ppp: f32,
    center: World,
    zoom: f64,
    colors: [Color32; 3],
    border: f32,
) -> Option<Picture> {
    let m = map()?;
    let k = ppp.min(MAX_PICTURE / size.x.max(size.y)).max(0.25);
    let (w, h) = ((size.x * k).round().max(1.0) as u32, (size.y * k).round().max(1.0) as u32);
    // The theme's colours may be translucent (the borders are the text's, faint).
    let rgba = |c: Color32| c.to_srgba_unmultiplied();
    let mut pix = Pixmap::new(w, h, rgba(colors[0]))?;
    let s = TILE * 2f64.powf(zoom) * f64::from(k);
    let half = (f64::from(w) / 2.0 / s, f64::from(h) / 2.0 / s);
    let view = (center.0 - half.0, center.1 - half.1, center.0 + half.0, center.1 + half.1);
    let px = |p: World| (((p.0 - view.0) * s) as f32, ((p.1 - view.1) * s) as f32);
    let clip = (0.0, 0.0, w as f32, h as f32);
    // Points closer than this on screen are one (a far view draws far fewer).
    let near = 0.6 / s;
    for c in &m.countries {
        let b = c.bounds;
        if b.2 < view.0 || b.0 > view.2 || b.3 < view.1 || b.1 > view.3 {
            continue;
        }
        let mut shape = Path::default();
        let mut lines = Path::default();
        for ring in &c.rings {
            let mut pts: Vec<(f32, f32)> = Vec::with_capacity(ring.len());
            let mut last: Option<World> = None;
            for p in ring {
                if last.is_some_and(|l| (l.0 - p.0).abs() < near && (l.1 - p.1).abs() < near) {
                    continue;
                }
                last = Some(*p);
                pts.push(px(*p));
            }
            if pts.len() < 3 {
                continue;
            }
            let mut ring_path = Path::polygon(&pts);
            shape.append(&mut ring_path);
            pts.push(pts.first().copied().unwrap_or_default());
            let mut edge = Path::stroke(&pts, (border * k).max(0.5));
            lines.append(&mut edge);
        }
        pix.fill(&shape, rgba(colors[1]), clip);
        pix.fill(&lines, rgba(colors[2]), clip);
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], pix.rgba());
    let texture = ctx.load_texture("base-map", image, egui::TextureOptions::LINEAR);
    Some(Picture { texture, center, zoom, size, colors })
}

/// Write `name` from `at` (its left middle) unless it would cover a name already written or
/// leave the map; where it went.
fn place_name(
    painter: &egui::Painter,
    look: &mut Look,
    st: &ComputedStyle,
    name: &str,
    at: Pos2,
    taken: &[Rect],
    room: Rect,
) -> Option<Rect> {
    let galley = painter.layout_no_wrap(name.to_string(), look.font(st), tint(st.color, st));
    let r = Rect::from_min_size(pos2(at.x, at.y - galley.size().y / 2.0), galley.size());
    if name.is_empty() || !room.contains_rect(r) || taken.iter().any(|t| t.intersects(r)) {
        return None;
    }
    halo(painter, r.min, &galley, look);
    painter.galley(r.min, galley, tint(st.color, st));
    Some(r)
}

/// As [`place_name`], centred on `at`.
fn place_name_centered(
    painter: &egui::Painter,
    look: &mut Look,
    st: &ComputedStyle,
    name: &str,
    at: Pos2,
    taken: &[Rect],
    room: Rect,
) -> Option<Rect> {
    let galley = painter.layout_no_wrap(name.to_string(), look.font(st), tint(st.color, st));
    let r = Rect::from_center_size(at, galley.size());
    if name.is_empty() || !room.contains_rect(r) || taken.iter().any(|t| t.intersects(r)) {
        return None;
    }
    halo(painter, r.min, &galley, look);
    painter.galley(r.min, galley, tint(st.color, st));
    Some(r)
}

/// A faint glow of the note's background behind a name, so it reads over borders.
fn halo(painter: &egui::Painter, at: Pos2, galley: &std::sync::Arc<egui::Galley>, look: &mut Look) {
    let bg = look.style(&[crate::bases::BASE]);
    let c = tint(bg.background, &bg).gamma_multiply(0.55);
    painter.rect_filled(Rect::from_min_size(at, galley.size()).expand(1.0), 3.0, c);
}

/// The pins of a view's results: its notes with a place.
pub fn pins(r: &Results) -> Vec<Pin<'_>> {
    r.rows()
        .filter_map(|row| {
            let (lat, lng) = row.place?;
            let name = row.path.rsplit('/').next().unwrap_or(&row.path);
            let name = name.strip_suffix(".md").unwrap_or(name);
            Some(Pin { path: &row.path, name, at: project(lat, lng) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_world_is_read_and_projected() {
        let m = map().expect("the bundled map");
        assert!(m.countries.len() > 200 && m.towns.len() > 1000);
        let france = m.countries.iter().find(|c| c.names.iter().any(|(_, n)| n == "France")).expect("France");
        assert!(france.names.iter().any(|(l, n)| l == b"zh" && !n.is_empty()));
        // Paris is in France's bounds.
        let paris = project(48.85, 2.35);
        let b = france.bounds;
        assert!(b.0 <= paris.0 && paris.0 <= b.2 && b.1 <= paris.1 && paris.1 <= b.3);
        assert_eq!(project(0.0, 0.0), (0.5, 0.5));
        assert!(project(90.0, 180.0).1 >= 0.0 && project(-90.0, -180.0).1 <= 1.0);
        assert!(read(b"not a map").is_none() && read(b"PYMAP1\n\x05").is_none(), "a broken file is no map");
    }
}
