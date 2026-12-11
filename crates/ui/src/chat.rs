//! The chat with the assistant, in the right panel: the conversation, shown as a note in
//! Reading view (its links lead to the notes), and the field where the person writes.
//!
//! The conversation itself is `pyrite_harness`'s, over Pyrite's tools (`pyrite_assistant`). The
//! window is handed what reaches a model ([`Connect`]) by the app: here nobody knows what it is.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers};
use pyrite_engine::Session;
use pyrite_engine::chat::{Model, Request};
use pyrite_engine::model::Document;
use pyrite_engine::style::{Node, State};
use pyrite_harness::{Agent, Assistant, Call, Failure, Outcome, Record};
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
        self.page.show(ui, look, s, records, s.chat.busy).or(ask)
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
    /// What `doc` was made of: the records, the last one's length, whether a turn is under way.
    key: Option<(usize, usize, bool)>,
    doc: Document,
    editor: Editor,
    /// The callouts that fold, as `doc` has them: their lines, and the record each shows.
    folds: Vec<(Range<usize>, usize)>,
    /// The line kept for what shows the model at work.
    waiting: Option<usize>,
    /// The records whose callout the person unfolded.
    open: BTreeSet<usize>,
    /// A fold changed at the last frame.
    folded_now: bool,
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
            let written = markdown(records, &self.open, busy);
            self.doc = Document::from_text(&written.text).unwrap_or_default();
            (self.folds, self.waiting) = (written.folds, written.waiting);
        }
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
        // Nothing said yet, or a call done: it says what it does; else the icon alone.
        let silent = !matches!(records.last(), Some(Record::Assistant(_) | Record::Thought(_)));
        self.waiting(ui, look, area, silent);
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
            // The conversation's own: no note's fold changes.
            Action::Run("format.toggleCalloutFold", params) => {
                let block = params.get("block").and_then(Value::as_u64)?;
                let block = usize::try_from(block).ok()?;
                let &(_, record) = self.folds.iter().find(|(lines, _)| lines.contains(&block))?;
                if !self.open.remove(&record) {
                    self.open.insert(record);
                }
                self.key = None;
                self.folded_now = true;
                ui.ctx().request_repaint();
                None
            }
            _ => None,
        }
    }
}

impl Page {
    /// While the model works, where its next words will come: an icon and, when `label`, what
    /// it is doing. The theme draws and moves both (`.chat-waiting`, its icon chosen by
    /// `--chat-waiting-icon`).
    fn waiting(&self, ui: &egui::Ui, look: &mut Look, area: egui::Rect, label: bool) {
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
        if label {
            let path = [BACKLINKS, root, Node::with("span", &["chat-waiting-label"])];
            let style = look.style_of(id.with("label"), &path);
            let galley = painter.layout_no_wrap(
                tr("Thinking…").to_string(),
                look.font(&style),
                crate::look::tint(style.color, &style),
            );
            let gap = size / 2.0;
            let left = if rtl { at.left() - gap - galley.size().x } else { at.right() + gap };
            painter.galley(
                egui::pos2(left, line.center().y - galley.size().y / 2.0),
                galley,
                egui::Color32::PLACEHOLDER,
            );
        }
    }
}

