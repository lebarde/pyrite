//! The chat with the assistant, in the right panel: the conversation, shown as a note in
//! Reading view (its links lead to the notes), and the field where the person writes.
//!
//! The conversation itself is `pyrite_harness`'s, over Pyrite's tools (`pyrite_assistant`). The
//! window is handed what reaches a model ([`Connect`]) by the app: here nobody knows what it is.

use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers};
use pyrite_engine::Session;
use pyrite_engine::chat::{Model, Request};
use pyrite_engine::model::Document;
use pyrite_engine::style::{Node, State};
use pyrite_harness::{Agent, Assistant, Call, Failure, Record};
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::App;
use crate::dock::{Mode, modes};
use crate::editor::{Action, Editor, View};
use crate::look::{Look, color};
use crate::models::Act;
use crate::panels::{hint, icon_button};
use crate::shell::{Ask, BACKLINKS};

/// The id of the conversation's scroll position: no tab has it (nor the page preview).
const CHAT_TAB: u64 = u64::MAX - 1;
/// Rows of the field where the person writes, when it is empty.
const FIELD_ROWS: usize = 3;
/// Characters of a search, or of an error, shown in the conversation.
const MAX_SHOWN: usize = 300;
/// The width of the models' menu.
const MENU_WIDTH: f32 = 340.0;
/// The id of the field.
const FIELD: &str = "chat-field";

/// Reaches a model; it asks the window for a frame each time something comes.
pub type Connect = Box<dyn Fn(&Model, &egui::Context) -> Box<dyn Agent>>;

#[derive(Default)]
pub struct ChatPane {
    /// The conversation, with the model and the vault it is about.
    talk: Option<Talk>,
    /// What the person is writing.
    draft: String,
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
        if !pane.talk.as_ref().is_some_and(|t| t.model == model && t.vault == s.vault_root) {
            let mut assistant = pyrite_assistant::reader(connect(&model, ctx));
            // Another model goes on with the conversation; another vault begins one.
            if let Some(old) = pane.talk.take().filter(|t| t.vault == s.vault_root) {
                let mut old = old.assistant;
                old.stop();
                assistant.restore(old.records().to_vec());
            }
            pane.talk = Some(Talk { assistant, model, vault: s.vault_root.clone() });
        }
        let Some(talk) = &mut pane.talk else { return };
        for request in requests {
            match request {
                Request::Send(text) => talk.assistant.send(&text),
                Request::Stop => talk.assistant.stop(),
                Request::New => talk.assistant.restore(Vec::new()),
            }
        }
        talk.assistant.tick(s);
        s.chat.busy = talk.assistant.busy();
        s.chat.begun = !talk.assistant.records().is_empty();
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

    /// The pictures from the internet the conversation loaded.
    #[cfg(test)]
    pub fn pictures_fetched(&self) -> usize {
        self.page.editor.pictures_fetched()
    }

