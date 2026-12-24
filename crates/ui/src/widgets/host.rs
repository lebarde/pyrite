//! A module's tree in a panel or a tab: the places a click acts on are egui's, so Tab goes from one
//! to the next, Enter and Space press them, and a screen reader names them. A board of cards is
//! hosted apart: its lanes scroll, and its cards are dragged from one to another.

use std::sync::Arc;

use egui::{Id, Rect, Sense, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::extend::{Action, Card, Lane, Widget};
use pyrite_engine::style::Node;
use serde_json::json;

use super::layout::{Hit, LANE, LANE_GAP, Maker, Piece, Role};
use super::{Act, Drawings};
use crate::look::{Look, paint_box};

/// What was asked of a hosted tree: what to do, in a new tab or not.
pub type Asked = (Act, bool);

/// A card being dragged: its lane and its place in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dragged {
    lane: usize,
    card: usize,
}

/// Where a dragged card would go.
#[derive(Clone, Copy)]
struct Landing {
    lane: usize,
    before: usize,
    /// The line that says so.
    line: Rect,
}

/// A place as egui knows it: pressed by the pointer or the keyboard, named for a screen reader.
fn press(ui: &egui::Ui, hit: &Hit, id: Id) -> egui::Response {
    let resp = ui.interact(hit.rect, id, Sense::click());
    let (kind, on) = match hit.role {
        Role::Button(on) => (egui::WidgetType::Button, on),
        Role::Checkbox(on) => (egui::WidgetType::Checkbox, on),
        Role::Link => (egui::WidgetType::Link, false),
    };
    resp.widget_info(|| egui::WidgetInfo::selected(kind, true, on, &hit.label));
    if resp.has_focus() {
        ui.painter().rect_stroke(hit.rect.expand(1.0), 3.0, ui.visuals().selection.stroke, egui::StrokeKind::Outside);
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hint { resp.on_hover_text(&hit.label) } else { resp }
}

impl Drawings {
    /// Show `widget` here, as wide as there is room; what was asked of it.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        root: Node<'static>,
        widget: &Arc<Widget>,
    ) -> Option<Asked> {
        let laid = self.laid(ui, look, s, root, widget, (ui.available_width(), true));
        let (rect, _) = ui.allocate_exact_size(laid.size(), Sense::hover());
        let pointer = ui.ctx().pointer_hover_pos().filter(|p| ui.clip_rect().contains(*p));
        laid.paint(ui.painter(), rect.min, &s.sound, pointer);
        let mut asked = None;
        for (i, hit) in laid.hits(rect.min, ui.clip_rect()).iter().enumerate() {
            if let Act::Set(field) = &hit.act {
                if let Some(value) = super::controls::show(ui, look, field, hit.rect) {
                    asked = Some((Act::set(field, value), false));
                }
                continue;
            }
            let resp = press(ui, hit, ui.id().with(("widget", i, &hit.label)));
            if let Some(new_tab) = crate::shell::opens(&resp) {
                asked = Some((hit.act.clone(), new_tab));
            }
        }
        if let Some((Act::Flip(id), _)) = asked {
            self.flip(id);
            return None;
        }
        asked
    }

    /// Show the board `widget` in all the room there is; what was asked of it.
    pub fn board(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        root: Node<'static>,
        lanes: &[Lane],
        moves: &str,
    ) -> Option<Asked> {
        let mut asked = None;
        let mut landing = None;
        let held = egui::DragAndDrop::payload::<Dragged>(ui.ctx()).map(|d| *d);
        let area = egui::ScrollArea::horizontal().id_salt(("widget-board", s.tab_id())).auto_shrink([false, false]);
        crate::kinetic::show(ui, area, |ui| {
            let room = ui.available_height();
            ui.spacing_mut().item_spacing.x = LANE_GAP;
            ui.horizontal_top(|ui| {
                ui.add_space(LANE_GAP);
                for (n, lane) in lanes.iter().enumerate() {
                    let at = Place { n, room, held, movable: !moves.is_empty() };
                    let (ask, land) = self.lane(ui, look, s, root, lane, at);
                    asked = ask.or(asked.take());
                    landing = land.or(landing);
                }
            });
        });
        let Some(land) = landing else { return asked };
        ui.painter().rect_filled(land.line, 1.0, ui.visuals().selection.stroke.color);
        let released = ui.input(|i| i.pointer.any_released());
        let Some(from) = held.filter(|_| released) else { return asked };
        egui::DragAndDrop::clear_payload(ui.ctx());
        // Where it is already, nothing moves.
        if from.lane == land.lane && (land.before == from.card || land.before == from.card + 1) {
            return asked;
        }
        let params = json!({"from": from.lane, "card": from.card, "to": land.lane, "before": land.before});
        Some((Act::Run(Action::new(moves, params)), false))
    }

    /// One lane: its name, its cards which scroll, what adds one.
    fn lane(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        root: Node<'static>,
        lane: &Lane,
        at: Place,
    ) -> (Option<Asked>, Option<Landing>) {
        let style = look.style(&[root, Node::new("widget"), Node::new("lane")]);
        let inset = crate::look::inset(&style);
        let width = LANE - inset.sum().x;
        let head = self.piece(ui, look, s, root, |m| m.lane_head(lane, width - 28.0));
        let cards = self.cards(ui, look, s, root, lane, at.n, width);
        let gap = style.font_size * 0.5;
        let foot = if lane.add.is_some() { look.target(style.font_size * 1.8) } else { 0.0 };
        let inside: f32 = cards.iter().map(|c| c.size().y + gap).sum();
        let around = inset.sum().y + head.size().y + foot;
        let height = (around + inside + gap).min(at.room - 4.0).max(around);
        let (rect, _) = ui.allocate_exact_size(vec2(LANE, height), Sense::hover());
        paint_box(ui.painter(), rect, &style);
        let inner = rect - inset;
        head.paint(ui.painter(), inner.min, &s.sound, None);
        let mut asked = self.lane_menu(ui, look, s, lane, at.n, inner);
        let list = Rect::from_min_max(
            pos2(inner.left(), inner.top() + head.size().y),
            pos2(inner.right(), inner.bottom() - foot),
        );
        let pointer = ui.ctx().pointer_interact_pos();
        let over = at.held.is_some() && pointer.is_some_and(|p| rect.contains(p));
        let mut landing = None;
        // (Its own column: the lanes are laid out in a row.)
        let column = egui::UiBuilder::new().max_rect(list).id_salt(("lane", at.n)).layout(crate::mirror::column());
        let mut lane_ui = ui.new_child(column);
        {
            let ui = &mut lane_ui;
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.shrink_clip_rect(list.expand2(vec2(2.0, 0.0)));
            let area = egui::ScrollArea::vertical().id_salt(("lane", s.tab_id(), at.n)).auto_shrink([false, false]);
            crate::kinetic::show(ui, area, |ui| {
                let mut line = |y: f32, before: usize| {
                    let r = Rect::from_min_size(pos2(list.left(), y - gap / 2.0 - 1.0), vec2(width, 2.0));
                    landing = Some(Landing { lane: at.n, before, line: r });
                };
                for (i, (card, piece)) in lane.cards.iter().zip(cards.iter()).enumerate() {
                    ui.add_space(gap);
                    let (r, _) = ui.allocate_exact_size(piece.size(), Sense::hover());
                    if over && i == 0 {
                        line(r.top(), 0);
                    }
                    if over && pointer.is_some_and(|p| p.y > r.center().y) {
                        line(r.bottom() + gap, i + 1);
                    }
                    if r.intersects(ui.clip_rect()) {
                        asked = self.card(ui, look, s, card, piece, r, (at, i)).or(asked.take());
                    }
                }
                if over && lane.cards.is_empty() {
                    line(ui.cursor().top() + gap, 0);
                }
            });
        }
        if let Some(add) = &lane.add {
            let r = Rect::from_min_max(pos2(inner.left(), inner.bottom() - foot), inner.max);
            let label = pyrite_i18n::tr("Add a card");
            let resp = ui.interact(r, ui.id().with(("lane-add", at.n)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            let state = if resp.hovered() || resp.has_focus() { pyrite_engine::style::State::HOVER } else { 0 };
            let button = look.style(&[root, Node::new("widget"), Node::new("button").state(state)]);
            paint_box(ui.painter(), r, &button);
            let ink = crate::look::tint(button.color, &button);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, format!("+  {label}"), look.font(&button), ink);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                asked = Some((Act::Run(add.clone()), false));
            }
        }
        (asked, landing)
    }

    /// The menu of a lane: under its ⋮, or a right click on its name.
    fn lane_menu(
        &self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        lane: &Lane,
        n: usize,
        inner: Rect,
    ) -> Option<Asked> {
        if lane.menu.is_empty() {
            return None;
        }
        let side = 22.0;
        let r = Rect::from_min_size(pos2(inner.right() - side, inner.top()), Vec2::splat(side));
        let resp = ui.interact(r, ui.id().with(("lane-menu", n)), Sense::click());
        let label = pyrite_i18n::tr("More options");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let node = Node::new("button").state(if resp.hovered() || resp.has_focus() {
            pyrite_engine::style::State::HOVER
        } else {
            0
        });
        let style = look.style(&[Node::new("editor"), Node::new("widget"), node]);
        paint_box(ui.painter(), r, &style);
        crate::icons::paint("more", ui.painter(), r.shrink(4.0), crate::look::tint(style.color, &style));
        crate::menu::show(egui::Popup::menu(&resp), |ui| rows(ui, look, s, &lane.menu)).flatten()
    }

    /// A card in its place: dragged, opened by a double click, its menu on a right click or on
    /// Enter.
    fn card(
        &self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        card: &Card,
        piece: &Piece,
        r: Rect,
        (at, i): (Place, usize),
    ) -> Option<Asked> {
        let id = ui.id().with(("card", at.n, i));
        let sense = if at.movable { Sense::click_and_drag() } else { Sense::click() };
        let resp = ui.interact(r, id, sense);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &card.text));
        let held = at.held == Some(Dragged { lane: at.n, card: i });
        let pointer = ui.ctx().pointer_hover_pos().filter(|_| at.held.is_none() && resp.contains_pointer());
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(if held { 0.4 } else { 1.0 });
        piece.paint(&painter, r.min, &s.sound, pointer);
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 4.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
        }
        if at.movable {
            resp.dnd_set_drag_payload(Dragged { lane: at.n, card: i });
            if resp.dragged()
                && let Some(p) = ui.ctx().pointer_interact_pos()
            {
                // It follows the pointer, over everything.
                let over = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
                piece.paint(&over, p - vec2(piece.size().x / 2.0, 12.0), &s.sound, None);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        let mut asked = None;
        for (k, hit) in piece.hits().iter().enumerate() {
            let hit = Hit { rect: hit.rect.translate(r.min.to_vec2()), ..hit.clone() };
            let resp = press(ui, &hit, id.with(("in", k)));
            if let Some(new_tab) = crate::shell::opens(&resp) {
                asked = Some((hit.act, new_tab));
            }
        }
        if asked.is_some() {
            return asked;
        }
        if resp.double_clicked()
            && let Some(open) = &card.open
        {
            return Some((Act::Run(open.clone()), false));
        }
        // Enter and Space press what has the focus: a card's press is its menu.
        let from_keys =
            resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        let toggled = (resp.secondary_clicked() || from_keys).then_some(egui::SetOpenCommand::Toggle);
        crate::menu::show(egui::Popup::menu(&resp).open_memory(toggled), |ui| rows(ui, look, s, &card.menu)).flatten()
    }

    /// A piece laid out now, for this frame.
    fn piece(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        root: Node<'static>,
        make: impl FnOnce(&mut Maker<'_>) -> Piece,
    ) -> Piece {
        let pages = self.pages.get_or_insert_with(|| Box::new(crate::editor::Editor::for_pages()));
        make(&mut Maker { ui, look, s, pages, folds: &self.folds, root, tree: 0, live: false })
    }

    /// A lane's cards laid out, kept until one of them changes.
    fn cards(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        root: Node<'static>,
        lane: &Lane,
        n: usize,
        width: f32,
    ) -> Arc<Vec<Piece>> {
        let key = super::hash_of(&(
            serde_json::to_string(&lane.cards).unwrap_or_default(),
            width.to_bits(),
            look.theme.version(),
            look.fonts_key(),
        ));
        if let Some((known, cards)) = self.lanes.get(&n)
            && *known == key
        {
            return Arc::clone(cards);
        }
        let cards = lane.cards.iter().map(|c| self.piece(ui, look, s, root, |m| m.card(c, width, false))).collect();
        let cards = Arc::new(cards);
        self.lanes.insert(n, (key, Arc::clone(&cards)));
        cards
    }
}

/// Where a lane is, and the card in hand.
#[derive(Clone, Copy)]
struct Place {
    n: usize,
    room: f32,
    held: Option<Dragged>,
    movable: bool,
}

/// The rows of a menu a module made: each named by it, in the user's language.
fn rows(ui: &mut egui::Ui, look: &mut Look, s: &Session, menu: &[(String, Action)]) -> Option<Asked> {
    let mut asked = None;
    for (name, action) in menu {
        let icon = s.registry().get(&action.command).map_or("", |c| c.icon);
        if crate::menu::item(ui, look, icon, name, "", &[], true).clicked() {
            asked = Some((Act::Run(action.clone()), false));
            ui.close();
        }
    }
    asked
}