/// The conversation, written as a note, with the callouts that fold: their lines, and the
/// record each shows. What the model thought, and each call with what it gave back, fold; those
/// in `open` show unfolded (a call's parameters and result then follow its title). While a turn
/// is under way, a line at its end is kept for what shows the model at work: where it will
/// speak.
fn markdown(records: &[Record], open: &BTreeSet<usize>, busy: bool) -> Written {
    let mut out = String::new();
    let mut folds = Vec::new();
    let mut fold = |out: &mut String, record: usize, kind: &str, title: &str, body: &str| {
        let first = out.matches('\n').count();
        let sign = if open.contains(&record) { '+' } else { '-' };
        out.push_str(&format!("> [!{kind}]{sign} {title}\n"));
        for line in body.trim_end().lines() {
            out.push_str(&format!("> {line}\n"));
        }
        folds.push((first..out.matches('\n').count(), record));
        out.push('\n');
    };
    let thinking = busy.then(|| records.len().saturating_sub(1));
    for (i, record) in records.iter().enumerate() {
        match record {
            Record::User(text) => {
                let quote: Vec<String> = text.lines().map(|l| format!("> {l}")).collect();
                out.push_str(&quote.join("\n"));
                out.push_str("\n\n");
            }
            Record::Assistant(text) => {
                out.push_str(&closed(text.trim()));
                out.push_str("\n\n");
            }
            Record::Thought(text) => {
                let title = if thinking == Some(i) { tr("Thinking…") } else { tr("Reasoning") };
                fold(&mut out, i, "quote", title, &closed(text.trim()));
            }
            Record::Called(call) => {
                let title = said_of(call).unwrap_or_else(|| verbatim(&call.tool));
                let returned = records.iter().skip(i).find_map(|r| match r {
                    Record::Returned(r) if r.id == call.id => Some(&r.outcome),
                    _ => None,
                });
                fold(&mut out, i, "example", &title, "");
                // Under the title, not in the callout, whose lines take no block of code.
                if open.contains(&i) {
                    out.push_str(&call_body(call, returned));
                    out.push_str("\n\n");
                }
            }
            // Shown with its call.
            Record::Returned(_) => {}
            Record::Failed(failure) => out.push_str(&format!("> [!failure] {}\n\n", said_of_failure(failure))),
        }
    }
    // The next words come here: room for what shows the model at work (`Page::waiting`).
    let waiting = busy.then(|| out.matches('\n').count());
    if waiting.is_some() {
        out.push_str("\u{a0}\n");
    }
    Written { text: out, folds, waiting }
}

/// The conversation as a note.
#[derive(Debug, Default, PartialEq)]
struct Written {
    text: String,
    /// The callouts that fold: their lines, and the record each shows.
    folds: Vec<(Range<usize>, usize)>,
    /// While a turn is under way, the line kept for what shows the model at work.
    waiting: Option<usize>,
}

/// What the model said: a block of code left open (the answer was cut) would take in all that
/// follows.
fn closed(text: &str) -> String {
    let mut text = text.to_string();
    if text.lines().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1 {
        text.push_str("\n```");
    }
    text
}

/// A call whole, to be read: what the model gave the tool (on a line when it is short), and
/// what the tool gave back, laid out as fits the tool. The model is given the same, as it came.
fn call_body(call: &Call, returned: Option<&Outcome>) -> String {
    let mut body = parameters(&call.parameters);
    let mut add = |part: &str| {
        if !body.is_empty() && !part.is_empty() {
            body.push('\n');
        }
        body.push_str(part);
    };
    let said = |text: &str| format!("*{text}*");
    match returned {
        Some(Outcome::Done(text)) => add(&result(&call.tool, text)),
        Some(Outcome::Failed(text)) => {
            add(&said(tr("The tool failed:")));
            add(&code(text, ""));
        }
        Some(Outcome::Refused) => add(&said(tr("Not allowed"))),
        Some(Outcome::Cancelled) => add(&said(tr("Cancelled before it ran"))),
        None => {}
    }
    body
}

/// Parameters of a few words on one line (`path: Choir/Spring.md`), others laid out as JSON;
/// none, nothing.
fn parameters(parameters: &Value) -> String {
    const SHORT: usize = 80;
    let scalar = |v: &Value| match v {
        Value::String(text) if !text.contains('\n') => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
        _ => None,
    };
    match parameters {
        Value::Null => String::new(),
        Value::Object(map) if map.is_empty() => String::new(),
        Value::Object(map) => {
            let line: Option<Vec<String>> = map.iter().map(|(k, v)| scalar(v).map(|v| format!("{k}: {v}"))).collect();
            match line.map(|l| l.join(", ")).filter(|l| l.chars().count() <= SHORT) {
                Some(line) => verbatim(&line),
                None => code(&serde_json::to_string_pretty(parameters).unwrap_or_default(), "json"),
            }
        }
        other => code(&serde_json::to_string_pretty(other).unwrap_or_default(), "json"),
    }
}