    /// What was said.
    pub fn records(&self) -> &[Record] {
        self.talk.as_ref().map_or(&[], |t| t.assistant.records())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        if modes(ui, look, Mode::Chat).is_some() {
            self.asked = Some(ChatAsk::Commands);
        }
        if !s.chat.available {
            hint(ui, look, BACKLINKS, "this window has no assistant");
            return None;
        }
        if s.vault_root.is_none() {
            hint(ui, look, BACKLINKS, "Open a vault");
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
        let records = self.talk.as_ref().map_or(&[][..], |t| t.assistant.records());
        self.page.show(ui, look, s, records).or(ask)
    }

    /// Before there is a model: what the assistant is, and where to set one.
    fn welcome(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        hint(
            ui,
            look,
            BACKLINKS,
            "The assistant reads your notes and can't change them. What it reads goes to the server you name here.",
        );
        ui.add_space(8.0);
        let id = if s.chat.connectors().is_empty() { "chat.setConnector" } else { "chat.addModel" };
        let spec = s.registry().get(id)?;
        let act = look.style(&[BACKLINKS, Node::with("item", &["action"])]);
        let button = ui.button(egui::RichText::new(tr(spec.label)).color(color(act.color)));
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
        let button = chooser(ui, look, shown);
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

    /// Write the person's last message in the field again, to change it or send it once more.
    fn recall(&mut self, ctx: &egui::Context) {
        let said =
            self.records().iter().rev().find_map(|r| if let Record::User(t) = r { Some(t.clone()) } else { None });
        let Some(said) = said else { return };
        caret_to_end(ctx, &said);
        self.draft = said;
    }

    /// The field, and the buttons under it.
    fn foot(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let mut ask = None;
        ui.add_space(4.0);
        if s.chat.busy && !matches!(self.records().last(), Some(Record::Assistant(_))) {
            hint(ui, look, BACKLINKS, "Thinking…");
        }
        let id = egui::Id::new(FIELD);
        if ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
            self.asked = Some(ChatAsk::Commands);
        }
        // ↑ in an empty field: the last message again.
        if self.draft.is_empty()
            && ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp))
        {
            self.recall(ui.ctx());
        }
        // Enter sends; with Shift, a new line. Tab isn't egui's, to go to the next widget.
        let edit = egui::TextEdit::multiline(&mut self.draft)
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
            .hint_text(tr("Ask about your notes"))
            .desired_rows(FIELD_ROWS)
            .lock_focus(true);
        let field = boxed(ui, look, id, edit);
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.asked = Some(ChatAsk::Leave);
        }
        if std::mem::take(&mut self.focus) {
            field.request_focus();
            caret_to_end(ui.ctx(), &self.draft);
        }
        let enter = field.has_focus() && ui.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Enter));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut button = |id: &str| {
                let Some(spec) = s.registry().get(id) else { return false };
                icon_button(ui, look, BACKLINKS, spec.icon, tr(spec.label), s.shortcut(spec), None).clicked()
            };
            let send = !s.chat.busy && button("chat.send");
            if (send || enter) && !self.draft.trim().is_empty() {
                if s.registry().get("chat.send").is_some_and(|c| s.why_off(c).is_none()) {
                    ask = Some(Ask::Run("chat.send", json!({"text": std::mem::take(&mut self.draft)})));
                } else if s.chat.model().is_none() {
                    // Which model, first; what was typed waits.
                    self.choosing = true;
                }
            }
            if s.chat.busy && button("chat.stop") {
                ask = Some(Ask::Run("chat.stop", json!({})));
            }
            if button("chat.new") {
                ask = Some(Ask::Run("chat.new", json!({})));
            }
            ask = self.model_menu(ui, look, s).or(ask.take());
        });
        ask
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

