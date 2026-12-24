//! The canvas board (`canvas.*`): cards on an infinite dotted plane, arrows between them.
//! Drag the background to pan (with Shift: to select the cards in a box), scroll to zoom around
//! the pointer; Shift+click adds a card to the selection, and dragging one moves them all (a group
//! takes what lies inside it along); drag a card to move it, its
//! corner to resize it, a dot on its side to draw an arrow to another card; double-click the
//! board for a new card, a text card to write in it, a note card to open the note; Delete
//! removes what is selected. Thin: every change is a command (the engine saves the file and
//! keeps the undo steps); while dragging, only the picture moves. Themed by `canvas`, `card`
//! (`.text .file .link .group .is-selected .color-1`…`.color-6`, `:hover`) and `arrow`.

use pyrite_i18n::tr;
use std::collections::HashMap;

use egui::epaint::CubicBezierShape;
use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::canvas::{Canvas, Card, Edge};
use pyrite_engine::style::{ComputedStyle, Node, State};
use serde_json::{Value, json};

use crate::lines::LineBatch;
use crate::look::{Look, color, paint_box, tint};

/// The canvas's node in the style tree.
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
    /// Run a command that lists what to choose from (`Shows::Picks`), with these parameters,
    /// then again with the one chosen.
    Choose(&'static str, Value),
}

/// What the board allows while dragging: snapping, and changes at all.
#[derive(Clone, Copy, Debug, Default)]
struct Rules {
    snap: pyrite_engine::canvas::layout::Snap,
    read_only: bool,
    /// The wheel moves the board instead of zooming (Settings › Canvas).
    wheel_pans: bool,
}

/// Pixels on screen within which a dragged card snaps to another's edge.
const SNAP_SLOP: f32 = 8.0;

/// The least size a card is dragged to: its corner can still be caught.
const MIN_CARD: Vec2 = vec2(40.0, 30.0);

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
    /// The box selecting cards: where it started (canvas units).
    Band {
        from: Pos2,
    },
    /// An end of the selected arrow being moved to another card (`head`: the end it reaches).
    Reattach {
        id: String,
        head: bool,
    },
}

/// What is selected on the board, by its id in the file: it stays selected if the file is read again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selected {
    /// A card.
    Card(String),
    /// An arrow.
    Arrow(String),
}

/// What the pointer is over this frame.
struct Pointer {
    /// On screen (where a drag started, while it starts).
    screen: Option<Pos2>,
    /// In canvas units.
    at: Option<Pos2>,
    /// The card under it.
    hovered: Option<String>,
    /// The card whose handles show: the one under the pointer, else the selected one.
    handle_card: Option<String>,
    /// Over one of its side dots, or its resize corner.
    on_side: Option<&'static str>,
    on_corner: bool,
    /// Over an end of the selected arrow: whether the end it reaches.
    on_end: Option<bool>,
}

/// The inside of a card: where it is written in, with what.
struct Inside {
    /// Nothing painted past the card.
    clip: egui::Painter,
    /// The card less its padding.
    inner: Rect,
    font: egui::FontId,
    ink: Color32,
}

impl Inside {
    /// Write `text` at `at`, wrapped in the card; how tall it is.
    fn write(&self, at: Pos2, text: &str, font: egui::FontId, color: Color32) -> f32 {
        let format = egui::TextFormat { font_id: font, color, ..Default::default() };
        let mut job = LayoutJob::single_section(text.to_string(), format);
        job.wrap = TextWrapping { max_width: self.inner.width().max(10.0), ..Default::default() };
        let galley = self.clip.layout_job(job);
        let height = galley.size().y;
        self.clip.galley(at, galley, self.ink);
        height
    }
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
    /// What is selected (the first, when several cards are).
    pub selected: Option<Selected>,
    /// The other cards selected, beside `selected`.
    also: Vec<String>,
    /// What moves with the dragged card, and by how much so far (canvas units).
    carried: Vec<String>,
    offset: Vec2,
    /// The box being drawn, its other corner.
    band_to: Option<Pos2>,
    /// The label being written in the arrow's menu.
    pub(crate) arrow_label: String,
    /// A text card being written in: its id and text.
    editing: Option<(String, String)>,
    focus_editor: bool,
    /// The first lines of the notes on cards, by file (read again when the vault's files change).
    previews: HashMap<String, String>,
    previews_for: u64,
    embeds: crate::embeds::Embeds,
    rect: Rect,
    /// The last place a command asked to show ([`pyrite_engine::canvas::Focus`]), shown once.
    seen_focus: Option<u64>,
    /// A narrow window's (a phone's): the board's buttons in a column at its right edge, as
    /// Obsidian's on a phone, clear of the navigation bar at the bottom.
    pub column: bool,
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
            also: Vec::new(),
            carried: Vec::new(),
            offset: Vec2::ZERO,
            band_to: None,
            arrow_label: String::new(),
            editing: None,
            focus_editor: false,
            previews: HashMap::new(),
            previews_for: u64::MAX,
            embeds: crate::embeds::Embeds::default(),
            rect: Rect::NOTHING,
            seen_focus: None,
            column: false,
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

    /// The cards selected.
    pub fn selected_cards(&self) -> Vec<String> {
        let first = match &self.selected {
            Some(Selected::Card(id)) => Some(id.clone()),
            _ => None,
        };
        first.into_iter().chain(self.also.iter().cloned()).collect()
    }