/// What a tool gave back, as fits it: the notes found or listed as links, a note's text as
/// it is, other JSON laid out on lines.
fn result(tool: &str, text: &str) -> String {
    let json = serde_json::from_str::<Value>(text).ok();
    let laid_out = match (tool, &json) {
        ("list_notes", _) => Some(text.lines().map(listed).collect::<Vec<_>>().join("\n")),
        ("search", Some(found)) => found_notes(found),
        ("open_note", Some(note)) => open_note(note),
        _ => None,
    };
    laid_out.unwrap_or_else(|| match json {
        Some(json @ (Value::Object(_) | Value::Array(_))) => {
            code(&serde_json::to_string_pretty(&json).unwrap_or_default(), "json")
        }
        _ => code(text, ""),
    })
}

/// A line of `list_notes`: a note, or where the list was cut.
fn listed(line: &str) -> String {
    if line.starts_with("[cut at ") { format!("*{}*", literal(line)) } else { format!("- {}", note_link(line)) }
}

/// A search's notes, one a line: its link, then the first line found in it.
fn found_notes(found: &Value) -> Option<String> {
    let results = found.get("results")?.as_array()?;
    let lines: Vec<String> = results
        .iter()
        .map(|r| {
            let link = note_link(r.get("path").and_then(Value::as_str).unwrap_or_default());
            let matches = r.get("matches").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let first = matches.first().and_then(|m| m.get("text")).and_then(Value::as_str).unwrap_or_default();
            let more = match matches.len() {
                0 | 1 => String::new(),
                n => format!(" (+{})", n.saturating_sub(1)),
            };
            if first.trim().is_empty() {
                format!("- {link}")
            } else {
                format!("- {link}: {}{more}", literal(first.trim()))
            }
        })
        .collect();
    Some(if lines.is_empty() { format!("*{}*", tr("No results")) } else { lines.join("\n") })
}

/// The open note: its link, what is selected in it, and its text.
fn open_note(note: &Value) -> Option<String> {
    let text = note.get("text")?.as_str()?;
    let mut out = note.get("path").and_then(Value::as_str).map(note_link).unwrap_or_default();
    let selected = note.get("selected").and_then(Value::as_str).unwrap_or_default();
    if !selected.trim().is_empty() {
        out.push_str(&format!("\n*{}*\n{}", tr("Selected text:"), code(selected, "")));
    }
    out.push_str(&format!("\n{}", code(text, "")));
    Some(out.trim_start().to_string())
}

/// A link to a note of the vault, or its name when a link couldn't hold it.
fn note_link(path: &str) -> String {
    let name = path.strip_suffix(".md").unwrap_or(path);
    let plain = !name.is_empty() && !name.contains(['[', ']', '|', '#', '^', '*', '\n']);
    if plain { format!("[[{name}]]") } else { literal(name) }
}

/// `text` as a block of code, whatever it holds: its fence is longer than any run of backticks
/// in it.
fn code(text: &str, language: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}{language}\n{}\n{fence}", text.trim_end())
}

