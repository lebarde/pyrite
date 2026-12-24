//! The chat with the assistant, in the right panel: the conversation, shown as a note in
//! Reading view (its links lead to the notes), and the field where the person writes, with the
//! commands a `/` offers there (`chat/slash.rs`).
//!
//! The conversation itself is `pyrite_harness`'s, over Pyrite's tools (`pyrite_assistant`). The
//! window is handed what reaches a model ([`Connect`]) by the app: here nobody knows what it is.

mod slash;
mod written;

use std::collections::BTreeSet;
use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers};
use pyrite_assistant::say;
use pyrite_engine::Session;
use pyrite_engine::chat::ChatMode;
use pyrite_engine::chat::{Model, Request};
use pyrite_engine::model::Document;
use pyrite_engine::style::{ComputedStyle, Node, State};
use pyrite_harness::{Agent, Assistant, Record};
use pyrite_i18n::{fill, tr};
use serde_json::json;

use crate::App;
use crate::dock::{Mode, modes};
use crate::editor::{Action, Editor, View};
use crate::look::{Look, color};
use crate::models::Act;
use crate::panels::{hint, icon_button};
use crate::shell::{Ask, BACKLINKS};
use written::{Drawn, Fold, Kind, written};

/// The id of the conversation's scroll position: no tab has it (nor the page preview).
const CHAT_TAB: u64 = u64::MAX - 1;
/// Rows of the field where the person writes, when it is empty.
const FIELD_ROWS: usize = 3;
/// The width of the models' menu.
const MENU_WIDTH: f32 = 340.0;
/// The id of the field.
const FIELD: &str = "chat-field";
/// The height of the lines a question shows of a change, at most: more scroll.
const QUESTION_HEIGHT: f32 = 180.0;

/// Reaches a model; it asks the window for a frame each time something comes.
pub type Connect = Box<dyn Fn(&Model, &egui::Context) -> Box<dyn Agent>>;

