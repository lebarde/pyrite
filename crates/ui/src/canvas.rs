//! The canvas board (`canvas.*`): cards on an infinite dotted plane, arrows between them.
//! Drag the background to pan, scroll to zoom around the pointer; drag a card to move it, its
//! corner to resize it, a dot on its side to draw an arrow to another card; double-click the
//! board for a new card, a text card to write in it, a note card to open the note; Delete
//! removes what is selected. Thin: every change is a command (the engine saves the file and
//! keeps the undo steps); while dragging, only the picture moves. Themed by `canvas`, `card`
//! (`.text .file .link .group .is-selected .color-1`…`.color-6`, `:hover`) and `arrow`.

use std::collections::HashMap;

use egui::epaint::CubicBezierShape;
use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::canvas::{Canvas, Card, Edge};
use pyrite_engine::style::{ComputedStyle, Node, State};
use serde_json::{Value, json};

use crate::look::{Look, color, paint_box, tint};

pub const CANVAS: Node<'static> = Node::new("canvas");

/// Closest and farthest zoom.
const ZOOM: (f32, f32) = (0.1, 4.0);
/// Pixels around a side dot or the resize corner that still catch the pointer.
const HANDLE: f32 = 7.0;
/// Pixels from an arrow that still select it.
const ARROW_SLOP: f32 = 6.0;

/// What the board asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum CanvasAsk {
    /// Run a command.
    Run(&'static str, Value),
    /// Add a text card here (canvas coordinates) and write in it.
    AddAndEdit(i64, i64),
    /// Open a vault file (a note card), in a new tab.
    Open(String),
    /// Open a web page.
    Url(String),
    /// Choose a note to put on the board at this point.
    PickNote(i64, i64),
    /// Choose a medium of the vault (picture, PDF, sound, video) to put there.
    PickMedia(i64, i64),
}

#[derive(Clone, Debug, PartialEq)]
enum Drag {
    Pan,
    /// A card follows the pointer; `grab` is where it was held (canvas units from its corner).
    Move {
        id: String,
        grab: Vec2,
    },
    Resize {
        id: String,
    },
    /// An arrow being drawn from a card's side.
    Connect {
        from: String,
        side: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selected {
    Card(String),
    Arrow(String),
}

/// The board's state between frames.
pub struct CanvasPane {
    /// The canvas shown (its file) and its version.
    key: Option<std::path::PathBuf>,
    center: Vec2,
    zoom: f32,
    fitted: bool,
    drag: Option<Drag>,
    /// Where a dragged or resized card is drawn until the command lands (canvas units).
    live: Option<(String, Rect)>,
    pub selected: Option<Selected>,
    /// A text card being written in: its id and text.
    editing: Option<(String, String)>,
    focus_editor: bool,
    /// The first lines of the notes on cards, by file (read again when the vault's files change).
    previews: HashMap<String, String>,
    previews_for: u64,
    embeds: crate::embeds::Embeds,
    rect: Rect,
}

impl Default for CanvasPane {
    fn default() -> Self {
        CanvasPane {
            key: None,
            center: Vec2::ZERO,
            zoom: 1.0,
            fitted: false,
            drag: None,
            live: None,
            selected: None,
            editing: None,
            focus_editor: false,
            previews: HashMap::new(),
            previews_for: u64::MAX,
            embeds: crate::embeds::Embeds::default(),
            rect: Rect::NOTHING,
        }
    }
}

fn card_rect(c: &Card) -> Rect {
    Rect::from_min_size(pos2(c.x as f32, c.y as f32), vec2(c.width as f32, c.height as f32))
}

/// A side's middle point and the direction it faces.
fn anchor(r: Rect, side: &str) -> (Pos2, Vec2) {
    match side {
        "top" => (r.center_top(), vec2(0.0, -1.0)),
        "bottom" => (r.center_bottom(), vec2(0.0, 1.0)),
        "left" => (r.left_center(), vec2(-1.0, 0.0)),
        _ => (r.right_center(), vec2(1.0, 0.0)),
    }
}

/// The side of `r` facing `to` (an arrow without sides joins the facing sides).
fn facing(r: Rect, to: Pos2) -> &'static str {
    let d = to - r.center();
    if d.x.abs() * r.height() > d.y.abs() * r.width() {
        if d.x > 0.0 { "right" } else { "left" }
    } else if d.y > 0.0 {
        "bottom"
    } else {
        "top"
    }
}

fn preset(c: &Card) -> Option<&'static str> {
    match c.color.as_deref() {
        Some("1") => Some("color-1"),
        Some("2") => Some("color-2"),
        Some("3") => Some("color-3"),
        Some("4") => Some("color-4"),
        Some("5") => Some("color-5"),
        Some("6") => Some("color-6"),
        _ => None,
    }
}