/// What a call does, in a line.
fn said_of(call: &Call) -> Option<String> {
    let text = |name: &str| call.parameters.get(name).and_then(Value::as_str).unwrap_or_default();
    Some(match call.tool.as_str() {
        "read_note" => fill(tr("Reads {note}"), &[("note", &note_link(text("path")))]),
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
        let call =
            |id: &str, tool: &str, parameters| Record::Called(Call { id: id.into(), tool: tool.into(), parameters });
        let returned = |id: &str, outcome| Record::Returned(pyrite_harness::Returned { id: id.into(), outcome });
        let records = [
            Record::User("When?\nWhere?".into()),
            Record::Thought("Look in the notes.".into()),
            call("1", "search", json!({"query": "*concert*"})),
            returned("1", Outcome::Done("Choir/Spring.md\n```x".into())),
            call("2", "read_note", json!({"path": "a]]b.md"})),
            returned("2", Outcome::Failed("no note".into())),
            call("3", "other", json!(null)),
            returned("3", Outcome::Cancelled),
            Record::Assistant("In May.\n```rust\nlet a = vec![1];".into()),
            Record::Failed(Failure::Model("no\nanswer".into())),
        ];
        let Written { text, folds, waiting } = markdown(&records, &BTreeSet::from([2, 4]), false);
        let expected = "> When?\n> Where?\n\n\
            > [!quote]- Reasoning\n> Look in the notes.\n\n\
            > [!example]+ Searches for “\\*concert\\*”\n\n\
            `query: *concert*`\n````\nChoir/Spring.md\n```x\n````\n\n\
            > [!example]+ Reads a\\]\\]b\n\n\
            `path: a]]b.md`\n*The tool failed:*\n```\nno note\n```\n\n\
            > [!example]- `other`\n\n\
            In May.\n```rust\nlet a = vec![1];\n```\n\n\
            > [!failure] The model gave no answer: `no answer`\n\n";
        assert_eq!(text, expected);
        // A call's title alone folds: a click in what it gave back selects it.
        assert_eq!(folds, [(3..5, 1), (6..7, 2), (14..15, 4), (22..23, 6)]);
        assert_eq!(waiting, None);
        let cancelled = markdown(&records, &BTreeSet::from([6]), false).text;
        assert!(cancelled.contains("> [!example]+ `other`\n\n*Cancelled before it ran*\n\n"), "{cancelled}");

        // Under way: the model thinks where it will speak; a line is kept there for it.
        let thinking = markdown(&records[..2], &BTreeSet::new(), true);
        assert!(thinking.text.ends_with("> [!quote]- Thinking…\n> Look in the notes.\n\n\u{a0}\n"), "{thinking:?}");
        assert_eq!(thinking.waiting, Some(6));
    }

    /// What a tool gave back reads as fits it, never as raw JSON when it can be helped.
    #[test]
    fn a_calls_result_is_laid_out_to_be_read() {
        assert_eq!(parameters(&json!({"path": "Choir/Spring.md"})), "`path: Choir/Spring.md`");
        assert_eq!(parameters(&json!({})), "");
        let long = json!({"query": "x".repeat(90)});
        assert!(parameters(&long).starts_with("```json\n{\n"), "{}", parameters(&long));
        assert!(parameters(&json!({"a": [1]})).starts_with("```json"));

        let listed = result("list_notes", "Choir/Spring.md\na]]b.md\n[cut at 3 characters]");
        assert_eq!(listed, "- [[Choir/Spring]]\n- a\\]\\]b\n*\\[cut at 3 characters\\]*");

        let found = json!({"count": 2, "results": [
            {"path": "Choir/Spring.md", "matches": [{"text": "The *concert*"}, {"text": "again"}]},
            {"path": "Old.md", "matches": []},
        ]});
        assert_eq!(result("search", &found.to_string()), "- [[Choir/Spring]]: The \\*concert\\* (+1)\n- [[Old]]");
        assert_eq!(result("search", r#"{"results": []}"#), "*No results*");

        let open = json!({"path": "Choir/Spring.md", "selected": "May", "text": "# Spring\nIn May."});
        assert_eq!(
            result("open_note", &open.to_string()),
            "[[Choir/Spring]]\n*Selected text:*\n```\nMay\n```\n```\n# Spring\nIn May.\n```"
        );

        // Another tool's JSON laid out on lines; text as it is; JSON cut short as text.
        assert_eq!(result("other", r#"{"count":1}"#), "```json\n{\n  \"count\": 1\n}\n```");
        assert_eq!(result("read_note", "# Spring\n```x"), "````\n# Spring\n```x\n````");
        assert_eq!(result("search", "{\"results\": [\n[cut"), "```\n{\"results\": [\n[cut\n```");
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
