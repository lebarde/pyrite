//! The chat with the assistant, in the right panel: the conversation, shown as a note in
//! Reading view (its links lead to the notes), and the field where the person writes, with the
//! commands a `/` offers there (`chat/slash.rs`).
//!
//! The conversation itself is `pyrite_harness`'s, over Pyrite's tools (`pyrite_assistant`). The
//! window is handed what reaches a model ([`Connect`]) by the app: here nobody knows what it is.

mod change;
mod follow;
mod night;
mod page;
mod review;
mod slash;
mod written;

use egui::{Key, KeyboardShortcut, Modifiers};
use pyrite_assistant::{said, say};
use pyrite_engine::Session;
use pyrite_engine::chat::Model;
use pyrite_engine::style::{Node, State};
use pyrite_harness::{Agent, Record};
use pyrite_i18n::{fill, tr};
use serde_json::json;

use crate::dock::{Mode, modes};
use crate::look::{Look, color};
use crate::models::Act;
use crate::panels::{hint, icon_button};
use crate::shell::{Ask, BACKLINKS};
use follow::{Shown, Waits};
use page::{Page, doing};

/// Rows of the field where the person writes, when it is empty.
const FIELD_ROWS: usize = 3;
/// The width of the models' menu.
const MENU_WIDTH: f32 = 340.0;
/// The room a button that opens a list needs to say anything, at least.
const CHOOSER: f32 = 90.0;
/// The id of the field.
const FIELD: &str = "chat-field";
/// The height of the lines a question shows of a change, at most: more scroll.
const QUESTION_HEIGHT: f32 = 180.0;

/// Reaches a model; it asks the window for a frame each time something comes.
pub type Connect = Box<dyn Fn(&Model, &egui::Context) -> Box<dyn Agent>>;

/// The chat's pane: the conversation shown, and the message being written.
#[derive(Default)]
pub struct ChatPane {
    shown: Option<Shown>,
    /// What the person is writing.
    draft: String,
    /// The commands offered for the `/name` being typed.
    slash: slash::Slash,
    /// The models' menu opens at the next frame.
    choosing: bool,
    /// The field takes the keyboard at the next frame.
    focus: bool,
    /// The changes proposed, in place of the conversation.
    review: review::Review,
    /// What the list of them was made of ([`Waits`]).
    waits: Option<Waits>,
    /// The dream that began by itself.
    night: night::Night,
    /// What it wants of its place in the window.
    pub(crate) asked: Option<ChatAsk>,
    page: Page,
}

/// What the chat asks of its place ([`crate::dock`]).
pub(crate) enum ChatAsk {
    /// Go to the commands.
    Commands,
    /// The keyboard goes back to the note, the panel to its width.
    Leave,
}

impl ChatPane {
    /// Put the caret in the field at the next frame.
    pub fn focus(&mut self) {
        self.focus = true;
        self.review.close();
    }

    /// Show the changes proposed, in place of the conversation.
    pub fn show_proposals(&mut self) {
        self.review.open();
    }