impl CanvasPane {
    /// Put the caret in a text card (a new card is written in at once).
    pub fn start_edit(&mut self, id: String, text: String) {
        self.selected = Some(Selected::Card(id.clone()));
        self.editing = Some((id, text));
        self.focus_editor = true;
    }

    /// Whether a card is being written in (the board then takes no keys).
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// The point at the middle of the view, in canvas units.
    pub fn view_center(&self) -> (i64, i64) {
        (self.center.x.round() as i64, self.center.y.round() as i64)
    }

    /// Where a card (by id) was last drawn on screen (tests).
    pub fn screen_rect(&self, s: &Session, id: &str) -> Option<Rect> {
        let c = s.tab.canvas.as_ref()?.canvas.card(id)?;
        Some(self.to_screen_rect(self.rect, card_rect(c)))
    }

    /// What Delete removes: the selected card or arrow.
    pub fn delete_selected(&mut self) -> Option<CanvasAsk> {
        match self.selected.take()? {
            Selected::Card(id) => Some(CanvasAsk::Run("canvas.removeCard", json!({"id": id}))),
            Selected::Arrow(id) => Some(CanvasAsk::Run("canvas.disconnect", json!({"id": id}))),
        }
    }

    /// Everything in view again.
    pub fn fit_next(&mut self) {
        self.fitted = false;
    }

    fn to_screen(&self, r: Rect, p: Pos2) -> Pos2 {
        r.center() + (p.to_vec2() - self.center) * self.zoom
    }

