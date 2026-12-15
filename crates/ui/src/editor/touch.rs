//! A phone's selection by touch (#35, M13), as Android's: a handle under each end of the
//! selection, dragged to move that end; a handle under the caret a tap placed, for a while,
//! dragged to move the caret; and over the selection the text bar: Cut, Copy, Paste, Share,
//! Select all, and ⋮ for the note's menu. NativeActivity draws no text field, so none of
//! Android's own shows: these are drawn here, in the theme's selection colour.

use egui::{Align2, Pos2, Rect, Sense, Vec2, pos2, vec2};
use pyrite_engine::model::{Document, Pos};
use pyrite_engine::render::Mode;
use pyrite_engine::{Selection, Session};
use pyrite_i18n::tr;

use super::hit::hit_lines;
use super::layout::Line;
use super::{Action, Editor, View};
use crate::look::FINGER;

/// A handle's radius (its round part).
const RADIUS: f32 = 11.0;
/// How long the caret's handle shows after a tap, untouched (seconds), as Android's.
const CARET_HANDLE_SECONDS: f64 = 4.0;
/// How near the view's top or bottom a dragged handle scrolls the note, and how far a frame.
const EDGE: f32 = 32.0;
const EDGE_STEP: f32 = 12.0;
/// The room between the text bar and the selection's lines.
const BAR_GAP: f32 = 8.0;

/// Which handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Which {
    /// The selection's start (drawn left of it).
    Start,
    /// Its end (drawn right of it).
    End,
    /// The caret's.
    Caret,
}

/// A handle held by the finger.
#[derive(Clone, Copy, Debug)]
struct Held {
    which: Which,
    /// The selection's other end, which stays.
    fixed: Pos,
    /// The finger's place from the point of the text it moves: the finger keeps its hold, the
    /// text under it stays in view.
    grab: Vec2,
}

/// The touch state kept between frames.
#[derive(Default)]
pub(super) struct Touch {
    held: Option<Held>,
    /// The caret's handle shows: for this caret, until this time.
    caret: Option<(Pos, f64)>,
    /// The text bar shows at the caret (its handle tapped): Paste, Select all.
    caret_bar: Option<Pos>,
    /// The bar was used, or put away, for this selection: it shows again when the selection
    /// changes.
    dismissed: Option<Selection>,
    /// The note was tapped at the last frame: the caret it placed gets its handle.
    tapped: bool,
    /// Where the handles' round parts were drawn, in the order shown (tests drag them).
    knobs: Vec<Pos2>,
    /// The bar's ⋮ list (the apps that act on a text) is open, for this selection.
    overflow: Option<Selection>,
}

impl Touch {
    /// The caret's handle shows at `at` from `now` for a while; a repaint is asked for when it
    /// goes (once: asked at every frame, a window under test never rested).
    fn show_caret(&mut self, ctx: &egui::Context, at: Pos, now: f64) {
        self.caret = Some((at, now + CARET_HANDLE_SECONDS));
        ctx.request_repaint_after_secs(CARET_HANDLE_SECONDS as f32);
    }
}

/// The caret's rectangle at `at`, if its line is laid out.
fn caret_at(lines: &[Line], doc: &Document, at: Pos) -> Option<Rect> {
    let line = lines.iter().find(|l| l.block == at.block)?;
    let text = doc.block(at.block).map_or("", |b| b.text.as_str());
    Some(line.caret_rect(text, at.off))
}

/// Where a handle's round part is, under the caret rectangle `r`.
fn knob(which: Which, r: Rect) -> Pos2 {
    let (x, y) = (r.center().x, r.bottom());
    match which {
        Which::Start => pos2(x - RADIUS, y + RADIUS),
        Which::End => pos2(x + RADIUS, y + RADIUS),
        Which::Caret => pos2(x, y + RADIUS * std::f32::consts::SQRT_2),
    }
}

