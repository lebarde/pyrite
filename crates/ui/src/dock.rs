//! The palette and the chat, one place with two modes at the right of the window: what is typed
//! there runs a command, or asks the assistant; Tab goes from one to the other with the text.
//!
//! The commands pass *over* the note, which doesn't move: one is there a second. The chat is a
//! view of the right panel, which widens and pushes the note: one stays. Escape leaves either,
//! and the panel goes back to its width.

use egui::{Align2, Id, Rect, Sense, vec2};
use pyrite_engine::RightView;
use pyrite_engine::hints::Field;
use pyrite_engine::style::transition::Animated;
use pyrite_engine::style::{Node, State};
use pyrite_i18n::tr;
use serde_json::json;

use crate::chat::ChatAsk;
use crate::look::{self, Look, color};
use crate::palette::Palette;
use crate::shell::BACKLINKS;
use crate::{App, mirror};

/// The right panel's id while it is wide: egui keeps its width apart from the usual one's.
pub(crate) const WIDE: &str = "wide-panel";
/// The wide panel's width at first: this share of the window, between these bounds.
const SHARE: f32 = 0.4;
const LEAST: f32 = 320.0;
const MOST: f32 = 520.0;
/// What is left of the note at least, under the commands.
const LEFT_OF_NOTE: f32 = 40.0;

/// The two modes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Commands,
    Chat,
}

/// The modes' names, the one shown lit, and the key that goes to the other; the one clicked.
pub(crate) fn modes(ui: &mut egui::Ui, look: &mut Look, shown: Mode) -> Option<Mode> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        for (mode, name) in [(Mode::Commands, tr("Commands")), (Mode::Chat, tr("Chat"))] {
            let on = mode == shown;
            let classes: &[&str] = if on { &["is-active"] } else { &[] };
            let rest = look.style(&[BACKLINKS, Node::with("item", classes)]);
            let galley = ui.painter().layout_no_wrap(name.to_string(), look.font(&rest), color(rest.color));
            // As tall as a finger needs, on a touch screen.
            let size = galley.size() + look::inset(&rest).sum();
            let (rect, resp) = ui.allocate_exact_size(vec2(size.x, look.target(size.y)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name));
            let state = if resp.hovered() { State::HOVER } else { 0 };
            let style = look.style(&[BACKLINKS, Node::with("item", classes).state(state)]);
            look::paint_box(ui.painter(), rect, &style);
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color(style.color));
            if resp.clicked() && !on {
                clicked = Some(mode);
            }
        }
        // A touch screen has no keyboard to teach.
        if !look.finger {
            ui.with_layout(mirror::toward_end(egui::Align::Center), |ui| {
                let kbd = look.style(&[Node::new("palette"), Node::new("item"), Node::new("kbd")]);
                let key = egui::RichText::new(crate::bars::key_label("Tab"));
                ui.label(key.font(look.font(&kbd)).color(color(kbd.color)));
            });
        }
    });
    ui.add_space(6.0);
    clicked
}

impl App {
    /// Open the commands, in their place at the right. On a phone they are at the bottom, over
    /// the keyboard: the chat's drawer, which would hide them, closes.
    pub(crate) fn open_commands(&mut self) {
        self.palette = Some(Palette { docked: true, ..Palette::default() });
        if self.compact && self.session.workspace.right_sidebar {
            self.run("workspace.toggleRightSidebar", json!({"value": false}));
        }
    }

    /// Whether the palette `pal` is the commands, with the chat beside them: not a list, a form
    /// or a question, where Tab goes to the next field.
    pub(crate) fn has_two_modes(&self, pal: &Palette) -> bool {
        pal.docked
            && pal.choices.is_none()
            && pal.params.is_none()
            && pal.confirm.is_none()
            && self.session.chat.available
    }

    /// Tell the engine which of the window's fields has the keyboard: the status bar shows its
    /// keys.
    pub(crate) fn follow_typing(&mut self, ctx: &egui::Context) {
        let field = match &self.palette {
            Some(pal) if pal.params.is_some() => Some(Field::Form),
            Some(pal) if pal.choices.is_some() || pal.notes || pal.confirm.is_some() => Some(Field::List),
            Some(pal) => Some(Field::Commands { chat: self.has_two_modes(pal) }),
            None => self.chat.has_keyboard(ctx).then_some(Field::Chat),
        };
        if self.session.typing_in != field {
            self.session.typing_in = field;
            ctx.request_repaint();
        }
    }