    /// Whether the field has the keyboard.
    pub(crate) fn has_keyboard(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.has_focus(egui::Id::new(FIELD)))
    }

    /// Add to what the person is writing.
    pub(crate) fn write(&mut self, text: &str) {
        let text = text.trim();
        if !self.draft.is_empty() && !text.is_empty() {
            self.draft.push(' ');
        }
        self.draft.push_str(text);
    }

    /// Take what the person is writing, when it is a single line: several wouldn't come back.
    pub(crate) fn take_line(&mut self) -> String {
        if self.draft.contains('\n') { String::new() } else { std::mem::take(&mut self.draft) }
    }

    /// What the person is writing.
    #[cfg(test)]
    pub fn draft(&self) -> &str {
        &self.draft
    }

    /// Where the conversation's lines of text were drawn.
    #[cfg(test)]
    pub fn lines(&self) -> Vec<egui::Pos2> {
        let written = |block| self.page.doc.block(block).is_some_and(|b| !b.text.is_empty());
        self.page.editor.lines.iter().filter(|l| written(l.block)).map(|l| l.origin).collect()
    }

    /// Where what shows the model at work was drawn, if it was.
    #[cfg(test)]
    pub fn waiting(&self) -> Option<egui::Rect> {
        self.page.waiting.and_then(|block| self.page.editor.line_frame(block))
    }

    /// The pictures from the internet the conversation loaded.
    #[cfg(test)]
    pub fn pictures_fetched(&self) -> usize {
        self.page.editor.pictures_fetched()
    }

    /// The window was left alone for as long as a dream waits.
    #[cfg(test)]
    pub fn leave_alone(&mut self) {
        self.night.leave_alone();
    }

    /// What was said.
    pub fn records(&self) -> &[Record] {
        self.shown.as_ref().map_or(&[], |t| t.talk.records())
    }

    /// Show it; what the person asks of the rest of the window comes back.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        if modes(ui, look, Mode::Chat).is_some() {
            self.asked = Some(ChatAsk::Commands);
        }
        if !s.chat.available {
            hint(ui, look, BACKLINKS, tr("this window has no assistant"));
            return None;
        }
        if s.vault_root.is_none() {
            hint(ui, look, BACKLINKS, tr("Open a vault"));
            return None;
        }
        if s.chat.models().is_empty() && self.records().is_empty() {
            return self.welcome(ui, look, s);
        }
        if self.review.is_open() {
            let ask = self.review.show(ui, look, s);
            // Back in the conversation, the field has the keyboard again.
            self.focus |= !self.review.is_open();
            return ask;
        }
        // A panel within one that slides would show past its edge.
        let room = ui.clip_rect();
        let mut ask = None;
        crate::frame::panel(egui::Panel::bottom("chat-foot")).frame(egui::Frame::NONE).show(ui, |ui| {
            ui.shrink_clip_rect(room);
            crate::mirror::from_right(ui, crate::mirror::window(), |ui| ask = self.foot(ui, look, s));
        });
        if s.chat.instructed {
            let path = pyrite_engine::slash::AGENTS;
            let text = fill(tr("Follows {file}"), &[("file", &path)]);
            let row = crate::shell::row(ui, look, BACKLINKS, &["folder"], 0.0, &text, "", None);
            let hover =
                tr("The vault's own instructions to the assistant, read again before each message. A click opens them");
            if let Some(new_tab) = crate::shell::opens(&row.on_hover_text(hover)) {
                ask = Some(if new_tab { Ask::OpenInNewTab(path.into()) } else { Ask::Open(path.into()) });
            }
        }
        if s.chat.remembers > 0 {
            let text = fill(tr("Remembers: {fact}"), &[("fact", &s.chat.remembers)]);
            let row = crate::shell::row(ui, look, BACKLINKS, &["folder"], 0.0, &text, "", None);
            if row.on_hover_text(tr("What the Assistant Remembers")).clicked() {
                ask = Some(Ask::Run("chat.memory", json!({})));
            }
        }
        ask = review::Review::link(ui, look, s).or(ask);
        let records = self.shown.as_ref().map_or(&[][..], |t| t.talk.records());
        let summing_up = self.shown.as_ref().is_some_and(|t| t.talk.assistant().summing_up());
        let asked = self.shown.as_ref().is_some_and(|t| t.talk.assistant().questions().next().is_some());
        let doing = match (summing_up, asked) {
            (true, _) => Some(tr("Summing up what was said…")),
            (_, true) => Some(tr("Waiting for your answer…")),
            _ => doing(records),
        };
        self.page.show(ui, look, s, records, doing).or(ask)
    }

    /// Before there is a model: what the assistant is, and where to set one.
    fn welcome(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        hint(
            ui,
            look,
            BACKLINKS,
            tr(
                "The assistant reads your notes, and changes them only as you let it. What it reads goes to the server you name here.",
            ),
        );
        ui.add_space(8.0);
        let id = if s.chat.connectors().is_empty() { "chat.setConnector" } else { "chat.addModel" };
        let spec = s.registry().get(id)?;
        let act = look.style(&[BACKLINKS, Node::with("item", &["action"])]);
        // As wide as its words; as tall as a finger needs, on a touch screen.
        let label = egui::RichText::new(tr(spec.label)).color(color(act.color));
        let button = ui.add(egui::Button::new(label).min_size(egui::vec2(0.0, look.target(0.0))));
        // The keyboard comes here: Enter begins, Escape leaves, Tab goes to the commands.
        if std::mem::take(&mut self.focus) {
            button.request_focus();
        }
        if button.has_focus() {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                self.asked = Some(ChatAsk::Commands);
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.asked = Some(ChatAsk::Leave);
            }
        }
        // What was typed among the commands waits for a model.
        if !self.draft.is_empty() {
            ui.add_space(8.0);
            hint(ui, look, BACKLINKS, &self.draft);
        }
        button.clicked().then(|| Ask::Run(spec.id, json!({})))
    }

    /// The model the chat talks with, in a menu of those there are: a click on one uses it now,
    /// its tick makes it the one conversations begin with. Then the ways to add some, in the
    /// settings.
    fn model_menu(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let models = s.chat.models();
        let current = models.iter().find(|m| m.current);
        let shown = current.map_or_else(|| tr("Choose a model"), |m| m.name.as_str());
        let button = chooser(ui, look, shown, tr("Set the Chat's Model"));
        let popup = egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        if std::mem::take(&mut self.choosing) {
            egui::Popup::open_id(ui.ctx(), popup.get_id());
        }
        crate::menu::show(popup, |ui| {
            if !crate::menu::sheets(ui.ctx()) {
                ui.set_width(MENU_WIDTH);
            }
            let mut ask = None;
            if let Some(act) = crate::models::rows(ui, look, &models, false) {
                match act {
                    Act::Use(_) => {
                        self.focus = true;
                        ui.close();
                    }
                    _ => crate::menu::keep_open(ui.ctx()),
                }
                let (id, params) = act.command();
                ask = Some(Ask::Run(id, params));
            }
            if !models.is_empty() {
                ui.separator();
            }
            for id in ["chat.addModel", "chat.setConnector"] {
                if crate::menu::command(ui, look, s, id, None) {
                    ask = Some(Ask::Run(id, json!({})));
                    ui.close();
                }
            }
            ask
        })
        .flatten()
    }

    /// The change the assistant waits to make, the first one: what it is, the lines it
    /// removes and writes, and the person's answers.
    fn question(&mut self, ui: &mut egui::Ui, look: &mut Look) -> Option<Ask> {
        let asked = self.shown.as_ref()?.talk.assistant().questions().next()?;
        let (call, always) = (asked.call.clone(), asked.always);
        let details = asked.shown.map(|shown| say::details(&call, shown)).unwrap_or_default();
        let title = fill(tr("Allow? {change}"), &[("change", &say::title(&call))]);
        let card = change::Card { title, details: &details, call: &call, height: QUESTION_HEIGHT };
        let mut ask = None;
        card.show(ui, look, |ui, look| {
            ui.horizontal_wrapped(|ui| {
                let answers =
                    [(tr("Allow"), "allow"), (tr("Always in this conversation"), "always"), (tr("Refuse"), "refuse")];
                for (label, answer) in answers.into_iter().filter(|(_, a)| always || *a != "always") {
                    if change::button(ui, look, label, true).clicked() {
                        ask = Some(Ask::Run("chat.answer", json!({"id": call.id, "answer": answer})));
                    }
                }
            });
        });
        ui.add_space(4.0);
        ask
    }

    /// Write the person's last message in the field again, to change it or send it once more.
    fn recall(&mut self, ctx: &egui::Context) {
        let Some(said) = self.records().iter().rev().find_map(said).map(String::from) else { return };
        caret_to_end(ctx, &said);
        self.draft = said;
    }

    /// The field, and the buttons under it.
    fn foot(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        ui.add_space(4.0);
        // The commands for the `/name` being typed, over the field, and their keys before its.
        self.slash.follow(s, &self.draft);
        let on_field = ui.memory(|m| m.has_focus(egui::Id::new(FIELD)));
        let by_key = if on_field { self.slash.keys(ui) } else { None };
        let mut ask = if on_field { self.field_keys(ui) } else { None };
        ask = self.question(ui, look).or(ask);
        let taken = self.slash.show(ui, look).or(by_key);
        self.focus |= taken.is_some();
        let mut sent = None;
        match taken {
            Some(slash::Taken::Write(text)) => self.draft = text,
            Some(slash::Taken::Send(text)) => sent = Some(text),
            None => {}
        }
        let enter = self.field(ui, look);
        ui.add_space(4.0);
        // On two rows in a narrow panel.
        ui.horizontal_wrapped(|ui| {
            let mut button = |id: &str| {
                let Some(spec) = s.registry().get(id) else { return false };
                icon_button(ui, look, BACKLINKS, spec.icon, tr(spec.label), s.shortcut(spec), None).clicked()
            };
            let mut send = !s.chat.busy && button("chat.send");
            if let Some(text) = sent {
                self.draft = text;
                send = true;
            }
            if send || enter {
                ask = self.send(s).or(ask.take());
            }
            let shown = [("chat.stop", s.chat.busy), ("chat.new", true), ("chat.history", true)];
            for (id, _) in shown.into_iter().filter(|(_, shows)| *shows) {
                if button(id) {
                    ask = Some(Ask::Run(id, json!({})));
                }
            }
            let mode = s.chat.mode();
            let (name, doc) = say::mode(mode);
            if chooser(ui, look, name, &format!("{doc}\n{}", tr("Shift+Tab: the next mode"))).clicked() {
                ask = Some(Ask::Run("chat.setMode", json!({})));
            }
            ask = self.model_menu(ui, look, s).or(ask.take());
            ask = fullness(ui, look, s).or(ask.take());
        });
        ask
    }

    /// The keys that are the chat's before they are its field's.
    fn field_keys(&mut self, ui: &egui::Ui) -> Option<Ask> {
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        // Shift+Tab: what the assistant may do, round the three modes. Before Tab, which takes
        // Shift+Tab too.
        let mode = pressed(Modifiers::SHIFT, Key::Tab).then(|| Ask::Run("chat.setMode", json!({})));
        if pressed(Modifiers::NONE, Key::Tab) {
            self.asked = Some(ChatAsk::Commands);
        }
        mode
    }

    /// The field; whether Enter was pressed in it. Enter sends; with Shift, a new line. Tab isn't
    /// egui's, to go to the next widget.
    fn field(&mut self, ui: &mut egui::Ui, look: &mut Look) -> bool {
        let id = egui::Id::new(FIELD);
        // ↑ in an empty field: the last message again.
        if self.draft.is_empty()
            && ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp))
        {
            self.recall(ui.ctx());
        }
        let edit = egui::TextEdit::multiline(&mut self.draft)
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
            .hint_text(tr("Ask about your notes"))
            .desired_rows(FIELD_ROWS)
            .lock_focus(true);
        let field = boxed(ui, look, id, edit);
        if field.has_focus() && self.slash.is_open() {
            // Escape is the list's: egui would take the keyboard from the field with it.
            let all = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, all));
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.asked = Some(ChatAsk::Leave);
        }
        if std::mem::take(&mut self.focus) {
            field.request_focus();
            caret_to_end(ui.ctx(), &self.draft);
            // A click elsewhere takes the keyboard from the field for the whole frame, which may
            // be drawn twice: ask again at the next one.
            self.focus = ui.input(|i| i.pointer.any_click());
        }
        field.has_focus() && ui.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Enter))
    }

    /// What is typed goes: a command of Pyrite's runs, even while the assistant answers or
    /// without a model; else it is a message, which waits where none can be sent.
    fn send(&mut self, s: &Session) -> Option<Ask> {
        if let pyrite_engine::slash::Typed::Run(id, params) = s.typed_in_chat(&self.draft) {
            self.draft.clear();
            return Some(Ask::Run(id, params));
        }
        if self.draft.trim().is_empty() {
            return None;
        }
        if s.registry().get("chat.send").is_some_and(|c| s.why_off(c).is_none()) {
            return Some(Ask::Run("chat.send", json!({"text": std::mem::take(&mut self.draft)})));
        }
        // Which model, first; what was typed waits.
        self.choosing |= s.chat.model().is_none();
        None
    }
}