/// Paint a handle: a round part, its corner on the caret's foot (Android's drop).
fn paint_handle(painter: &egui::Painter, which: Which, r: Rect, ink: egui::Color32) {
    let (x, y) = (r.center().x, r.bottom());
    let c = knob(which, r);
    painter.circle_filled(c, RADIUS, ink);
    match which {
        Which::Start => {
            painter.rect_filled(Rect::from_min_max(pos2(x - RADIUS, y), pos2(x, y + RADIUS)), 0.0, ink);
        }
        Which::End => {
            painter.rect_filled(Rect::from_min_max(pos2(x, y), pos2(x + RADIUS, y + RADIUS)), 0.0, ink);
        }
        Which::Caret => {
            // The tangents from the tip to the round part, at 45°.
            let side = RADIUS * std::f32::consts::FRAC_1_SQRT_2;
            let points = vec![pos2(x, y), pos2(x + side, c.y - side), pos2(x - side, c.y - side)];
            painter.add(egui::Shape::convex_polygon(points, ink, egui::Stroke::NONE));
        }
    }
}

impl Editor {
    /// Where the touch handles show: the selection's start and end, or the caret's.
    pub fn touch_handles(&self) -> &[Pos2] {
        &self.touch.knobs
    }

    /// The system's Back closes the text bar's ⋮ list, if it is open over `sel`: whether it did.
    pub fn close_text_bar_menu(&mut self, sel: Selection) -> bool {
        self.touch.overflow.take_if(|open| *open == sel).is_some()
    }