    /// From the commands to the chat, with what was typed.
    pub(crate) fn go_to_chat(&mut self, typed: &str) {
        // It takes the commands' place, at once: nothing slides there.
        self.side_jumps = self.side_jumps.wrapping_add(1);
        self.chat.write(typed);
        self.run("workspace.showChat", json!({}));
    }

    /// The chat takes the keyboard, and room to be read (`Shows::ChatField`). Focus Mode shows
    /// the note alone: it ends.
    pub(crate) fn chat_opened(&mut self) {
        if self.session.focus_mode() {
            self.run("workspace.toggleFocusMode", json!({"value": false}));
        }
        self.chat.focus();
        self.wide = true;
    }

    /// Ask the assistant `text`, typed among the commands. When it can't be sent yet (no model
    /// chosen, an answer under way), it waits in the chat's field.
    pub(crate) fn ask_assistant(&mut self, text: &str) {
        let ready = self.session.registry().get("chat.send").is_some_and(|c| self.session.why_off(c).is_none());
        if !ready {
            return self.go_to_chat(text);
        }
        self.run("workspace.showChat", json!({}));
        self.run("chat.send", json!({"text": text}));
    }

    /// What the chat asked of its place.
    pub(crate) fn chat_ask(&mut self) {
        match self.chat.asked.take() {
            Some(ChatAsk::Commands) => {
                self.open_commands();
                let typed = self.chat.take_line();
                if let Some(pal) = &mut self.palette {
                    pal.caret_to_end = !typed.is_empty();
                    pal.query = typed;
                }
            }
            Some(ChatAsk::Leave) => {
                self.wide = false;
                self.focus_editor = true;
            }
            None => {}
        }
    }

    /// How far the commands have slid in, at this frame (asked for at each, open or not).
    pub(crate) fn slide_commands(&mut self) {
        let style = self.look.style(&[BACKLINKS]);
        let open = self.palette.as_ref().is_some_and(|p| p.docked);
        let target = if open { 1.0 } else { 0.0 };
        self.slid = self.look.moved(Id::new("palette-slide"), Animated::Width, target, &style).value;
    }

    /// Whether the right panel is wide: it shows the chat, opened to be talked with.
    pub(crate) fn chat_is_wide(&mut self) -> bool {
        let w = self.session.workspace;
        self.wide &= w.right_sidebar && w.right_view == RightView::Chat;
        self.wide
    }

    /// The wide panel's width: where its edge was dragged to, else a share of the window.
    pub(crate) fn wide_width(&self, ctx: &egui::Context) -> f32 {
        match egui::PanelState::load(ctx, Id::new(WIDE)) {
            Some(panel) => panel.outer_rect.width(),
            None => (ctx.content_rect().width() * SHARE).clamp(LEAST, MOST),
        }
    }

    /// `add` in the wide panel's place, over the note.
    pub(crate) fn over_the_note(&mut self, ctx: &egui::Context, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let room = self.side_room;
        let width = self.wide_width(ctx).min(room.width() - LEFT_OF_NOTE).max(0.0);
        let side = if mirror::window() { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
        let mut place = side.align_size_within_rect(vec2(width, room.height()), room);
        // It slides in, but over the chat, whose place it takes.
        if !self.wide {
            let away = width * (1.0 - self.slid);
            place = place.translate(vec2(if mirror::window() { -away } else { away }, 0.0));
        }
        let style = self.look.style(&[BACKLINKS]);
        let frame = look::frame(&style).shadow(ctx.global_style().visuals.window_shadow);
        let inside: Rect = place - frame.total_margin();
        let area = egui::Area::new(Id::new("palette-panel")).fixed_pos(place.min).constrain(false).fade_in(false);
        let shown = area.show(ctx, |ui| {
            // Its shadow falls on the note, not on the window's bars.
            ui.set_clip_rect(room);
            frame.show(ui, |ui| {
                ui.set_min_size(inside.size());
                ui.set_max_size(inside.size());
                mirror::from_right(ui, mirror::window(), |ui| {
                    // The panel's buttons stay in reach, the commands being over them.
                    if let Some(ask) = crate::panels::right_switcher(ui, &mut self.look, &self.session) {
                        self.switched = Some(ask);
                    }
                    add(self, ui);
                });
            })
        });
        look::paint_borders(&ctx.layer_painter(shown.response.layer_id), place, &style);
    }
}