/// The chat's pane: the conversation shown, and the message being written.
#[derive(Default)]
pub struct ChatPane {
    /// The conversation, with the model and the vault it is about.
    talk: Option<Talk>,
    /// What the person is writing.
    draft: String,
    /// The commands offered for the `/name` being typed.
    slash: slash::Slash,
    /// The models' menu opens at the next frame.
    choosing: bool,
    /// The field takes the keyboard at the next frame.
    focus: bool,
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

struct Talk {
    assistant: Assistant<Session>,
    model: Model,
    vault: Option<PathBuf>,
    /// Its id once something was said: the file it is kept in.
    id: Option<String>,
    /// What was kept of it last: its records' count, and whether a turn was under way.
    kept: (usize, bool),
}

impl Talk {
    /// Keep the conversation in the vault when it has more to keep: at each record, and when
    /// a turn ends (the last one grows while the model speaks).
    fn keep(&mut self, s: &mut Session) {
        let records = self.assistant.records();
        let now = (records.len(), self.assistant.busy());
        let Some(id) = self.id.as_deref().filter(|_| now != self.kept && !records.is_empty()) else { return };
        let title = records.iter().find_map(said);
        if let Err(e) = s.keep_conversation(id, title.unwrap_or_default(), &pyrite_assistant::kept_lines(records)) {
            pyrite_engine::log::debug(&format!("the conversation isn't kept: {e}"));
        }
        self.kept = now;
    }
}

impl App {
    /// What the person asked of the assistant, done; then what it can do now.
    pub(crate) fn follow_chat(&mut self, ctx: &egui::Context) {
        let s = &mut self.session;
        s.chat.available = self.connect.is_some();
        let requests = s.take_chat_requests();
        let Some(connect) = &self.connect else { return };
        let Some(model) = s.chat.model() else { return };
        let pane = &mut self.chat;
        let mode = s.chat.mode();
        if !pane.talk.as_ref().is_some_and(|t| t.model == model && t.vault == s.vault_root) {
            let mut assistant = pyrite_assistant::assistant(connect(&model, ctx), mode);
            let (mut id, mut kept) = (None, (0, false));
            // Another model goes on with the conversation; another vault begins one.
            if let Some(old) = pane.talk.take().filter(|t| t.vault == s.vault_root) {
                (id, kept) = (old.id, old.kept);
                let mut old = old.assistant;
                old.stop();
                assistant.restore(old.records().to_vec());
            }
            s.chat.instructed = pyrite_assistant::instructions(s).1;
            pane.talk = Some(Talk { assistant, model, vault: s.vault_root.clone(), id, kept });
        }
        let Some(talk) = &mut pane.talk else { return };
        talk.assistant.mode = pyrite_assistant::mode_of(mode);
        for request in requests {
            match request {
                Request::Send { text, typed } => {
                    talk.id.get_or_insert_with(pyrite_engine::chat::new_conversation_id);
                    let (told, theirs) = pyrite_assistant::instructions(s);
                    s.chat.instructed = theirs;
                    talk.assistant.instruct(told);
                    match typed {
                        Some(typed) => talk.assistant.send_command(&typed, &text),
                        None => talk.assistant.send(&text),
                    }
                }
                Request::Stop => talk.assistant.stop(),
                Request::New => {
                    talk.assistant.restore(Vec::new());
                    (talk.id, talk.kept) = (None, (0, false));
                }
                Request::Answer(Some(id), answer) => talk.assistant.answer(&id, harness_answer(answer)),
                Request::Answer(None, _) => {}
                Request::PutBack(id) => {
                    if let Err(why) = pyrite_assistant::put_back(&mut talk.assistant, s, &id) {
                        s.status = fill(tr("Not put back: {why}"), &[("why", &why)]);
                    }
                }
                Request::Resume(id) => match s.read_conversation(&id) {
                    Ok(lines) => {
                        let records = pyrite_assistant::records_of(&lines);
                        talk.kept = (records.len(), false);
                        talk.assistant.restore(records);
                        talk.id = Some(id);
                    }
                    Err(e) => s.status = e.to_string(),
                },
            }
        }
        talk.assistant.tick(s);
        talk.keep(s);
        s.chat.busy = talk.assistant.busy();
        s.chat.begun = !talk.assistant.records().is_empty();
        s.chat.questions = talk.assistant.questions().map(question).collect();
        let records = talk.assistant.records();
        let calls = records.iter().filter_map(|r| if let Record::Called(c) = r { Some(c.id.as_str()) } else { None });
        let back = calls.filter(|id| pyrite_assistant::may_put_back(&talk.assistant, id));
        s.chat.put_back = back.map(String::from).collect();
    }
}

/// What the person typed, if this is it.
fn said(record: &Record) -> Option<&str> {
    match record {
        Record::User(text) | Record::Command { typed: text, .. } => Some(text),
        _ => None,
    }
}

/// The harness's answer for the chat's.
fn harness_answer(answer: pyrite_engine::chat::Answer) -> pyrite_harness::Answer {
    match answer {
        pyrite_engine::chat::Answer::Allow => pyrite_harness::Answer::Allow,
        pyrite_engine::chat::Answer::Always => pyrite_harness::Answer::AllowAlways,
        pyrite_engine::chat::Answer::Refuse => pyrite_harness::Answer::Refuse,
    }
}

/// A call waiting for the person, as the engine shows it to agents.
fn question(asked: pyrite_harness::Question<'_>) -> pyrite_engine::chat::Question {
    let call = asked.call;
    let path = call.parameters.get("path").and_then(serde_json::Value::as_str).map(String::from);
    let shown = asked.shown.cloned().unwrap_or_default();
    pyrite_engine::chat::Question { id: call.id.clone(), tool: call.tool.clone(), path, shown }
}

/// The mode's name, on its button.
fn mode_name(mode: ChatMode) -> &'static str {
    match mode {
        ChatMode::Plan => tr("Reads only"),
        ChatMode::Ask => tr("Asks first"),
        ChatMode::Auto => tr("Auto"),
    }
}