    /// The handles and the text bar, on a touch screen; what they ask for. `tapped`: the note
    /// was tapped in this frame; `menu`: the note's context menu, which ⋮ opens.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn touch(
        &mut self,
        ui: &egui::Ui,
        s: &Session,
        lines: &[Line],
        view: View<'_>,
        mode: Mode,
        tapped: bool,
        menu: egui::Id,
    ) -> Option<Action> {
        if !self.keyboard_on_touch || !view.active {
            self.touch = Touch::default();
            return None;
        }
        let editable = mode != Mode::Reading && !view.preview;
        let sel = view.sel;
        let now = ui.input(|i| i.time);
        // A tap placed the caret: it gets its handle (where the note can be edited).
        if std::mem::take(&mut self.touch.tapped) && sel.is_collapsed() && editable {
            self.touch.show_caret(ui.ctx(), sel.focus, now);
            self.touch.caret_bar = None;
        }
        self.touch.tapped = tapped;
        // Typing, a key, anything else moving the caret puts its handle and its bar away.
        if self.touch.held.is_none() {
            if self.touch.caret.is_some_and(|(at, until)| Selection::caret(at) != sel || now > until) {
                self.touch.caret = None;
            }
            if self.touch.caret_bar.is_some_and(|at| Selection::caret(at) != sel) {
                self.touch.caret_bar = None;
            }
        }
        let mut asked = self.handles(ui, lines, view, now);
        if let Some(a) = self.text_bar(ui, s, lines, view, editable, menu) {
            asked = Some(a);
        }
        asked
    }

    /// The selection's handles, or the caret's; dragged, the end they hold follows the finger.
    fn handles(&mut self, ui: &egui::Ui, lines: &[Line], view: View<'_>, now: f64) -> Option<Action> {
        let (doc, sel) = (view.doc, view.sel);
        // Each handle: which, the place of the text it holds, the other end.
        let shown: Vec<(Which, Pos, Pos)> = if !sel.is_collapsed() {
            match self.touch.held {
                // Held, a handle stays the finger's even past the other end.
                Some(h) if h.which != Which::Caret => {
                    let other = if h.which == Which::Start { Which::End } else { Which::Start };
                    vec![(h.which, sel.focus, sel.anchor), (other, sel.anchor, sel.focus)]
                }
                _ => {
                    let (a, b) = sel.ordered();
                    vec![(Which::Start, a, b), (Which::End, b, a)]
                }
            }
        } else if self.touch.caret.is_some() {
            vec![(Which::Caret, sel.focus, sel.focus)]
        } else {
            self.touch.held = None;
            self.touch.knobs.clear();
            return None;
        };
        let ink = ui.visuals().selection.stroke.color;
        let mut asked = None;
        self.touch.knobs.clear();
        for (which, at, other) in shown {
            let Some(r) = caret_at(lines, doc, at) else { continue };
            // Drawn as the end it is now: a handle dragged past the other end turns.
            let drawn = match which {
                Which::Caret => Which::Caret,
                _ if at < other => Which::Start,
                _ => Which::End,
            };
            let c = knob(drawn, r);
            self.touch.knobs.push(c);
            let id = ui.id().with(("touch-handle", which));
            let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(FINGER)), id, Sense::click_and_drag());
            paint_handle(ui.painter(), drawn, r, ink);
            let pointer = resp.interact_pointer_pos();
            if resp.drag_started()
                && let Some(p) = pointer
            {
                self.touch.held = Some(Held { which, fixed: other, grab: p - r.center() });
                self.touch.dismissed = None;
                if which != Which::Caret {
                    // The end held becomes the focus: it is the one that moves.
                    asked = Some(Action::Select(Selection { anchor: other, focus: at }));
                }
            }
            if resp.dragged()
                && let (Some(held), Some(p)) = (self.touch.held.filter(|h| h.which == which), pointer)
            {
                let target = p - held.grab;
                self.scroll_at_edge(ui, target);
                if let Some(pos) = hit_lines(lines, doc, target) {
                    if which == Which::Caret {
                        self.touch.show_caret(ui.ctx(), pos, now);
                        asked = Some(Action::Select(Selection::caret(pos)));
                    } else if pos != held.fixed {
                        // Never down to nothing: a selection keeps a character.
                        asked = Some(Action::Select(Selection { anchor: held.fixed, focus: pos }));
                    }
                }
            }
            if resp.drag_stopped() {
                self.touch.held = None;
                if let Some((at, _)) = self.touch.caret {
                    self.touch.show_caret(ui.ctx(), at, now);
                }
            }
            // The caret's handle tapped: the bar, to paste.
            if which == Which::Caret && resp.clicked() {
                self.touch.caret_bar = if self.touch.caret_bar.is_some() { None } else { Some(at) };
                self.touch.show_caret(ui.ctx(), at, now);
            }
        }
        asked
    }

    /// A handle dragged near the view's top or bottom scrolls the note, to select on.
    fn scroll_at_edge(&self, ui: &egui::Ui, p: Pos2) {
        let Some(view) = self.view_rect else { return };
        let by = if p.y < view.top() + EDGE {
            EDGE_STEP
        } else if p.y > view.bottom() - EDGE {
            -EDGE_STEP
        } else {
            return;
        };
        ui.scroll_with_delta(vec2(0.0, by));
        ui.ctx().request_repaint();
    }

    /// The text bar over the selection (under it at the view's top), or at the caret its
    /// handle was tapped at: what can be done with the text, as Android's.
    fn text_bar(
        &mut self,
        ui: &egui::Ui,
        s: &Session,
        lines: &[Line],
        view: View<'_>,
        editable: bool,
        menu: egui::Id,
    ) -> Option<Action> {
        let (doc, sel) = (view.doc, view.sel);
        let selected = !sel.is_collapsed();
        let at_caret = self.touch.caret_bar.is_some_and(|at| Selection::caret(at) == sel) && editable;
        // Put away while a handle is held, the note scrolls, or the bar was used.
        let quiet = self.touch.held.is_none() && self.scrolled.abs() < 0.5;
        if !(selected || at_caret) || !quiet || self.touch.dismissed == Some(sel) {
            return None;
        }
        if self.touch.dismissed.is_some_and(|d| d != sel) {
            self.touch.dismissed = None;
        }
        let (a, b) = sel.ordered();
        let (start, end) = (caret_at(lines, doc, a), caret_at(lines, doc, b));
        let (top, bottom) = match (start, end) {
            (Some(s), Some(e)) => (s.top().min(e.top()), s.bottom().max(e.bottom())),
            (Some(r), None) | (None, Some(r)) => (r.top(), r.bottom()),
            (None, None) => return None,
        };
        let x = match (start, end) {
            (Some(s), Some(e)) if (s.center().y - e.center().y).abs() < 1.0 => (s.center().x + e.center().x) / 2.0,
            (Some(r), None) | (None, Some(r)) if !selected => r.center().x,
            _ => self.view_rect.map_or(ui.max_rect().center().x, |v| v.center().x),
        };
        let room_above = self.view_rect.is_none_or(|v| top - v.top() > FINGER + 2.0 * BAR_GAP);
        let (place, pivot) = if room_above {
            (pos2(x, top - BAR_GAP), Align2::CENTER_BOTTOM)
        } else {
            // Under the selection's handles.
            (pos2(x, bottom + 2.0 * RADIUS * std::f32::consts::SQRT_2 + BAR_GAP), Align2::CENTER_TOP)
        };
        let share = s.share_sheet && selected;
        let mut rows: Vec<(&str, Option<Action>)> = Vec::new();
        let run = |id: &'static str| Some(Action::Run(id, serde_json::json!({})));
        if selected && editable {
            rows.push((tr("Cut"), run("edit.cut")));
        }
        if selected {
            rows.push((tr("Copy"), run("edit.copy")));
        }
        if editable {
            rows.push((tr("Paste"), run("edit.paste")));
        }
        if share {
            rows.push((tr("Share"), run("edit.shareSelection")));
        }
        rows.push((tr("Select All"), run("select.all")));
        // The apps that act on a text (a phone's: Translate…), by their own names, under ⋮ as
        // in Android's bar (too many for its row), then the note's menu.
        let apps: Vec<(&str, Action)> = if selected {
            s.text_apps
                .iter()
                .map(|app| (app.as_str(), Action::Run("edit.selectionToApp", serde_json::json!({"app": app}))))
                .collect()
        } else {
            Vec::new()
        };
        let overflow = self.touch.overflow == Some(sel) && !apps.is_empty();
        let ctx = ui.ctx().clone();
        let area = egui::Area::new(ui.id().with("text-bar"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(place)
            .constrain(true)
            .show(&ctx, |ui| {
                egui::Frame::menu(ui.style())
                    .show(ui, |ui| {
                        let mut chosen = None;
                        ui.horizontal(|ui| {
                            for (label, action) in rows {
                                let button = egui::Button::new(label).frame(false).min_size(vec2(FINGER, FINGER));
                                if ui.add(button).clicked() {
                                    chosen = Some(action.map_or(Pick::Menu, Pick::Run));
                                }
                            }
                            // ⋮ (drawn: the bundled fonts have no such character).
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(FINGER), Sense::click());
                            let ink = ui.visuals().text_color();
                            for dy in [-6.0, 0.0, 6.0] {
                                ui.painter().circle_filled(r.center() + vec2(0.0, dy), 2.0, ink);
                            }
                            // Read aloud, and found by the tests, by its name.
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("More options"))
                            });
                            if resp.on_hover_text(tr("More options")).clicked() {
                                chosen = Some(if apps.is_empty() { Pick::Menu } else { Pick::More });
                            }
                        });
                        if overflow {
                            ui.separator();
                            for (label, action) in &apps {
                                let button = egui::Button::new(*label).frame(false).min_size(vec2(FINGER, FINGER));
                                if ui.add(button).clicked() {
                                    chosen = Some(Pick::Run(action.clone()));
                                }
                            }
                            let button =
                                egui::Button::new(tr("More options")).frame(false).min_size(vec2(FINGER, FINGER));
                            if ui.add(button).clicked() {
                                chosen = Some(Pick::Menu);
                            }
                        }
                        chosen
                    })
                    .inner
            });
        let chosen = area.inner?;
        if let Pick::More = chosen {
            self.touch.overflow = if overflow { None } else { Some(sel) };
            return None;
        }
        self.touch.overflow = None;
        self.touch.dismissed = Some(sel);
        self.touch.caret_bar = None;
        match chosen {
            Pick::Run(action) => Some(action),
            _ => {
                egui::Popup::open_id(&ctx, menu);
                None
            }
        }
    }
}

/// What the text bar's touch chose.
enum Pick {
    Run(Action),
    /// The note's menu.
    Menu,
    /// ⋮: the apps that act on a text, shown or put away.
    More,
}
