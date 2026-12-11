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
use crate::panels::{hint, icon_button};
use crate::shell::{Ask, BACKLINKS};

/// The id of the conversation's scroll position: no tab has it (nor the page preview).
const CHAT_TAB: u64 = u64::MAX - 1;
/// Rows of the field where the person writes, when it is empty.
const FIELD_ROWS: usize = 3;
/// Characters of a search, or of an error, shown in the conversation.
const MAX_SHOWN: usize = 300;
/// An address, as an example of what the field wants.
const EXAMPLE_ADDRESS: &str = "http://127.0.0.1:11434/v1";
const EXAMPLE_MODEL: &str = "gemma4:12b";

/// Reaches a model; it asks the window for a frame each time something comes.
pub type Connect = Box<dyn Fn(&Model, &egui::Context) -> Box<dyn Agent>>;

#[derive(Default)]
pub struct ChatPane {
    /// The conversation, with the model and the vault it is about.
    talk: Option<Talk>,
    /// What the person is writing.
    draft: String,
    /// The model being chosen.
    choosing: Option<Model>,
    /// The model the window last talked with.
    known: Option<Model>,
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
        let Some(model) = s.chat.model.clone() else { return };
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
    }
}

impl ChatPane {
    /// Put the caret in the field at the next frame.
    pub fn focus(&mut self) {
        self.focus = true;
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
        // Chosen meanwhile, here or by an agent: the form has no more use.
        if self.known != s.chat.model {
            self.known = s.chat.model.clone();
            self.focus |= self.choosing.take().is_some();
        }
        if s.vault_root.is_none() {
            hint(ui, look, BACKLINKS, "Open a vault");
            return None;
        }
        if s.chat.model.is_none() && self.choosing.is_none() {
            self.choosing = Some(Model::default());
        }
        if let Some(model) = self.choosing.take() {
            return self.choose(ui, look, s, model);
        }
        let mut ask = None;
        crate::frame::panel(egui::Panel::bottom("chat-foot")).frame(egui::Frame::NONE).show(ui, |ui| {
            crate::mirror::from_right(ui, crate::mirror::window(), |ui| ask = self.foot(ui, look, s));
        });
        let records = self.talk.as_ref().map_or(&[][..], |t| t.assistant.records());
        self.page.show(ui, look, s, records).or(ask)
    }

    /// The model's form: its server, its name.
    fn choose(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, mut model: Model) -> Option<Ask> {
        let mut field = |ui: &mut egui::Ui, label: &str, text: &mut String, example: &str| {
            ui.label(label);
            let edit = egui::TextEdit::singleline(text).hint_text(example);
            let r = boxed(ui, look, egui::Id::new(("chat-model", example)), edit);
            ui.add_space(6.0);
            if std::mem::take(&mut self.focus) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.asked = Some(ChatAsk::Leave);
            }
            r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        };
        let mut save = field(ui, tr("Server address"), &mut model.address, EXAMPLE_ADDRESS);
        save |= field(ui, tr("Model name"), &mut model.model, EXAMPLE_MODEL);
        hint(
            ui,
            look,
            BACKLINKS,
            "The assistant reads your notes and can't change them. What it reads goes to the server you name here.",
        );
        ui.add_space(6.0);
        let mut cancel = false;
        ui.horizontal(|ui| {
            let act = look.style(&[BACKLINKS, Node::with("item", &["action"])]);
            let text = |t: &str| egui::RichText::new(t).color(color(act.color));
            save |= ui.button(text(tr("Save"))).clicked();
            cancel = s.chat.model.is_some() && ui.button(text(tr("Cancel"))).clicked();
        });
        // Saved as it was: there is nothing to do.
        if cancel || save && s.chat.model.as_ref() == Some(&model) {
            self.focus = true;
            return None;
        }
        let params = json!({"address": model.address, "model": model.model});
        // A wrong address: the status bar says so, and the form stays.
        self.choosing = Some(model);
        save.then_some(Ask::Run("chat.setModel", params))
    }

    /// Ask for the model, in its form.
    pub fn ask_model(&mut self, s: &Session) {
        self.choosing = Some(s.chat.model.clone().unwrap_or_default());
        self.focus = true;
    }

    /// The field, and the buttons under it.
    fn foot(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let mut ask = None;
        ui.add_space(4.0);
        if s.chat.busy && !matches!(self.records().last(), Some(Record::Assistant(_))) {
            hint(ui, look, BACKLINKS, "Thinking…");
        }
        let id = egui::Id::new("chat-field");
        if ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
            self.asked = Some(ChatAsk::Commands);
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
        }
        let enter = field.has_focus() && ui.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Enter));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut button = |id: &str| {
                let Some(spec) = s.registry().get(id) else { return false };
                icon_button(ui, look, BACKLINKS, spec.icon, tr(spec.label), s.shortcut(spec), None).clicked()
            };
            let send = !s.chat.busy && button("chat.send");
            if (send || enter)
                && !self.draft.trim().is_empty()
                && s.registry().get("chat.send").is_some_and(|c| s.why_off(c).is_none())
            {
                ask = Some(Ask::Run("chat.send", json!({"text": std::mem::take(&mut self.draft)})));
            }
            if s.chat.busy && button("chat.stop") {
                ask = Some(Ask::Run("chat.stop", json!({})));
            }
            if button("chat.new") {
                ask = Some(Ask::Run("chat.new", json!({})));
            }
            if button("chat.setModel") {
                self.ask_model(s);
            }
            if let Some(model) = &s.chat.model {
                let style = look.style(&[BACKLINKS, Node::with("span", &["hint"])]);
                let name = egui::RichText::new(&model.model).color(color(style.color)).font(look.font(&style));
                ui.add(egui::Label::new(name).truncate());
            }
        });
        ask
    }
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