    fn to_screen_rect(&self, r: Rect, g: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r, g.min), self.to_screen(r, g.max))
    }

    fn to_canvas(&self, r: Rect, p: Pos2) -> Pos2 {
        ((p - r.center()) / self.zoom + self.center).to_pos2()
    }

    fn fit(&mut self, r: Rect, c: &Canvas) {
        self.fitted = true;
        let Some((x0, y0, x1, y1)) = c.bounds() else {
            self.center = Vec2::ZERO;
            self.zoom = 1.0;
            return;
        };
        let (w, h) = ((x1 - x0) as f32 + 120.0, (y1 - y0) as f32 + 120.0);
        self.zoom = (r.width() / w.max(1.0)).min(r.height() / h.max(1.0)).clamp(ZOOM.0, 1.0);
        self.center = vec2((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
    }

    /// The card's rectangle, live while it is dragged.
    fn rect_of(&self, c: &Card) -> Rect {
        match &self.live {
            Some((id, r)) if *id == c.id => *r,
            _ => card_rect(c),
        }
    }

    /// The topmost card under `p` (canvas units): a card over the group it sits in.
    fn card_at<'a>(&self, c: &'a Canvas, p: Pos2) -> Option<&'a Card> {
        let hit = |n: &&Card| self.rect_of(n).contains(p);
        c.nodes.iter().rev().filter(|n| n.kind != "group").find(hit).or_else(|| c.nodes.iter().rev().find(hit))
    }

    /// An arrow's curve on screen: start, two control points, end. `cards` finds a card by
    /// id (built once a frame: looking each arrow's ends up in the list made a board of
    /// 10,000 cards and 5,000 arrows take 80 ms a frame).
    fn curve(&self, r: Rect, cards: &HashMap<&str, &Card>, e: &Edge) -> Option<[Pos2; 4]> {
        let (a, b) = (*cards.get(e.from_node.as_str())?, *cards.get(e.to_node.as_str())?);
        let (ra, rb) = (self.rect_of(a), self.rect_of(b));
        let sa = e.from_side.as_deref().unwrap_or_else(|| facing(ra, rb.center()));
        let sb = e.to_side.as_deref().unwrap_or_else(|| facing(rb, ra.center()));
        let ((pa, na), (pb, nb)) = (anchor(ra, sa), anchor(rb, sb));
        let reach = ((pb - pa).length() * 0.4).max(40.0);
        let p = [pa, pa + na * reach, pb + nb * reach, pb].map(|q| self.to_screen(r, q));
        Some(p)
    }

    fn preview(&mut self, s: &Session, file: &str) -> String {
        if self.previews_for != s.files_version {
            self.previews_for = s.files_version;
            self.previews.clear();
        }
        if let Some(t) = self.previews.get(file) {
            return t.clone();
        }
        let text = s
            .vault_root
            .as_ref()
            .and_then(|root| pyrite_engine::io::open_path(&s.access, &root.join(file)).ok())
            .map(|(doc, _)| doc.blocks.iter().take(40).map(|b| b.content().to_string()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_else(|| format!("“{file}” is not in the vault"));
        self.previews.insert(file.to_string(), text.clone());
        text
    }

    /// Draw the board in `ui`'s remaining space; what the user asked for, if anything.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<CanvasAsk> {
        let view = s.tab.canvas.as_ref()?;
        if self.key.as_ref() != Some(&view.path) {
            self.key = Some(view.path.clone());
            self.fitted = false;
            self.selected = None;
            self.editing = None;
            self.drag = None;
            self.live = None;
        }
        let board = &view.canvas;
        let cards: HashMap<&str, &Card> = board.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let r = ui.available_rect_before_wrap();
        self.rect = r;
        if !self.fitted {
            self.fit(r, board);
        }
        let resp = ui.allocate_rect(r, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(r);
        let bg = look.style(&[CANVAS]);
        paint_box(&painter, r, &bg);
        // The dotted plane.
        let step = 24.0 * self.zoom;
        if step >= 8.0 {
            let dot = tint(bg.color, &bg);
            let origin = self.to_screen(r, Pos2::ZERO);
            let (mut x, y0) =
                (r.left() + (origin.x - r.left()).rem_euclid(step), r.top() + (origin.y - r.top()).rem_euclid(step));
            let mut n = 0;
            while x < r.right() && n < 20_000 {
                let mut y = y0;
                while y < r.bottom() && n < 20_000 {
                    painter.circle_filled(pos2(x, y), 1.0, dot);
                    y += step;
                    n += 1;
                }
                x += step;
            }
        }

        let mut ask = None;
        // A drag starts where the button went down, not where the pointer is once it moved.
        let pressed_at = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()) } else { None };
        let pointer = pressed_at
            .or(resp.hover_pos())
            .filter(|_| self.editing.is_none() || self.drag.is_some() || pressed_at.is_some());
        let at = pointer.map(|p| self.to_canvas(r, p));
        let hovered = at.and_then(|p| self.card_at(board, p)).map(|c| c.id.clone());

        // Handles of the card under the pointer (or the selected one): side dots, the corner.
        let handle_card = hovered.clone().or_else(|| match &self.selected {
            Some(Selected::Card(id)) => Some(id.clone()),
            _ => None,
        });
        let mut on_side: Option<&'static str> = None;
        let mut on_corner = false;
        if let (Some(id), Some(p)) = (&handle_card, pointer)
            && let Some(c) = board.card(id)
        {
            let sr = self.to_screen_rect(r, self.rect_of(c));
            for side in pyrite_engine::canvas::SIDES {
                if anchor(sr, side).0.distance(p) <= HANDLE {
                    on_side = Some(side);
                }
            }
            on_corner = sr.right_bottom().distance(p) <= HANDLE * 1.5;
        }

        // The mouse.
        if resp.drag_started() && self.editing.is_none() {
            self.drag = Some(match (&handle_card, on_side, on_corner, &hovered) {
                (Some(id), Some(side), _, _) => Drag::Connect { from: id.clone(), side },
                (Some(id), None, true, _) => Drag::Resize { id: id.clone() },
                (_, _, _, Some(id)) => {
                    let c = board.card(id);
                    let grab = match (c, at) {
                        (Some(c), Some(p)) => p - card_rect(c).min,
                        _ => Vec2::ZERO,
                    };
                    self.selected = Some(Selected::Card(id.clone()));
                    Drag::Move { id: id.clone(), grab }
                }
                _ => Drag::Pan,
            });
        }
        if resp.dragged() {
            let p = resp.interact_pointer_pos().map(|p| self.to_canvas(r, p));
            match (&self.drag, p) {
                (Some(Drag::Pan), _) => {
                    self.center -= resp.drag_delta() / self.zoom;
                }
                (Some(Drag::Move { id, grab }), Some(p)) => {
                    if let Some(c) = board.card(id) {
                        self.live = Some((id.clone(), Rect::from_min_size(p - *grab, card_rect(c).size())));
                    }
                }
                (Some(Drag::Resize { id }), Some(p)) => {
                    if let Some(c) = board.card(id) {
                        let min = card_rect(c).min;
                        let size = (p - min).max(vec2(40.0, 30.0));
                        self.live = Some((id.clone(), Rect::from_min_size(min, size)));
                    }
                }
                _ => {}
            }
        }
        if resp.drag_stopped() {
            match self.drag.take() {
                Some(Drag::Move { id, .. }) => {
                    if let Some((_, lr)) = self.live.clone() {
                        ask = Some(CanvasAsk::Run(
                            "canvas.moveCard",
                            json!({"id": id, "x": lr.min.x.round(), "y": lr.min.y.round()}),
                        ));
                    }
                }
                Some(Drag::Resize { id }) => {
                    if let Some((_, lr)) = self.live.clone() {
                        ask = Some(CanvasAsk::Run(
                            "canvas.resizeCard",
                            json!({"id": id, "width": lr.width().round(), "height": lr.height().round()}),
                        ));
                    }
                }
                Some(Drag::Connect { from, side }) => {
                    let to = resp
                        .interact_pointer_pos()
                        .map(|p| self.to_canvas(r, p))
                        .and_then(|p| self.card_at(board, p).map(|c| (c.id.clone(), facing(card_rect(c), p))));
                    if let Some((to, to_side)) = to.filter(|(t, _)| *t != from) {
                        ask = Some(CanvasAsk::Run(
                            "canvas.connect",
                            json!({"from": from, "to": to, "fromSide": side, "toSide": to_side}),
                        ));
                    }
                }
                _ => {}
            }
            // The card stays where it was dropped until the command's answer redraws it.
            if ask.is_none() {
                self.live = None;
            }
        }
        if ask.is_none() && self.drag.is_none() && !resp.dragged() {
            self.live = self.live.take().filter(|_| resp.drag_stopped());
        }
        if resp.clicked() && self.editing.is_none() {
            self.selected = match (&hovered, pointer) {
                (Some(id), _) => Some(Selected::Card(id.clone())),
                (None, Some(p)) => board
                    .edges
                    .iter()
                    .find(|e| {
                        self.curve(r, &cards, e).is_some_and(|pts| {
                            let curve =
                                CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::NONE);
                            curve.flatten(Some(0.5)).windows(2).any(|w| match w {
                                [a, b] => {
                                    egui::emath::Rect::from_two_pos(*a, *b).expand(ARROW_SLOP).contains(p)
                                        && dist_to_segment(p, *a, *b) <= ARROW_SLOP
                                }
                                _ => false,
                            })
                        })
                    })
                    .map(|e| Selected::Arrow(e.id.clone())),
                _ => None,
            };
        }
        if resp.double_clicked() && self.editing.is_none() {
            match hovered.as_deref().and_then(|id| board.card(id)) {
                Some(c) if c.kind == "text" => self.start_edit(c.id.clone(), c.text.clone().unwrap_or_default()),
                Some(c) if c.kind == "file" => ask = c.file.clone().map(CanvasAsk::Open),
                Some(c) if c.kind == "link" => ask = c.url.clone().map(CanvasAsk::Url),
                Some(_) => {}
                None => {
                    if let Some(p) = at {
                        ask = Some(CanvasAsk::AddAndEdit((p.x - 125.0).round() as i64, (p.y - 30.0).round() as i64));
                    }
                }
            }
        }
        if resp.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll * 0.0015).exp() * pinch;
            if (factor - 1.0).abs() > 1e-4
                && let Some(p) = resp.hover_pos()
            {
                let before = self.to_canvas(r, p);
                self.zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
                let after = self.to_canvas(r, p);
                self.center += before.to_vec2() - after.to_vec2();
            }
        }
        if on_side.is_some() || on_corner {
            ui.ctx().set_cursor_icon(if on_corner {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::Crosshair
            });
        } else if hovered.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        // Groups, arrows, cards.
        let font_scale = self.zoom.clamp(0.0, 2.5);
        for c in board.nodes.iter().filter(|n| n.kind == "group") {
            self.paint_card(ui, &painter, look, s, r, c, hovered.as_deref(), font_scale);
        }
        let arrow = look.style(&[CANVAS, Node::new("arrow")]);
        let arrow_sel = look.style(&[CANVAS, Node::with("arrow", &["is-selected"])]);
        for e in &board.edges {
            let Some(pts) = self.curve(r, &cards, e) else { continue };
            // An arrow lies within its control points: off screen, nothing to draw.
            let reach = Rect::from_points(&pts).expand(16.0);
            if !reach.intersects(r) {
                continue;
            }
            let sel = self.selected == Some(Selected::Arrow(e.id.clone()));
            let st = if sel { &arrow_sel } else { &arrow };
            let c = tint(st.border_color.top, st);
            let w = (st.border_width.top * self.zoom.sqrt()).max(1.0);
            painter.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(w, c)));
            if e.to_end.as_deref() != Some("none") {
                let [_, _, c2, end] = pts;
                let dir = (end - c2).normalized();
                let side = vec2(-dir.y, dir.x);
                let size = (10.0 * self.zoom.sqrt()).clamp(5.0, 16.0);
                let tip = vec![end, end - dir * size + side * size * 0.5, end - dir * size - side * size * 0.5];
                painter.add(Shape::convex_polygon(tip, c, Stroke::NONE));
            }
            if let Some(label) = &e.label {
                let mid =
                    CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::NONE).sample(0.5);
                let font = look.font(&bg);
                let galley = painter.layout_no_wrap(label.clone(), font, tint(st.border_color.top, st));
                let lr = Rect::from_center_size(mid, galley.size() + vec2(8.0, 4.0));
                painter.rect_filled(lr, 3.0, color(bg.background));
                painter.galley(lr.min + vec2(4.0, 2.0), galley, Color32::PLACEHOLDER);
            }
        }
        for c in board.nodes.iter().filter(|n| n.kind != "group") {
            self.paint_card(ui, &painter, look, s, r, c, hovered.as_deref(), font_scale);
        }
        // The side dots and the corner of the card under the pointer.
        if let Some(c) = handle_card.as_deref().and_then(|id| board.card(id)).filter(|_| self.drag.is_none()) {
            let sr = self.to_screen_rect(r, self.rect_of(c));
            let st = look.style(&[CANVAS, Node::with("arrow", &["is-selected"])]);
            let dot = tint(st.border_color.top, &st);
            for side in pyrite_engine::canvas::SIDES {
                let (p, _) = anchor(sr, side);
                painter.circle_filled(p, 4.5, color(bg.background));
                painter.circle_stroke(p, 4.5, Stroke::new(1.5, dot));
            }
            painter.line_segment(
                [sr.right_bottom() - vec2(10.0, 3.0), sr.right_bottom() - vec2(3.0, 10.0)],
                Stroke::new(1.5, dot),
            );
        }
        // An arrow being drawn.
        if let (Some(Drag::Connect { from, side }), Some(p)) = (&self.drag, resp.interact_pointer_pos())
            && let Some(c) = board.card(from)
        {
            let (a, n) = anchor(self.to_screen_rect(r, card_rect(c)), side);
            let pts = [a, a + n * 60.0, p, p];
            let st = look.style(&[CANVAS, Node::with("arrow", &["is-selected"])]);
            painter.add(CubicBezierShape::from_points_stroke(
                pts,
                false,
                Color32::TRANSPARENT,
                Stroke::new(2.0, tint(st.border_color.top, &st)),
            ));
        }

        // Writing in a card.
        if let Some((id, mut text)) = self.editing.take()
            && let Some(c) = board.card(&id)
        {
            let sr = self.to_screen_rect(r, self.rect_of(c)).shrink(4.0);
            let edit = egui::TextEdit::multiline(&mut text).frame(egui::Frame::NONE).desired_width(sr.width());
            let out = ui.put(sr, edit);
            if std::mem::take(&mut self.focus_editor) {
                out.request_focus();
            }
            if out.lost_focus() {
                if c.text.as_deref() != Some(text.as_str()) {
                    ask = Some(CanvasAsk::Run("canvas.editCard", json!({"id": id, "text": text})));
                }
            } else {
                self.editing = Some((id, text));
            }
        }

        // The board's buttons, at the bottom.
        let bar = self.buttons(ui, look, s, r);
        ask.or(bar)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_card(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        look: &mut Look,
        s: &Session,
        r: Rect,
        c: &Card,
        hovered: Option<&str>,
        font_scale: f32,
    ) {
        let sr = self.to_screen_rect(r, self.rect_of(c));
        if !sr.intersects(r) {
            return;
        }
        let selected = self.selected == Some(Selected::Card(c.id.clone()));
        let mut classes: Vec<&str> = vec![match c.kind.as_str() {
            "file" => "file",
            "link" => "link",
            "group" => "group",
            _ => "text",
        }];
        if let Some(p) = preset(c) {
            classes.push(p);
        }
        if selected {
            classes.push("is-selected");
        }
        let state = if hovered == Some(c.id.as_str()) { State::HOVER } else { 0 };
        let mut st = (*look.style(&[CANVAS, Node::with("card", &classes).state(state)])).clone();
        // A colour of its own (`#rrggbb`) rings it.
        if let Some(hex) = c.color.as_deref().filter(|h| h.starts_with('#'))
            && let Some(col) = pyrite_engine::style::value::parse_color(hex)
        {
            st.border_color.top = col;
            st.border_color.right = col;
            st.border_color.bottom = col;
            st.border_color.left = col;
        }
        st.border_radius *= self.zoom.min(1.5);
        paint_box(painter, sr, &st);
        let fg = tint(st.color, &st);
        let mut font = look.font(&st);
        font.size = (font.size * font_scale).max(1.0);
        if font.size < 4.0 {
            return;
        }
        let pad = vec2(st.padding.left, st.padding.top) * self.zoom;
        let inner = Rect::from_min_max(sr.min + pad, sr.max - vec2(st.padding.right, st.padding.bottom) * self.zoom);
        let clip = painter.with_clip_rect(sr.intersect(r));
        let text_job = |text: &str, font: egui::FontId, col: Color32| {
            let mut job = LayoutJob::single_section(
                text.to_string(),
                egui::TextFormat { font_id: font, color: col, ..Default::default() },
            );
            job.wrap = TextWrapping { max_width: inner.width().max(10.0), ..Default::default() };
            job
        };
        match c.kind.as_str() {
            "group" => {
                if let Some(label) = &c.label {
                    let g = painter.layout_no_wrap(label.clone(), font, fg);
                    painter.galley(sr.min - vec2(0.0, g.size().y + 4.0), g, fg);
                }
            }
            "file" => {
                let file = c.file.clone().unwrap_or_default();
                let name = file.rsplit('/').next().unwrap_or(&file).trim_end_matches(".md").to_string();
                let mut bold = font.clone();
                bold.size *= 1.1;
                let title = ui.fonts_mut(|f| f.layout_job(text_job(&name, bold, fg)));
                let th = title.size().y;
                clip.galley(inner.min, title, fg);
                let is_image = pyrite_engine::attachments::IMAGES
                    .iter()
                    .any(|e| file.to_ascii_lowercase().ends_with(&format!(".{e}")));
                let body = Rect::from_min_max(inner.min + vec2(0.0, th + 6.0), inner.max);
                if is_image {
                    if let Some(crate::embeds::Shown::Image(tex, size)) = self.embeds.show(ui, look, s, &file, f32::MAX)
                    {
                        let k = (body.width() / size.x).min(body.height() / size.y).min(1.0 * self.zoom.max(1.0));
                        let ir = Rect::from_min_size(body.min, size * k);
                        clip.image(tex, ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                } else {
                    let text = self.preview(s, &file);
                    let g = ui.fonts_mut(|f| f.layout_job(text_job(&text, font, fg.gamma_multiply(0.8))));
                    clip.galley(body.min, g, fg);
                }
            }
            "link" => {
                let url = c.url.clone().unwrap_or_default();
                let link = look.style(&[crate::editor::EDITOR, Node::with("a", &["external"])]);
                let g = ui.fonts_mut(|f| f.layout_job(text_job(&format!("🔗 {url}"), font, tint(link.color, &link))));
                clip.galley(inner.min, g, fg);
            }
            _ => {
                let editing = self.editing.as_ref().is_some_and(|(id, _)| *id == c.id);
                if !editing {
                    let text = c.text.clone().unwrap_or_default();
                    // Rendered as in Reading view, scaled like the board.
                    let base = look.style(&[crate::editor::EDITOR, Node::new("p")]).font_size.max(1.0);
                    let job = crate::editor::markdown_job(look, &text, inner.width(), font.size / base);
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    clip.galley(inner.min, g, fg);
                }
            }
        }
    }

    /// The buttons under the board: a card, a note, a medium of the vault, fit, undo, redo.
    fn buttons(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, r: Rect) -> Option<CanvasAsk> {
        let frame_style = look.style(&[Node::new("palette")]);
        let pad = frame_style.padding.left + frame_style.padding.right + frame_style.border_width.left * 2.0;
        let gap = ui.spacing().item_spacing.x;
        // Big buttons, smaller on a narrow board so that the six fit.
        let side = ((r.width() - 20.0 - pad) / 6.0 - gap).clamp(20.0, BOARD_BUTTON);
        let w = 6.0 * (side + gap) + pad;
        let h = side + frame_style.padding.top + frame_style.padding.bottom + 4.0;
        let area = Rect::from_min_size(pos2(r.center().x - w / 2.0, r.bottom() - h - 12.0), vec2(w, h));
        let mut ask = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let shown = crate::look::frame(&frame_style).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (cx, cy) = self.view_center();
                    for (icon, tip, what) in [
                        ("card-plus", "Add card (double-click the board)", 0),
                        ("file-text", "Add note", 1),
                        ("image", "Add media from vault", 5),
                        ("fit", "Zoom to fit", 2),
                        ("undo", "Undo (Mod+Z)", 3),
                        ("redo", "Redo (Mod+Y)", 4),
                    ] {
                        let enabled = match what {
                            3 => s.tab.canvas.as_ref().is_some_and(|c| !c.undo.is_empty()),
                            4 => s.tab.canvas.as_ref().is_some_and(|c| !c.redo.is_empty()),
                            _ => true,
                        };
                        if icon_button(ui, look, icon, tip, enabled, side).clicked() && enabled {
                            ask = match what {
                                0 => Some(CanvasAsk::AddAndEdit(cx - 125, cy - 30)),
                                1 => Some(CanvasAsk::PickNote(cx - 200, cy - 200)),
                                2 => {
                                    self.fitted = false;
                                    None
                                }
                                3 => Some(CanvasAsk::Run("canvas.undo", json!({}))),
                                5 => Some(CanvasAsk::PickMedia(cx - 200, cy - 150)),
                                _ => Some(CanvasAsk::Run("canvas.redo", json!({}))),
                            };
                        }
                    }
                });
            });
            crate::look::paint_borders(ui.painter(), shown.response.rect, &frame_style);
        });
        ask
    }
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// Side of the board's buttons: big, easy to hit on a board one zooms and pans with the mouse.
const BOARD_BUTTON: f32 = 64.0;

fn icon_button(ui: &mut egui::Ui, look: &mut Look, icon: &str, tip: &str, enabled: bool, side: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let state = if !enabled {
        State::DISABLED
    } else if resp.hovered() {
        State::HOVER
    } else {
        0
    };
    let style: std::sync::Arc<ComputedStyle> = look.style(&[Node::new("toolbar"), Node::new("button").state(state)]);
    paint_box(ui.painter(), rect, &style);
    crate::icons::paint(icon, ui.painter(), rect.shrink(side / 8.0), tint(style.color, &style));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    resp.on_hover_text(tip)
}