/// What the mode lets the assistant do, when the pointer is on its button.
fn mode_doc(mode: ChatMode) -> &'static str {
    match mode {
        ChatMode::Plan => tr("The assistant reads your notes and changes nothing (Shift+Tab: the next mode)"),
        ChatMode::Ask => tr("The assistant asks before each change it makes (Shift+Tab: the next mode)"),
        ChatMode::Auto => tr(
            "The assistant makes the changes you can put back, and asks before the others (Shift+Tab: the next mode)",
        ),
    }
}

impl ChatPane {
    /// Put the caret in the field at the next frame.
    pub fn focus(&mut self) {
        self.focus = true;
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

    /// What was said.
    pub fn records(&self) -> &[Record] {
        self.talk.as_ref().map_or(&[], |t| t.assistant.records())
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
        let records = self.talk.as_ref().map_or(&[][..], |t| t.assistant.records());
        self.page.show(ui, look, s, records, s.chat.busy).or(ask)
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
    /// removes and writes, and the person's answers. The theme styles it (`.chat-question`,
    /// `.chat-removed`, `.chat-added`).
    fn question(&mut self, ui: &mut egui::Ui, look: &mut Look) -> Option<Ask> {
        let asked = self.talk.as_ref()?.assistant.questions().next()?;
        let (call, always) = (asked.call.clone(), asked.always);
        let details = asked.shown.map(|shown| say::details(&call, shown)).unwrap_or_default();
        let boxed = look.style(&[BACKLINKS, Node::with("div", &["chat-question"])]);
        let line_of = |look: &mut Look, class: &'static str| {
            let style = look.style(&[BACKLINKS, Node::with("div", &["chat-question"]), Node::with("span", &[class])]);
            (look.font(&style), color(style.color))
        };
        let (removed, added) = (line_of(look, "chat-removed"), line_of(look, "chat-added"));
        let mut ask = None;
        crate::look::frame(&boxed).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = fill(tr("Allow? {change}"), &[("change", &say::title(&call))]);
            ui.label(egui::RichText::new(title).color(color(boxed.color)).font(look.font(&boxed)));
            for detail in &details {
                ui.label(egui::RichText::new(detail).color(color(boxed.color)).font(look.font(&boxed)));
            }
            egui::ScrollArea::vertical().max_height(QUESTION_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
                for line in written::diff_lines(&call).iter().filter(|l| !l.starts_with("```")) {
                    let (font, tint) = if line.starts_with('-') { removed.clone() } else { added.clone() };
                    ui.label(egui::RichText::new(line.replace("`\u{200b}``", "```")).font(font).color(tint));
                }
            });
            ui.horizontal_wrapped(|ui| {
                let answers =
                    [(tr("Allow"), "allow"), (tr("Always in this conversation"), "always"), (tr("Refuse"), "refuse")];
                for (label, answer) in answers.into_iter().filter(|(_, a)| always || *a != "always") {
                    let button = egui::Button::new(label).min_size(egui::vec2(0.0, look.target(0.0)));
                    if ui.add(button).clicked() {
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
        ui.horizontal(|ui| {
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
            if chooser(ui, look, mode_name(mode), mode_doc(mode)).clicked() {
                ask = Some(Ask::Run("chat.setMode", json!({})));
            }
            ask = self.model_menu(ui, look, s).or(ask.take());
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

/// The conversation as a note in Reading view, and the lines the chat draws over it.
#[derive(Default)]
struct Page {
    /// What `doc` was made of: the records, the last one's length, whether a turn is under way.
    key: Option<(usize, usize, bool)>,
    doc: Document,
    editor: Editor,
    /// The lines the chat draws, as `doc` keeps them, in their order.
    drawn: Vec<Drawn>,
    /// The line kept for what shows the model at work.
    waiting: Option<usize>,
    /// What the person unfolded.
    open: BTreeSet<Fold>,
    /// A fold changed at the last frame.
    folded_now: bool,
    /// When the turn under way began, in the window's time.
    began: Option<f64>,
}

impl Page {
    fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, records: &[Record], busy: bool) -> Option<Ask> {
        // Records are only added, and the last one grows; a new conversation has fewer.
        let last = match records.last() {
            Some(Record::Assistant(text) | Record::Thought(text)) => text.len(),
            _ => 0,
        };
        let key = Some((records.len(), last, busy));
        if self.key.is_some_and(|(n, ..)| records.len() < n) {
            self.open.clear();
        }
        if self.key != key {
            self.key = key;
            let written = written(records, &self.open, busy);
            self.doc = Document::from_text(&written.text).unwrap_or_default();
            (self.drawn, self.waiting) = (written.drawn, written.waiting);
        }
        let now = ui.input(|i| i.time);
        self.began = busy.then(|| self.began.unwrap_or(now));
        if records.is_empty() {
            return None;
        }
        // What is said stays in view, unless the person scrolled back; what they unfold
        // shows where they clicked.
        self.editor.follows_end = !std::mem::take(&mut self.folded_now);
        // Whatever the vault's setting: a note the model read could have it send, in a
        // picture's address, what is in another.
        self.editor.keep_offline();
        let view = View {
            doc: &self.doc,
            sel: Default::default(),
            others: &[],
            tab: CHAT_TAB,
            active: false,
            title: None,
            path: None,
            preview: true,
            links: true,
        };
        let area = ui.available_rect_before_wrap();
        let action = self.editor.show_view(ui, look, s, view);
        match self.draw_lines(ui, look, area) {
            Some(Clicked::Fold(fold)) => {
                if !self.open.remove(&fold) {
                    self.open.insert(fold);
                }
                self.key = None;
                self.folded_now = true;
                ui.ctx().request_repaint();
            }
            Some(Clicked::PutBack(id)) => return Some(Ask::Run("chat.putBack", json!({"id": id}))),
            None => {}
        }
        let elapsed = self.began.map(|began| now - began);
        self.waiting(ui, look, area, doing(records), elapsed);
        match action? {
            Action::FollowLink(at, new_tab) => {
                let block = self.doc.block(at.block)?;
                let (target, external) = pyrite_engine::cmd::links::link_in(s, block, at.off, None)?;
                if external {
                    let url = pyrite_engine::cmd::links::web_address(&target);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    return None;
                }
                Some(Ask::Run("link.followLink", json!({"target": target, "newTab": new_tab})))
            }
            _ => None,
        }
    }

    /// The lines the chat draws over those kept for them, those in view: the model's steps, a
    /// click on which shows or hides what they hold (the fold clicked comes back), and what
    /// each turn cost, in full when hovered. The theme styles them (`.chat-steps`,
    /// `.chat-step`, `.chat-spent`).
    fn draw_lines(&self, ui: &mut egui::Ui, look: &mut Look, area: egui::Rect) -> Option<Clicked> {
        let painter = ui.painter_at(area);
        let mut clicked = None;
        for (block, line) in self.editor.frames() {
            let Ok(at) = self.drawn.binary_search_by_key(&block, |d| d.line) else { continue };
            let Some(drawn) = self.drawn.get(at) else { continue };
            let rect = line.intersect(area);
            if !rect.is_positive() {
                continue;
            }
            match &drawn.kind {
                Kind::Fold { fold, open, failed } => {
                    let id = egui::Id::new(("chat-fold", *fold));
                    let resp = ui.interact(rect, id, egui::Sense::click());
                    let state = if resp.hovered() { State::HOVER } else { 0 };
                    let classes: &[&str] = match (fold, failed) {
                        (Fold::Steps(_), _) => &["chat-steps"],
                        (Fold::Step(_), false) => &["chat-step"],
                        (Fold::Step(_), true) => &["chat-step", "is-failed"],
                    };
                    let node = Node::with("div", classes).state(state);
                    let style = look.style_of(id, &[BACKLINKS, node]);
                    let chevron =
                        look.style_of(id.with("fold"), &[BACKLINKS, node, Node::with("span", &["chat-fold"])]);
                    let icon = match (open, crate::mirror::window()) {
                        (true, _) => "chevron-down",
                        (false, false) => "chevron-right",
                        (false, true) => "chevron-left",
                    };
                    paint_line(&painter, look, line, &style, &drawn.text, Some((icon, &chevron)));
                    let label = drawn.text.as_str();
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, *open, label)
                    });
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        clicked = Some(Clicked::Fold(*fold));
                    }
                }
                Kind::Change { id, may, back } => {
                    let style = look.style(&[BACKLINKS, Node::with("div", &["chat-change"])]);
                    let button = (*may && !*back).then(|| put_back_button(ui, look, &painter, line, area, id));
                    // What changed, in the room the button leaves.
                    let mut room = line;
                    match &button {
                        Some(b) if crate::mirror::window() => room.set_left(b.rect.right()),
                        Some(b) => room.set_right(b.rect.left()),
                        None => {}
                    }
                    paint_line(&painter, look, room, &style, &drawn.text, None);
                    if button.is_some_and(|b| b.clicked()) {
                        clicked = Some(Clicked::PutBack(id.clone()));
                    }
                }
                Kind::Spent { more } => {
                    let resp = ui.interact(rect, egui::Id::new(("chat-spent", drawn.line)), egui::Sense::hover());
                    let style = look.style(&[BACKLINKS, Node::with("div", &["chat-spent"])]);
                    paint_line(&painter, look, line, &style, &drawn.text, None);
                    resp.on_hover_text(more);
                }
            }
        }
        clicked
    }

    /// While the model works, where its next words will come: an icon, what the model is
    /// doing (`doing`) and, past a second, how long the turn has taken. The theme draws and
    /// moves them (`.chat-waiting`, its icon chosen by `--chat-waiting-icon`).
    fn waiting(&self, ui: &egui::Ui, look: &mut Look, area: egui::Rect, doing: Option<&str>, elapsed: Option<f64>) {
        let Some(line) = self.waiting.and_then(|block| self.editor.line_frame(block)) else { return };
        let id = egui::Id::new("chat-waiting");
        let root = Node::with("div", &["chat-waiting"]);
        let chosen = look.style(&[BACKLINKS, root]).var("--chat-waiting-icon").unwrap_or_default();
        let name = match chosen.trim() {
            name @ ("wait-crystal" | "wait-ring" | "wait-dots") => name,
            _ => "wait-star",
        };
        let classes = ["chat-waiting-icon", name];
        let icon = look.style_of(id.with("icon"), &[BACKLINKS, root, Node::with("span", &classes)]);
        let painter = ui.painter_at(area);
        let size = icon.font_size;
        let rtl = crate::mirror::window();
        let x = if rtl { line.right() - size / 2.0 } else { line.left() + size / 2.0 };
        let at = egui::Rect::from_center_size(egui::pos2(x, line.center().y), egui::Vec2::splat(size));
        crate::icons::paint_styled(name, &painter, at, &icon);
        // Then the words, each half the icon's size after the last.
        let mut end = if rtl { at.left() } else { at.right() };
        let mut say = |class: &'static str, text: &str| {
            let style = look.style_of(id.with(class), &[BACKLINKS, root, Node::with("span", &[class])]);
            let galley =
                painter.layout_no_wrap(text.to_string(), look.font(&style), crate::look::tint(style.color, &style));
            let gap = size / 2.0;
            let left = if rtl { end - gap - galley.size().x } else { end + gap };
            end = if rtl { left } else { left + galley.size().x };
            let top = line.center().y - galley.size().y / 2.0;
            painter.galley(egui::pos2(left, top), galley, egui::Color32::PLACEHOLDER);
        };
        if let Some(doing) = doing {
            say("chat-waiting-label", doing);
        }
        let elapsed = elapsed.and_then(|e| std::time::Duration::try_from_secs_f64(e).ok());
        if let Some(elapsed) = elapsed.filter(|e| e.as_secs() >= 1) {
            say("chat-waiting-time", &written::duration(elapsed));
            // The next second, whatever the theme moves.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
}

/// "Put back", at the end of the line of the change `id` made (`.chat-put-back`).
fn put_back_button(
    ui: &mut egui::Ui,
    look: &mut Look,
    painter: &egui::Painter,
    line: egui::Rect,
    area: egui::Rect,
    id: &str,
) -> egui::Response {
    let key = egui::Id::new(("chat-put-back", id));
    let path =
        |state| [BACKLINKS, Node::with("div", &["chat-change"]), Node::with("span", &["chat-put-back"]).state(state)];
    let text = tr("Put back");
    let rest = look.style(&path(0));
    let size = painter.layout_no_wrap(text.to_string(), look.font(&rest), color(rest.color)).size();
    let x = if crate::mirror::window() { line.left() + 4.0 } else { line.right() - size.x - 4.0 };
    let at = egui::pos2(x, line.center().y - size.y / 2.0);
    let resp = ui.interact(egui::Rect::from_min_size(at, size).expand(4.0).intersect(area), key, egui::Sense::click());
    let style = look.style_of(key, &path(if resp.hovered() { State::HOVER } else { 0 }));
    painter.galley(
        at,
        painter.layout_no_wrap(text.to_string(), look.font(&style), color(style.color)),
        egui::Color32::PLACEHOLDER,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What was clicked among the lines the chat draws.
enum Clicked {
    Fold(Fold),
    /// "Put back", on the line of this call's change.
    PutBack(String),
}

/// What the model is doing, said beside the icon that shows it at work: nothing once it speaks.
fn doing(records: &[Record]) -> Option<&'static str> {
    match records.last() {
        Some(Record::Assistant(_)) => None,
        Some(Record::Thought(_)) => Some(tr("Thinking…")),
        // Nothing came yet of the call to the model: it is loaded, or waits for its turn, or
        // reads what it is given.
        _ => Some(tr("Waiting for the model…")),
    }
}

/// A line of text the chat draws in a line kept for it, in its style (its padding, font and
/// colour), cut to the room there is; then an icon after it, if any.
fn paint_line(
    painter: &egui::Painter,
    look: &mut Look,
    line: egui::Rect,
    style: &ComputedStyle,
    text: &str,
    icon: Option<(&str, &ComputedStyle)>,
) {
    let inset = crate::look::inset(style);
    let size = icon.map_or(0.0, |(_, s)| s.font_size);
    let gap = size / 3.0;
    let room = (line.width() - inset.sum().x - size - gap).max(0.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_string(),
        look.font(style),
        crate::look::tint(style.color, style),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let galley = painter.layout_job(job);
    let (width, rtl, y) = (galley.size().x, crate::mirror::window(), line.center().y);
    let start = if rtl { line.right() - f32::from(inset.left) - width } else { line.left() + f32::from(inset.left) };
    painter.galley(egui::pos2(start, y - galley.size().y / 2.0), galley, egui::Color32::PLACEHOLDER);
    if let Some((name, icon)) = icon {
        let x = if rtl { start - gap - size / 2.0 } else { start + width + gap + size / 2.0 };
        let at = egui::Rect::from_center_size(egui::pos2(x, y), egui::Vec2::splat(size));
        crate::icons::paint_styled(name, painter, at, icon);
    }
}