/// How full of the conversation the model is, once something was said; a click sums it up.
/// The theme styles it (`.chat-full`, `.is-high` once it is about to be summed up).
fn fullness(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    if !s.chat.begun {
        return None;
    }
    let held = s.chat.held;
    let (text, hover, high) = match s.chat.room {
        Some(room) => {
            let part = held.saturating_mul(100) / room.max(1);
            let hover = fill(
                tr(
                    "{held} of the {room} tokens the model holds. Past 80%, the beginning is summed up for it; a click does it now",
                ),
                &[("held", &held), ("room", &room)],
            );
            (fill(tr("{n}%"), &[("n", &part)]), hover, part >= 80)
        }
        None => {
            let hover = fill(
                tr(
                    "{held} tokens. How many the model holds isn't known: Settings › Assistant. A click sums the conversation up for it",
                ),
                &[("held", &held)],
            );
            (format!("{} k", held.div_ceil(1_000)), hover, false)
        }
    };
    let classes: &[&str] = if high { &["chat-full", "is-high"] } else { &["chat-full"] };
    let path = |state| [BACKLINKS, Node::with("span", classes).state(state)];
    let rest = look.style(&path(0));
    let galley = ui.painter().layout_no_wrap(text.clone(), look.font(&rest), color(rest.color));
    let size = galley.size() + crate::look::inset(&rest).sum();
    let size = egui::vec2(size.x, size.y.max(look.target(crate::models::ROW)));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let style = look.style_of(resp.id, &path(if resp.hovered() { State::HOVER } else { 0 }));
    let at = egui::Align2::CENTER_CENTER.align_size_within_rect(galley.size(), rect).min;
    ui.painter().galley_with_override_text_color(at, galley, color(style.color));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hover);
    resp.clicked().then(|| Ask::Run("chat.compact", json!({})))
}