/// A button that opens a list, with what is chosen in it; at most as wide as the room left.
fn chooser(ui: &mut egui::Ui, look: &mut Look, text: &str) -> egui::Response {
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
    resp.on_hover_text(tr("Set the Chat's Model"))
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

/// The conversation as a note in Reading view.
#[derive(Default)]
struct Page {
    /// What `doc` was made of.
    key: (usize, usize),
    doc: Document,
    editor: Editor,
}

impl Page {
    fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, records: &[Record]) -> Option<Ask> {
        // Records are only added, and the last one grows; a new conversation has fewer.
        let last = match records.last() {
            Some(Record::Assistant(text)) => text.len(),
            _ => 0,
        };
        if self.key != (records.len(), last) {
            self.key = (records.len(), last);
            self.doc = Document::from_text(&markdown(records)).unwrap_or_default();
        }
        if records.is_empty() {
            return None;
        }
        // What is said stays in view, unless the person scrolled back.
        self.editor.follows_end = true;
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
        match self.editor.show_view(ui, look, s, view)? {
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
}

/// The conversation, written as a note.
fn markdown(records: &[Record]) -> String {
    let mut out = String::new();
    for record in records {
        match record {
            Record::User(text) => {
                let quote: Vec<String> = text.lines().map(|l| format!("> {l}")).collect();
                out.push_str(&quote.join("\n"));
                out.push_str("\n\n");
            }
            Record::Assistant(text) => {
                out.push_str(text.trim());
                // A block of code left open (the answer was cut) would take in all that follows.
                if text.lines().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1 {
                    out.push_str("\n```");
                }
                out.push_str("\n\n");
            }
            Record::Called(call) => {
                if let Some(line) = said_of(call) {
                    out.push_str(&format!("*{line}*\n\n"));
                }
            }
            // The model is told, and goes on.
            Record::Returned(_) => {}
            Record::Failed(failure) => out.push_str(&format!("> [!failure] {}\n\n", said_of_failure(failure))),
        }
    }
    out
}

/// What a call does, in a line.
fn said_of(call: &Call) -> Option<String> {
    let text = |name: &str| call.parameters.get(name).and_then(Value::as_str).unwrap_or_default();
    Some(match call.tool.as_str() {
        "read_note" => {
            let path = text("path");
            let name = path.strip_suffix(".md").unwrap_or(path);
            let plain = !name.contains(['[', ']', '|', '#', '^', '*', '\n']);
            let note = if plain { format!("[[{name}]]") } else { literal(name) };
            fill(tr("Reads {note}"), &[("note", &note)])
        }
        "search" => fill(tr("Searches for “{words}”"), &[("words", &literal(text("query")))]),
        "open_note" => tr("Reads the open note").to_string(),
        "list_notes" => tr("Lists the notes").to_string(),
        _ => return None,
    })
}

fn said_of_failure(failure: &Failure) -> String {
    match failure {
        Failure::Model(error) => fill(tr("The model gave no answer: {error}"), &[("error", &verbatim(&reason(error)))]),
        Failure::TooManyCalls => tr("The model called its tools too many times").to_string(),
        Failure::TooLong => tr("The model's answer is too long").to_string(),
    }
}

/// What a server's error says, without the JSON it says it in.
fn reason(error: &str) -> String {
    let json = error.find('{').and_then(|at| error.get(at..));
    let said = json.and_then(|j| serde_json::from_str::<Value>(j).ok());
    let message = said.as_ref().and_then(|v| v.pointer("/error/message").or_else(|| v.get("message")));
    message.and_then(Value::as_str).unwrap_or(error).to_string()
}

/// A text on one line, as code: every sign of it shows.
fn verbatim(text: &str) -> String {
    let sign = |c: char| match c {
        '`' => '\'',
        c if c.is_whitespace() => ' ',
        c => c,
    };
    format!("`{}`", text.chars().take(MAX_SHOWN).map(sign).collect::<String>().trim())
}

/// A text on one line, whose Markdown signs mean nothing.
fn literal(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(MAX_SHOWN) {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(if c.is_whitespace() { ' ' } else { c });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conversation_is_written_as_a_note() {
        let call = |tool: &str, parameters| Record::Called(Call { id: "1".into(), tool: tool.into(), parameters });
        let text = markdown(&[
            Record::User("When?\nWhere?".into()),
            call("search", json!({"query": "*concert*"})),
            call("read_note", json!({"path": "Choir/Spring.md"})),
            call("read_note", json!({"path": "a]]b.md"})),
            call("other", json!(null)),
            Record::Assistant("In May.\n```rust\nlet a = vec![1];".into()),
            Record::Failed(Failure::Model("no\nanswer".into())),
        ]);
        let expected = "> When?\n> Where?\n\n*Searches for “\\*concert\\*”*\n\n*Reads [[Choir/Spring]]*\n\n\
            *Reads a\\]\\]b*\n\nIn May.\n```rust\nlet a = vec![1];\n```\n\n\
            > [!failure] The model gave no answer: `no answer`\n\n";
        assert_eq!(text, expected);
    }

    #[test]
    fn a_servers_error_says_what_is_wrong() {
        let busy = r#"ProviderResponseError: status 503: {"error":{"code":"closed","message":"no `card` is free"}}"#;
        assert_eq!(verbatim(&reason(busy)), "`no 'card' is free`");
        assert_eq!(reason(r#"status 400: {"message": "wrong model"}"#), "wrong model");
        for whole in ["connection refused", "status 500: {not json", "{}", ""] {
            assert_eq!(reason(whole), whole);
        }
    }
}