    /// Nothing selected.
    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.also.clear();
    }

    /// What Delete removes: what is selected.
    pub fn delete_selected(&mut self) -> Option<CanvasAsk> {
        if !self.also.is_empty() {
            let ids = self.selected_cards();
            self.clear_selection();
            return Some(CanvasAsk::Run("canvas.removeCards", json!({"ids": ids})));
        }
        match self.selected.take()? {
            Selected::Card(id) => Some(CanvasAsk::Run("canvas.removeCard", json!({"id": id}))),
            Selected::Arrow(id) => Some(CanvasAsk::Run("canvas.disconnect", json!({"id": id}))),
        }
    }

    /// Where the board was last drawn, on screen.
    pub fn view_rect(&self) -> Rect {
        self.rect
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
        match c.bounds() {
            Some(b) => self.fit_to(r, b),
            None => {
                self.center = Vec2::ZERO;
                self.zoom = 1.0;
            }
        }
    }

    /// `b` (board units) whole in view, no closer than its own size.
    fn fit_to(&mut self, r: Rect, (x0, y0, x1, y1): pyrite_engine::canvas::layout::Bounds) {
        let (w, h) = ((x1 - x0) as f32 + 120.0, (y1 - y0) as f32 + 120.0);
        self.zoom = (r.width() / w.max(1.0)).min(r.height() / h.max(1.0)).clamp(ZOOM.0, 1.0);
        self.center = vec2((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
    }

    /// The card's rectangle, live while it is dragged.
    fn rect_of(&self, c: &Card) -> Rect {
        match &self.live {
            Some((id, r)) if *id == c.id => *r,
            _ if self.carried.contains(&c.id) => card_rect(c).translate(self.offset),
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

    /// The first lines of the note `file`, or of its part `subpath` (`#Heading`, `#^block`).
    fn preview(&mut self, s: &Session, file: &str, subpath: Option<&str>) -> String {
        if self.previews_for != s.files_version {
            self.previews_for = s.files_version;
            self.previews.clear();
        }
        let key = format!("{file}{}", subpath.unwrap_or(""));
        if let Some(t) = self.previews.get(&key) {
            return t.clone();
        }
        let part = subpath.map(|p| p.trim_start_matches('#'));
        if file.to_ascii_lowercase().ends_with(".base") {
            let text = crate::query_block::base_text(s, file, part.filter(|p| !p.is_empty()));
            self.previews.insert(key, text.clone());
            return text;
        }
        let text = s
            .vault_root
            .as_ref()
            .and_then(|root| pyrite_engine::io::open_path(&s.access, &root.join(file)).ok())
            .map(|(doc, _)| {
                let lines = pyrite_engine::cmd::preview::section(&doc, part);
                lines
                    .take(40)
                    .filter_map(|i| doc.block(i))
                    .map(|b| b.content().to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_else(|| pyrite_i18n::fill(tr("“{file}” is not in the vault"), &[("file", &file)]));
        self.previews.insert(key, text.clone());
        text
    }

    /// Draw the board in `ui`'s remaining space; what the user asked for, if anything.
    ///
    /// Each frame: the plane, what the pointer is over (`CanvasPane::point`), the mouse
    /// (`CanvasPane::mouse`: drags, clicks, zoom), the board painted (groups, arrows, cards,
    /// the handles, an arrow being drawn), the card being written in, the buttons.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<CanvasAsk> {
        let view = s.tab.canvas.as_ref()?;
        if self.key.as_ref() != Some(&view.path) {
            self.key = Some(view.path.clone());
            self.fitted = false;
            self.selected = None;
            self.editing = None;
            self.drag = None;
            self.live = None;
            self.seen_focus = None;
        }
        let board = &view.canvas;
        let cards: HashMap<&str, &Card> = board.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let r = ui.available_rect_before_wrap();
        self.rect = r;
        if !self.fitted {
            self.fit(r, board);
        }
        // A command asked to show a place or select cards (a group, the copies just made).
        if let Some(f) = view.focus.as_ref().filter(|f| self.seen_focus != Some(f.serial)) {
            self.seen_focus = Some(f.serial);
            if let Some(b) = f.bounds {
                self.fit_to(r, b);
            }
            if !f.select.is_empty() {
                self.set_selection(f.select.iter().filter(|id| cards.contains_key(id.as_str())).cloned().collect());
            }
        }
        let rules = Rules {
            snap: pyrite_engine::cmd::canvas_arrange::snap(s),
            read_only: view.read_only,
            wheel_pans: s.options.canvas_wheel == pyrite_engine::options::CanvasWheel::Pan,
        };
        let resp = ui.allocate_rect(r, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(r);
        let bg = look.style(&[CANVAS]);
        paint_box(&painter, r, &bg);
        self.paint_plane(&painter, r, &bg);
        let at = self.point(ui, &resp, r, board, &cards);
        let mut ask = self.mouse(ui, &resp, r, board, &cards, &at, rules);

        // Groups, arrows, cards.
        let font_scale = self.zoom.clamp(0.0, 2.5);
        let hovered = at.hovered.as_deref();
        for c in board.nodes.iter().filter(|n| n.kind == "group") {
            self.paint_card(ui, &painter, look, s, r, c, hovered, font_scale);
        }
        self.paint_arrows(&painter, look, r, board, &cards, &bg);
        for c in board.nodes.iter().filter(|n| n.kind != "group") {
            self.paint_card(ui, &painter, look, s, r, c, hovered, font_scale);
        }
        self.paint_handles(&painter, look, &resp, r, board, &cards, &at, &bg);
        let mut menu_ask = None;
        crate::menu::show(egui::Popup::context_menu(&resp), |ui| menu_ask = self.menu(ui, look, s, board));
        ask = ask.or(menu_ask);
        if let Some(edited) = self.write_in_card(ui, r, &cards) {
            ask = Some(edited);
        }
        // An empty board says how to use it (by touch: Obsidian's help card on a phone).
        if board.nodes.is_empty() {
            self.empty_hint(ui, look, r);
        }
        // A finger has no right click at hand: the selected cards get a bar of their own.
        let mut card_bar = None;
        if look.finger && self.editing.is_none() && self.drag.is_none() {
            card_bar = self.card_bar(ui, look, r, &cards, &resp, rules.read_only);
        }
        // The board's buttons, at the bottom (in a column at the right on a phone).
        let bar = self.buttons(ui, look, s, r, rules.read_only);
        ask.or(card_bar).or(bar)
    }

    /// How to use an empty board, in its middle.
    fn empty_hint(&self, ui: &egui::Ui, look: &mut Look, r: Rect) {
        let text = if look.finger {
            tr("Drag to move around, pinch to zoom, touch and hold to add a card")
        } else {
            tr("Double-click to add a card; right-click for more")
        };
        let style = look.style(&[CANVAS]);
        let colour = crate::look::color(style.color).gamma_multiply(0.6);
        let font = egui::TextStyle::Body.resolve(ui.style());
        // Clear of the buttons' column at the right, on a phone.
        let room = if self.column { r.with_max_x(r.right() - COLUMN_ROOM) } else { r };
        let wrap = (room.width() - 48.0).clamp(120.0, 360.0);
        let mut job = LayoutJob::simple(text.to_string(), font, colour, wrap);
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        let at = pos2(room.center().x, room.center().y - galley.size().y / 2.0);
        ui.painter().with_clip_rect(r).galley(at, galley, colour);
    }

    /// Over the selected cards, by touch: remove them, zoom to them, write in a text card, ⋮
    /// their menu (colours, alignment…), as Obsidian's floating bar on a phone.
    fn card_bar(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        r: Rect,
        cards: &HashMap<&str, &Card>,
        resp: &egui::Response,
        read_only: bool,
    ) -> Option<CanvasAsk> {
        let ids = self.selected_cards();
        let around = ids
            .iter()
            .filter_map(|id| cards.get(id.as_str()))
            .map(|c| self.to_screen_rect(r, self.rect_of(c)))
            .reduce(|a, b| a.union(b))?;
        let text_card = match ids.as_slice() {
            [one] => cards.get(one.as_str()).filter(|c| c.kind == "text").map(|c| (one.clone(), c.text.clone())),
            _ => None,
        };
        let side = BOARD_BUTTON.min(36.0);
        let count = if text_card.is_some() { 4.0 } else { 3.0 };
        let gap = ui.spacing().item_spacing.x;
        let size = vec2(count * (side + gap) + 12.0, side + 12.0);
        // Above the cards, else under them, clear of their side handles; inside the board.
        let gap = HANDLE * 2.0 + 4.0;
        let above = around.top() - size.y - gap > r.top();
        let y = if above { around.top() - size.y - gap } else { (around.bottom() + gap).min(r.bottom() - size.y) };
        let x = (around.center().x - size.x / 2.0).clamp(r.left(), (r.right() - size.x).max(r.left()));
        let area = Rect::from_min_size(pos2(x, y), size);
        let frame_style = look.style(&[Node::new("palette")]);
        let mut ask = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let shown = crate::look::frame(&frame_style).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if icon_button(ui, look, "trash", tr("Remove Cards"), !read_only, side).clicked() && !read_only {
                        ask = Some(CanvasAsk::Run("canvas.removeCards", json!({"ids": ids})));
                    }
                    if icon_button(ui, look, "zoom-in", tr("Zoom to Selection"), true, side).clicked() {
                        ask = Some(CanvasAsk::Run("canvas.zoomToSelection", json!({"ids": ids})));
                    }
                    if let Some((id, text)) = &text_card
                        && icon_button(ui, look, "edit", tr("Edit"), !read_only, side).clicked()
                        && !read_only
                    {
                        self.start_edit(id.clone(), text.clone().unwrap_or_default());
                    }
                    if icon_button(ui, look, "menu", tr("More options"), true, side).clicked() {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(resp));
                    }
                });
            });
            crate::look::paint_borders(ui.painter(), shown.response.rect, &frame_style);
        });
        ask
    }

    /// The dotted plane under the board (no dots when zoomed out too far).
    fn paint_plane(&self, painter: &egui::Painter, r: Rect, bg: &ComputedStyle) {
        let step = 24.0 * self.zoom;
        if step < 8.0 {
            return;
        }
        let dot = tint(bg.color, bg);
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

    /// What the pointer is over: the card under it, and the handles (side dots, the corner)
    /// of that card or of the selected one.
    fn point(
        &self,
        ui: &egui::Ui,
        resp: &egui::Response,
        r: Rect,
        board: &Canvas,
        cards: &HashMap<&str, &Card>,
    ) -> Pointer {
        // A drag starts where the button went down, not where the pointer is once it moved.
        let pressed_at = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()) } else { None };
        // A finger lifted has no hover any more: where it touched, for the tap's click.
        let screen = pressed_at
            .or(resp.hover_pos())
            .or_else(|| resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.secondary_clicked()))
            .filter(|_| self.editing.is_none() || self.drag.is_some() || pressed_at.is_some());
        let at = screen.map(|p| self.to_canvas(r, p));
        let hovered = at.and_then(|p| self.card_at(board, p)).map(|c| c.id.clone());
        let handle_card = hovered.clone().or_else(|| match &self.selected {
            Some(Selected::Card(id)) => Some(id.clone()),
            _ => None,
        });
        let mut on_side: Option<&'static str> = None;
        let mut on_corner = false;
        if let (Some(id), Some(p)) = (&handle_card, screen)
            && let Some(c) = cards.get(id.as_str())
        {
            let sr = self.to_screen_rect(r, self.rect_of(c));
            for side in pyrite_engine::canvas::SIDES {
                if anchor(sr, side).0.distance(p) <= HANDLE {
                    on_side = Some(side);
                }
            }
            on_corner = sr.right_bottom().distance(p) <= HANDLE * 1.5;
        }
        let on_end = match (&self.selected, screen) {
            (Some(Selected::Arrow(id)), Some(p)) => board.edges.iter().find(|e| e.id == *id).and_then(|e| {
                let [start, _, _, end] = self.curve(r, cards, e)?;
                if end.distance(p) <= HANDLE * 1.5 {
                    Some(true)
                } else {
                    (start.distance(p) <= HANDLE * 1.5).then_some(false)
                }
            }),
            _ => None,
        };
        Pointer { screen, at, hovered, handle_card, on_side, on_corner, on_end }
    }

    /// The mouse: a drag pans the board, moves a card, resizes it or draws an arrow (the
    /// command runs when it ends; until then only the picture moves); a click selects a card
    /// or an arrow; a double click writes in a text card, opens a note or a link, or adds a
    /// card on the board; scrolling zooms around the pointer (or moves the board: Settings ›
    /// Canvas).
    fn mouse(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        r: Rect,
        board: &Canvas,
        cards: &HashMap<&str, &Card>,
        at: &Pointer,
        rules: Rules,
    ) -> Option<CanvasAsk> {
        let shift = ui.input(|i| i.modifiers.shift);
        let mut ask = self.drag(resp, r, board, cards, at, shift, rules);
        if resp.clicked() && self.editing.is_none() {
            if let (true, Some(id)) = (shift, &at.hovered) {
                self.toggle(id);
            } else {
                self.select_at(r, board, cards, at);
            }
        }
        // The middle button opens a note's card or a link's, as it opens a link in a note.
        if resp.middle_clicked() && self.editing.is_none() {
            let card = at.hovered.as_deref().and_then(|id| cards.get(id));
            ask = card.and_then(|c| match c.kind.as_str() {
                "file" => c.file.clone().map(CanvasAsk::Open),
                "link" => c.url.clone().map(CanvasAsk::Url),
                _ => None,
            });
        }
        // A right click on something outside the selection selects it, for its menu.
        if resp.secondary_clicked() && self.editing.is_none() {
            let held = at.hovered.as_ref().is_some_and(|id| self.selected_cards().contains(id));
            if !held {
                self.select_at(r, board, cards, at);
            }
            if let Some(Selected::Arrow(id)) = &self.selected {
                let label = board.edges.iter().find(|e| e.id == *id).and_then(|e| e.label.clone());
                self.arrow_label = label.unwrap_or_default();
            }
        }
        if resp.double_clicked() && self.editing.is_none() {
            match at.hovered.as_deref().and_then(|id| cards.get(id)) {
                // A read-only board opens its cards, and writes nothing.
                Some(c) if c.kind == "text" && rules.read_only => {}
                Some(c) if c.kind == "text" => self.start_edit(c.id.clone(), c.text.clone().unwrap_or_default()),
                Some(c) if c.kind == "file" => ask = c.file.clone().map(CanvasAsk::Open),
                Some(c) if c.kind == "link" => ask = c.url.clone().map(CanvasAsk::Url),
                Some(_) => {}
                None if rules.read_only => {}
                None => {
                    if let Some(p) = at.at {
                        ask = Some(CanvasAsk::AddAndEdit((p.x - 125.0).round() as i64, (p.y - 30.0).round() as i64));
                    }
                }
            }
        }
        if resp.hovered() {
            // The wheel zooms, or moves the board (Settings › Canvas); Ctrl with it, which egui
            // reads as a zoom, and two fingers pinched, zoom either way.
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let factor = if rules.wheel_pans {
                self.center -= scroll / self.zoom;
                pinch
            } else {
                (scroll.y * 0.0015).exp() * pinch
            };
            if (factor - 1.0).abs() > 1e-4
                && let Some(p) = resp.hover_pos()
            {
                let before = self.to_canvas(r, p);
                self.zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
                let after = self.to_canvas(r, p);
                self.center += before.to_vec2() - after.to_vec2();
            }
        }
        if rules.read_only {
            if at.hovered.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        } else if at.on_side.is_some() || at.on_corner {
            let icon = if at.on_corner { egui::CursorIcon::ResizeSouthEast } else { egui::CursorIcon::Crosshair };
            ui.ctx().set_cursor_icon(icon);
        } else if at.hovered.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        ask
    }

    /// Select only what lies at the pointer.
    fn select_at(&mut self, r: Rect, board: &Canvas, cards: &HashMap<&str, &Card>, at: &Pointer) {
        self.also.clear();
        self.selected = match (&at.hovered, at.screen) {
            (Some(id), _) => Some(Selected::Card(id.clone())),
            (None, Some(p)) => self.arrow_at(r, board, cards, p).map(|e| Selected::Arrow(e.id.clone())),
            _ => None,
        };
    }

    /// Add a card to the selection, or take it out.
    fn toggle(&mut self, id: &str) {
        let cards = self.selected_cards();
        if cards.iter().any(|c| c == id) {
            let rest: Vec<String> = cards.into_iter().filter(|c| c != id).collect();
            self.set_selection(rest);
        } else {
            let more = cards.into_iter().chain([id.to_string()]).collect();
            self.set_selection(more);
        }
    }

    fn set_selection(&mut self, mut cards: Vec<String>) {
        self.selected = (!cards.is_empty()).then(|| Selected::Card(cards.remove(0)));
        self.also = cards;
    }

    /// A drag: what it does is decided where it starts (a side dot: an arrow; the corner: a
    /// resize; a card: a move; the board: a pan), the picture follows it, and its end asks
    /// for the command.
    fn drag(
        &mut self,
        resp: &egui::Response,
        r: Rect,
        board: &Canvas,
        cards: &HashMap<&str, &Card>,
        at: &Pointer,
        shift: bool,
        rules: Rules,
    ) -> Option<CanvasAsk> {
        if resp.drag_started() && self.editing.is_none() {
            self.drag = Some(self.started(board, cards, at, shift, rules));
        }
        let p = resp.interact_pointer_pos().map(|p| self.to_canvas(r, p));
        if resp.dragged() {
            self.dragged(resp.drag_delta(), p, board, cards, rules);
        }
        let mut ask = None;
        if resp.drag_stopped() {
            ask = self.drag.take().and_then(|drag| self.dropped(drag, p, board));
            // The card stays where it was dropped until the command's answer redraws it.
            if ask.is_none() {
                self.live = None;
            }
        }
        if ask.is_none() && self.drag.is_none() && !resp.dragged() {
            self.live = self.live.take().filter(|_| resp.drag_stopped());
            if self.live.is_none() {
                self.carried.clear();
            }
        }
        ask
    }

    /// What the drag starting at the pointer does; a card pressed is selected, with what it
    /// carries.
    fn started(
        &mut self,
        board: &Canvas,
        cards: &HashMap<&str, &Card>,
        at: &Pointer,
        shift: bool,
        rules: Rules,
    ) -> Drag {
        let empty = if shift { Drag::Band { from: at.at.unwrap_or_default() } } else { Drag::Pan };
        // A read-only board pans and selects; nothing on it moves.
        if rules.read_only {
            return empty;
        }
        if let (Some(Selected::Arrow(id)), Some(head)) = (&self.selected, at.on_end) {
            return Drag::Reattach { id: id.clone(), head };
        }
        match (&at.handle_card, at.on_side, at.on_corner, &at.hovered) {
            (Some(id), Some(side), _, _) => Drag::Connect { from: id.clone(), side },
            (Some(id), None, true, _) => Drag::Resize { id: id.clone() },
            (_, _, _, Some(id)) => {
                let grab = match (cards.get(id.as_str()), at.at) {
                    (Some(c), Some(p)) => p - card_rect(c).min,
                    _ => Vec2::ZERO,
                };
                if !self.selected_cards().contains(id) {
                    self.set_selection(vec![id.clone()]);
                }
                self.carried = pyrite_engine::canvas::inside(board, &self.selected_cards());
                self.offset = Vec2::ZERO;
                Drag::Move { id: id.clone(), grab }
            }
            _ => empty,
        }
    }

    /// The picture follows the drag going on: moved by `delta` on screen, now at `p`.
    fn dragged(&mut self, delta: Vec2, p: Option<Pos2>, board: &Canvas, cards: &HashMap<&str, &Card>, rules: Rules) {
        match (&self.drag, p) {
            (Some(Drag::Pan), _) => self.center -= delta / self.zoom,
            (Some(Drag::Band { .. }), Some(p)) => self.band_to = Some(p),
            (Some(Drag::Move { id, grab }), Some(p)) => {
                if let Some(c) = cards.get(id.as_str()) {
                    let offset = self.snapped_move((p - *grab) - card_rect(c).min, board, cards, rules);
                    self.live = Some((id.clone(), card_rect(c).translate(offset)));
                    self.offset = offset;
                }
            }
            (Some(Drag::Resize { id }), Some(p)) => {
                if let Some(c) = cards.get(id.as_str()) {
                    let min = card_rect(c).min;
                    self.live =
                        Some((id.clone(), Rect::from_min_size(min, self.snapped_size(id, min, p, board, rules))));
                }
            }
            _ => {}
        }
    }

    /// How far on the board what is within the snapping distance on screen may be.
    fn slop(&self) -> i64 {
        (SNAP_SLOP / self.zoom).round().max(1.0) as i64
    }

    /// The cards carried moved by `offset`, in whole units, as the command moves them: what
    /// snaps is where it lands. Snapped, as one, onto the grid or another card's edge.
    fn snapped_move(&self, offset: Vec2, board: &Canvas, cards: &HashMap<&str, &Card>, rules: Rules) -> Vec2 {
        let offset = offset.round();
        let moving = self.carried.iter().filter_map(|id| cards.get(id.as_str()));
        let bounds = pyrite_engine::canvas::layout::union(moving.map(|c| {
            let m = card_rect(c).translate(offset);
            (m.left() as i64, m.top() as i64, m.right() as i64, m.bottom() as i64)
        }));
        let Some(bounds) = bounds.filter(|_| rules.snap.grid || rules.snap.objects) else { return offset };
        let (dx, dy) = pyrite_engine::canvas::layout::snap_move(board, &self.carried, bounds, rules.snap, self.slop());
        offset + vec2(dx as f32, dy as f32)
    }

    /// The size of card `id`, whose top left is `min`, its corner dragged to `p`: snapped as
    /// [`Self::snapped_move`], never too small to be caught again.
    fn snapped_size(&self, id: &str, min: Pos2, p: Pos2, board: &Canvas, rules: Rules) -> Vec2 {
        let size = (p - min).max(MIN_CARD).round();
        if !(rules.snap.grid || rules.snap.objects) {
            return size;
        }
        let sized = (min.x as i64, min.y as i64, (min.x + size.x) as i64, (min.y + size.y) as i64);
        let (dw, dh) = pyrite_engine::canvas::layout::snap_size(board, id, sized, rules.snap, self.slop());
        (size + vec2(dw as f32, dh as f32)).max(MIN_CARD)
    }

    /// The drag ended at `p`: the command it asks for (a box only selects the cards in it).
    fn dropped(&mut self, drag: Drag, p: Option<Pos2>, board: &Canvas) -> Option<CanvasAsk> {
        // The card it was let go on, and its side facing the pointer.
        let onto = || p.and_then(|p| self.card_at(board, p).map(|c| (c.id.clone(), facing(card_rect(c), p))));
        let (id, params) = match drag {
            Drag::Pan => return None,
            Drag::Band { from } => {
                let area = Rect::from_two_pos(from, self.band_to.take()?);
                let held = board.nodes.iter().filter(|c| area.contains_rect(card_rect(c)));
                self.set_selection(held.map(|c| c.id.clone()).collect());
                return None;
            }
            Drag::Move { .. } => {
                self.live.as_ref()?;
                let (dx, dy) = (self.offset.x.round(), self.offset.y.round());
                ("canvas.moveCards", json!({"ids": self.selected_cards(), "dx": dx, "dy": dy}))
            }
            Drag::Resize { id } => {
                let (_, sized) = self.live.as_ref()?;
                let (width, height) = (sized.width().round(), sized.height().round());
                ("canvas.resizeCard", json!({"id": id, "width": width, "height": height}))
            }
            Drag::Reattach { id, head } => {
                let (card, side) = onto()?;
                let (node, sides) = if head { ("to", "toSide") } else { ("from", "fromSide") };
                ("canvas.editArrow", json!({"id": id, node: card, sides: side}))
            }
            Drag::Connect { from, side } => {
                let (to, to_side) = onto().filter(|(to, _)| *to != from)?;
                ("canvas.connect", json!({"from": from, "to": to, "fromSide": side, "toSide": to_side}))
            }
        };
        Some(CanvasAsk::Run(id, params))
    }

    /// The arrow under screen point `p` (within [`ARROW_SLOP`] of its curve).
    fn arrow_at<'b>(&self, r: Rect, board: &'b Canvas, cards: &HashMap<&str, &Card>, p: Pos2) -> Option<&'b Edge> {
        board.edges.iter().find(|e| {
            self.curve(r, cards, e).is_some_and(|pts| {
                let curve = CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::NONE);
                curve.flatten(Some(0.5)).windows(2).any(|w| match w {
                    [a, b] => {
                        egui::emath::Rect::from_two_pos(*a, *b).expand(ARROW_SLOP).contains(p)
                            && dist_to_segment(p, *a, *b) <= ARROW_SLOP
                    }
                    _ => false,
                })
            })
        })
    }

    /// The arrows in view: a curve, a head unless it has none, a label on a patch of the
    /// board's colour.
    fn paint_arrows(
        &self,
        painter: &egui::Painter,
        look: &mut Look,
        r: Rect,
        board: &Canvas,
        cards: &HashMap<&str, &Card>,
        bg: &ComputedStyle,
    ) {
        let arrow = look.style(&[CANVAS, Node::new("arrow")]);
        let arrow_sel = look.style(&[CANVAS, Node::with("arrow", &["is-selected"])]);
        // With many arrows in view (a board seen from afar: thousands), they go into one mesh,
        // in the place of the arrows, as a few straight pieces each: egui's curves cost their
        // tessellation each (5,000 arrows: 9 ms a frame). Close up, the curves are egui's.
        let in_view: Vec<(&Edge, [Pos2; 4])> = board
            .edges
            .iter()
            .filter_map(|e| Some((e, self.curve(r, cards, e)?)))
            // An arrow lies within its control points: off screen, nothing to draw.
            .filter(|(_, pts)| Rect::from_points(pts).expand(16.0).intersects(r))
            .collect();
        let many = in_view.len() > MANY_ARROWS;
        let batch_at = painter.add(Shape::Noop);
        let mut batch = LineBatch::default();
        for (e, pts) in in_view {
            let sel = self.selected == Some(Selected::Arrow(e.id.clone()));
            let st = if sel { &arrow_sel } else { &arrow };
            let c = if sel { tint(st.border_color.top, st) } else { self.arrow_colour(look, e, st) };
            let w = (st.border_width.top * self.zoom.sqrt()).max(1.0);
            let tiny = many && !sel;
            if tiny {
                // Pieces of about ten points along the curve's hull.
                let hull = pts[0].distance(pts[1]) + pts[1].distance(pts[2]) + pts[2].distance(pts[3]);
                let steps = ((hull / 10.0) as usize).clamp(2, 24);
                let mut from = pts[0];
                for k in 1..=steps {
                    let to = bezier(&pts, k as f32 / steps as f32);
                    batch.add(from, to, w, c);
                    from = to;
                }
            } else {
                painter.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(w, c)));
            }
            let head = |tip: Pos2, from: Pos2| {
                let dir = (tip - from).normalized();
                let side = vec2(-dir.y, dir.x);
                let size = (10.0 * self.zoom.sqrt()).clamp(5.0, 16.0);
                [tip, tip - dir * size + side * size * 0.5, tip - dir * size - side * size * 0.5]
            };
            let mut heads = Vec::with_capacity(2);
            if e.to_end.as_deref() != Some("none") {
                heads.push(head(pts[3], pts[2]));
            }
            if e.from_end.as_deref() == Some("arrow") {
                heads.push(head(pts[0], pts[1]));
            }
            for h in heads {
                if tiny {
                    batch.triangle(h, c);
                } else {
                    painter.add(Shape::convex_polygon(h.to_vec(), c, Stroke::NONE));
                }
            }
            if let Some(label) = &e.label {
                let mid =
                    CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::NONE).sample(0.5);
                let font = look.font(bg);
                let galley = painter.layout_no_wrap(label.clone(), font, tint(st.border_color.top, st));
                let lr = Rect::from_center_size(mid, galley.size() + vec2(8.0, 4.0));
                painter.rect_filled(lr, 3.0, color(bg.background));
                painter.galley(lr.min + vec2(4.0, 2.0), galley, Color32::PLACEHOLDER);
            }
        }
        if !batch.is_empty() {
            painter.set(batch_at, batch.into_shape());
        }
    }

    /// An arrow's colour: its own, else `style`'s.
    fn arrow_colour(&self, look: &mut Look, e: &Edge, style: &ComputedStyle) -> Color32 {
        let Some(c) = e.color.as_deref() else { return tint(style.border_color.top, style) };
        if let Some(rgba) = pyrite_engine::style::value::parse_color(c) {
            return color(rgba);
        }
        let class = format!("color-{c}");
        let st = look.style(&[CANVAS, Node::with("card", &[class.as_str()])]);
        tint(st.border_color.top, &st)
    }

    /// The side dots and the corner of the card under the pointer (not while dragging), and
    /// the arrow being drawn from a side dot.
    fn paint_handles(
        &self,
        painter: &egui::Painter,
        look: &mut Look,
        resp: &egui::Response,
        r: Rect,
        board: &Canvas,
        cards: &HashMap<&str, &Card>,
        at: &Pointer,
        bg: &ComputedStyle,
    ) {
        let st = look.style(&[CANVAS, Node::with("arrow", &["is-selected"])]);
        let dot = tint(st.border_color.top, &st);
        if let Some(c) = at.handle_card.as_deref().and_then(|id| cards.get(id)).filter(|_| self.drag.is_none()) {
            let sr = self.to_screen_rect(r, self.rect_of(c));
            for side in pyrite_engine::canvas::SIDES {
                let (p, _) = anchor(sr, side);
                painter.circle_filled(p, 4.5, color(bg.background));
                painter.circle_stroke(p, 4.5, Stroke::new(1.5, dot));
            }
            let corner = [sr.right_bottom() - vec2(10.0, 3.0), sr.right_bottom() - vec2(3.0, 10.0)];
            painter.line_segment(corner, Stroke::new(1.5, dot));
        }
        if let (Some(Selected::Arrow(id)), None) = (&self.selected, &self.drag)
            && let Some(e) = board.edges.iter().find(|e| e.id == *id)
            && let Some(pts) = self.curve(r, cards, e)
        {
            for p in [pts[0], pts[3]] {
                painter.circle_filled(p, 4.5, color(bg.background));
                painter.circle_stroke(p, 4.5, Stroke::new(1.5, dot));
            }
        }
        if let (Some(Drag::Band { from }), Some(to)) = (&self.drag, self.band_to) {
            let area = Rect::from_two_pos(self.to_screen(r, *from), self.to_screen(r, to));
            painter.rect_stroke(area, 2.0, Stroke::new(1.0, dot), egui::StrokeKind::Middle);
        }
        if let (Some(Drag::Reattach { id, head }), Some(p)) = (&self.drag, resp.interact_pointer_pos())
            && let Some(e) = board.edges.iter().find(|e| e.id == *id)
            && let Some(pts) = self.curve(r, cards, e)
        {
            let fixed = if *head { pts[0] } else { pts[3] };
            painter.line_segment([fixed, p], Stroke::new(2.0, dot));
        }
        if let (Some(Drag::Connect { from, side }), Some(p)) = (&self.drag, resp.interact_pointer_pos())
            && let Some(c) = cards.get(from.as_str())
        {
            let (a, n) = anchor(self.to_screen_rect(r, card_rect(c)), side);
            let pts = [a, a + n * 60.0, p, p];
            painter.add(CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(2.0, dot)));
        }
    }

    /// The text card being written in: a text field over it; leaving it asks to save the
    /// text when it changed.
    fn write_in_card(&mut self, ui: &mut egui::Ui, r: Rect, cards: &HashMap<&str, &Card>) -> Option<CanvasAsk> {
        let (id, mut text) = self.editing.take()?;
        let c = cards.get(id.as_str())?;
        let sr = self.to_screen_rect(r, self.rect_of(c)).shrink(4.0);
        let edit = egui::TextEdit::multiline(&mut text).frame(egui::Frame::NONE).desired_width(sr.width());
        let out = ui.put(sr, edit);
        if std::mem::take(&mut self.focus_editor) {
            out.request_focus();
        }
        if !out.lost_focus() {
            self.editing = Some((id, text));
            return None;
        }
        (c.text.as_deref() != Some(text.as_str()))
            .then(|| CanvasAsk::Run("canvas.editCard", json!({"id": id, "text": text})))
    }

    /// One card in view: its box, in its colour, and what it holds, scaled like the board.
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
        let st = self.card_style(look, c, hovered == Some(c.id.as_str()));
        paint_box(painter, sr, &st);
        let mut font = look.font(&st);
        font.size = (font.size * font_scale).max(1.0);
        if font.size < 4.0 {
            return;
        }
        let pad = vec2(st.padding.left, st.padding.top) * self.zoom;
        let inner = Rect::from_min_max(sr.min + pad, sr.max - vec2(st.padding.right, st.padding.bottom) * self.zoom);
        let inside = Inside { clip: painter.with_clip_rect(sr.intersect(r)), inner, font, ink: tint(st.color, &st) };
        match c.kind.as_str() {
            "group" => {
                if let Some(bg) = c.background.as_deref() {
                    self.paint_background(ui, look, s, &inside.clip, sr, bg, c.background_style.as_deref());
                }
                if let Some(label) = &c.label {
                    // Over the group, not in it.
                    let g = painter.layout_no_wrap(label.clone(), inside.font, inside.ink);
                    painter.galley(sr.min - vec2(0.0, g.size().y + 4.0), g, inside.ink);
                }
            }
            "file" => self.paint_file(ui, look, s, c, &inside),
            "link" => {
                let link = look.style(&[crate::editor::EDITOR, Node::with("a", &["external"])]);
                let text = format!("🔗 {}", c.url.as_deref().unwrap_or_default());
                inside.write(inner.min, &text, inside.font.clone(), tint(link.color, &link));
            }
            // (The card being written in shows its field.)
            _ if self.editing.as_ref().is_some_and(|(id, _)| *id == c.id) => {}
            _ => {
                // Rendered as in Reading view.
                let base = look.style(&[crate::editor::EDITOR, Node::new("p")]).font_size.max(1.0);
                let text = c.text.as_deref().unwrap_or_default();
                let job = crate::editor::markdown_job(look, text, inner.width(), inside.font.size / base);
                inside.clip.galley(inner.min, ui.fonts_mut(|f| f.layout_job(job)), inside.ink);
            }
        }
    }

    /// A card's box as the theme draws it: by its kind, its colour and what is done to it.
    fn card_style(&self, look: &mut Look, c: &Card, hovered: bool) -> ComputedStyle {
        let kind = match c.kind.as_str() {
            "file" => "file",
            "link" => "link",
            "group" => "group",
            _ => "text",
        };
        let selected = self.selected == Some(Selected::Card(c.id.clone())) || self.also.contains(&c.id);
        let classes: Vec<&str> =
            [Some(kind), preset(c), selected.then_some("is-selected")].into_iter().flatten().collect();
        let state = if hovered { State::HOVER } else { 0 };
        let mut st = (*look.style(&[CANVAS, Node::with("card", &classes).state(state)])).clone();
        // A colour of its own (`#rrggbb`) rings it.
        if let Some(hex) = c.color.as_deref().filter(|h| h.starts_with('#'))
            && let Some(color) = pyrite_engine::style::value::parse_color(hex)
        {
            let ring = &mut st.border_color;
            (ring.top, ring.right, ring.bottom, ring.left) = (color, color, color, color);
        }
        st.border_radius *= self.zoom.min(1.5);
        st
    }

    /// A card showing a file: its name, then the picture, or the note's text.
    fn paint_file(&mut self, ui: &egui::Ui, look: &mut Look, s: &Session, c: &Card, inside: &Inside) {
        let file = c.file.as_deref().unwrap_or_default();
        let name = file.rsplit('/').next().unwrap_or(file).trim_end_matches(".md");
        let title = egui::FontId { size: inside.font.size * 1.1, ..inside.font.clone() };
        let title_h = inside.write(inside.inner.min, name, title, inside.ink);
        let body = Rect::from_min_max(inside.inner.min + vec2(0.0, title_h + 6.0), inside.inner.max);
        let lower = file.to_ascii_lowercase();
        let is_image = pyrite_engine::attachments::IMAGES.iter().any(|e| lower.ends_with(&format!(".{e}")));
        if !is_image {
            let text = self.preview(s, file, c.subpath.as_deref());
            inside.write(body.min, &text, inside.font.clone(), inside.ink.gamma_multiply(0.8));
        } else if let Some(crate::embeds::Shown::Image(tex, size)) = self.embeds.show(ui, look, s, file, f32::MAX) {
            let k = (body.width() / size.x).min(body.height() / size.y).min(1.0 * self.zoom.max(1.0));
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            inside.clip.image(tex, Rect::from_min_size(body.min, size * k), whole, Color32::WHITE);
        }
    }

    /// A group's picture: covering it (`cover`, the default), whole within it (`ratio`), or
    /// tiled at its own size (`repeat`).
    fn paint_background(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        clip: &egui::Painter,
        sr: Rect,
        file: &str,
        style: Option<&str>,
    ) {
        let Some(crate::embeds::Shown::Image(tex, size)) = self.embeds.show(ui, look, s, file, f32::MAX) else {
            return;
        };
        if size.x < 1.0 || size.y < 1.0 {
            return;
        }
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        match style {
            Some("repeat") => {
                let tile = size * self.zoom;
                let (cols, rows) = ((sr.width() / tile.x).ceil() as usize, (sr.height() / tile.y).ceil() as usize);
                if tile.x < 2.0 || tile.y < 2.0 || cols.saturating_mul(rows) > 2000 {
                    return;
                }
                for row in 0..rows {
                    for col in 0..cols {
                        let at = sr.min + vec2(col as f32 * tile.x, row as f32 * tile.y);
                        clip.image(tex, Rect::from_min_size(at, tile), uv, Color32::WHITE);
                    }
                }
            }
            Some("ratio") => {
                let k = (sr.width() / size.x).min(sr.height() / size.y);
                clip.image(tex, Rect::from_center_size(sr.center(), size * k), uv, Color32::WHITE);
            }
            _ => {
                let k = (sr.width() / size.x).max(sr.height() / size.y);
                clip.image(tex, Rect::from_center_size(sr.center(), size * k), uv, Color32::WHITE);
            }
        }
    }

    /// The buttons under the board: a card, a note, a medium of the vault, fit, undo, redo.
    fn buttons(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        r: Rect,
        read_only: bool,
    ) -> Option<CanvasAsk> {
        let frame_style = look.style(&[Node::new("palette")]);
        let pad = frame_style.padding.left + frame_style.padding.right + frame_style.border_width.left * 2.0;
        let gap = ui.spacing().item_spacing.x;
        // Big buttons, smaller on a narrow board so that the six fit; on a phone, in a column
        // at the right edge, in the middle of its height.
        let area = if self.column {
            let side = ((r.height() - 20.0 - pad) / 6.0 - gap).clamp(20.0, COLUMN_BUTTON);
            let w = side + frame_style.padding.left + frame_style.padding.right + 4.0;
            let h = 6.0 * (side + gap) + frame_style.padding.top + frame_style.padding.bottom;
            (Rect::from_min_size(pos2(r.right() - w - 8.0, r.center().y - h / 2.0), vec2(w, h)), side)
        } else {
            let side = ((r.width() - 20.0 - pad) / 6.0 - gap).clamp(20.0, BOARD_BUTTON);
            let w = 6.0 * (side + gap) + pad;
            let h = side + frame_style.padding.top + frame_style.padding.bottom + 4.0;
            (Rect::from_min_size(pos2(r.center().x - w / 2.0, r.bottom() - h - 12.0), vec2(w, h)), side)
        };
        let (area, side) = area;
        let layout = if self.column {
            egui::Layout::top_down(egui::Align::Center)
        } else {
            egui::Layout::left_to_right(egui::Align::Center)
        };
        let mut ask = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let shown = crate::look::frame(&frame_style).show(ui, |ui| {
                ui.with_layout(layout, |ui| {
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
                            0 | 1 | 5 => !read_only,
                            3 => s.tab.canvas.as_ref().is_some_and(|c| !c.undo.is_empty() && !read_only),
                            4 => s.tab.canvas.as_ref().is_some_and(|c| !c.redo.is_empty() && !read_only),
                            _ => true,
                        };
                        if icon_button(ui, look, icon, tr(tip), enabled, side).clicked() && enabled {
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
    let button = crate::button::IconButton::new(Node::new("toolbar"), icon, tip, side);
    button.inset(side / 8.0).enabled(enabled).show(ui, look)
}

/// The side of a button of the board's column on a phone (a finger's, smaller than a
/// computer's bar), and the room the column takes at the right.
const COLUMN_BUTTON: f32 = 40.0;
const COLUMN_ROOM: f32 = COLUMN_BUTTON + 32.0;

/// More arrows in view than this are drawn as straight pieces in one mesh ([`LineBatch`]).
const MANY_ARROWS: usize = 300;

/// The point at `t` (0 to 1) of a cubic Bézier curve.
fn bezier(p: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    pos2(a * p[0].x + b * p[1].x + c * p[2].x + d * p[3].x, a * p[0].y + b * p[1].y + c * p[2].y + d * p[3].y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The straight pieces of a batched arrow start and end where its curve does, and follow
    /// it in between.
    #[test]
    fn a_batched_arrow_follows_its_curve() {
        let p = [pos2(0.0, 0.0), pos2(0.0, 10.0), pos2(10.0, 10.0), pos2(10.0, 0.0)];
        assert_eq!(bezier(&p, 0.0), p[0]);
        assert_eq!(bezier(&p, 1.0), p[3]);
        let mid = bezier(&p, 0.5);
        assert!((mid.x - 5.0).abs() < 1e-4 && (mid.y - 7.5).abs() < 1e-4, "{mid:?}");
    }
}