/// The caret of the chat's field goes after `text`, what it holds.
fn caret_to_end(ctx: &egui::Context, text: &str) {
    let id = egui::Id::new(FIELD);
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        let end = egui::text::CCursor::new(text.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ctx, id);
    }
}

/// A button that opens a list, with what is chosen in it, `hover` said under the pointer; at most
/// as wide as the room left.
fn chooser(ui: &mut egui::Ui, look: &mut Look, text: &str, hover: &str) -> egui::Response {
    const ARROW: f32 = 12.0;
    let path = |state| [BACKLINKS, Node::with("item", &[]).state(state)];
    let rest = look.style(&path(0));
    let inset = crate::look::inset(&rest);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), look.font(&rest), color(rest.color));
    if ui.available_width() < CHOOSER {
        ui.end_row();
    }
    let room = (ui.available_width() - inset.sum().x - ARROW - 4.0).max(0.0);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let name = ui.painter().layout_job(job);
    let size = name.size() + egui::vec2(ARROW + 4.0, 0.0) + inset.sum();
    let size = egui::vec2(size.x, size.y.max(look.target(size.y)));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let style = look.style_of(resp.id, &path(if resp.hovered() { State::HOVER } else { 0 }));
    crate::look::paint_box(ui.painter(), rect, &style);
    let inside = rect - inset;
    let rtl = crate::mirror::window();
    let (at, arrow) = if rtl {
        (inside.right() - name.size().x, inside.left() + ARROW / 2.0)
    } else {
        (inside.left(), inside.right() - ARROW / 2.0)
    };
    ui.painter().galley(egui::pos2(at, rect.center().y - name.size().y / 2.0), name, color(style.color));
    let arrow = egui::Rect::from_center_size(egui::pos2(arrow, rect.center().y), egui::Vec2::splat(ARROW));
    crate::icons::paint("chevron-down", ui.painter(), arrow, color(style.color));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, text));
    resp.on_hover_text(hover)
}

/// A field in the theme's box.
pub(crate) fn boxed(ui: &mut egui::Ui, look: &mut Look, id: egui::Id, edit: egui::TextEdit<'_>) -> egui::Response {
    let state = if ui.memory(|m| m.has_focus(id)) { State::FOCUS } else { 0 };
    let style = look.style(&[BACKLINKS, Node::with("input", &["plain"]).state(state)]);
    let edit = crate::mirror::field(edit)
        .id(id)
        // The field's own, so that a click in the box's margin is a click in the field.
        .frame(crate::look::frame(&style))
        .font(look.font(&style))
        .text_color(color(style.color))
        .desired_width(f32::INFINITY);
    let field = ui.add(edit);
    crate::look::paint_borders(ui.painter(), field.rect, &style);
    field
}
