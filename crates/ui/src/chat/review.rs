//! The changes the assistant's dreams proposed, in place of the conversation: the person accepts or
//! refuses each, that day or another. The list is the session's ([`pyrite_engine::chat::Proposal`]);
//! a click runs `chat.decide`.
//!
//! From the keyboard: Tab goes through the buttons, the first card's first; Escape goes back.

use egui::{Key, Modifiers};
use pyrite_assistant::say;
use pyrite_engine::Session;
use pyrite_engine::chat::Proposal;
use pyrite_harness::Call;
use pyrite_i18n::{fill, tr};
use serde_json::json;

use super::{boxed, change};
use crate::look::Look;
use crate::panels::hint;
use crate::shell::{Ask, BACKLINKS, row};

/// The height of a card's lines, at most.
const LINES_HEIGHT: f32 = 240.0;

/// The list, when it shows.
#[derive(Default)]
pub(super) struct Review {
    open: bool,
    /// The keyboard goes to the first card's button, once no key is held: a key that repeats would
    /// decide on one card after the other.
    focus: bool,
    /// The proposal being refused with a reason.
    refusing: Option<Refusing>,
}

/// A proposal being refused with a reason.
struct Refusing {
    dream: String,
    id: String,
    why: String,
    /// The field takes the keyboard at the next frame. Its own, and not [`Review::focus`]: the next
    /// card's button took it, and a space typed in the reason accepted that card.
    focus: bool,
}

impl Review {
    pub fn open(&mut self) {
        (self.open, self.focus) = (true, true);
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        *self = Review::default();
    }

    /// The line that leads to the list, while something waits.
    pub fn link(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let waiting = s.chat.proposals.len();
        if waiting == 0 {
            return None;
        }
        let text = fill(tr("Proposals to review: {n}"), &[("n", &waiting)]);
        let resp = row(ui, look, BACKLINKS, &["action"], 0.0, &text, "", None);
        resp.clicked().then(|| Ask::Run("chat.review", json!({})))
    }

    /// The list; what a click asks for.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let back = row(ui, look, BACKLINKS, &["action"], 0.0, tr("Back to the conversation"), "", None);
        let escaped = self.refusing.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if back.clicked() || escaped {
            self.close();
            return None;
        }
        if s.chat.proposals.is_empty() {
            hint(ui, look, BACKLINKS, tr("Nothing to review"));
            if std::mem::take(&mut self.focus) {
                back.request_focus();
            }
            return None;
        }
        ui.add_space(8.0);
        let mut ask = None;
        egui::ScrollArea::vertical().id_salt("chat-review").auto_shrink([false, false]).show(ui, |ui| {
            for proposal in &s.chat.proposals {
                // Its own ids, and not its place's: the next card's button would inherit the keyboard,
                // and a key held.
                let card = ui.push_id((&proposal.dream, &proposal.id), |ui| self.card(ui, look, proposal));
                ask = card.inner.or(ask.take());
                ui.add_space(8.0);
            }
        });
        ask
    }

    fn card(&mut self, ui: &mut egui::Ui, look: &mut Look, p: &Proposal) -> Option<Ask> {
        let call = Call { id: p.id.clone(), tool: p.tool.clone(), parameters: p.parameters.clone() };
        let mut details = vec![say::given(&call, "why").to_string()];
        match p.outdated {
            Some(_) => details.push(tr("The notes changed since: this can't be done any more").to_string()),
            None => details.extend(say::details(&call, &p.shown)),
        }
        details.retain(|d| !d.is_empty());
        let mut ask = None;
        let card = change::Card { title: say::title(&call), details: &details, call: &call, height: LINES_HEIGHT };
        let title = card.show(ui, look, |ui, look| ask = self.answers(ui, look, p));
        if title.clicked() && !matches!(p.tool.as_str(), "create_note" | "remember") {
            return Some(Ask::Open(say::given(&call, "path").to_string()));
        }
        ask
    }

    fn answers(&mut self, ui: &mut egui::Ui, look: &mut Look, p: &Proposal) -> Option<Ask> {
        let decide = |answer: &str, why: &str| {
            Some(Ask::Run("chat.decide", json!({"dream": p.dream, "id": p.id, "answer": answer, "why": why})))
        };
        if let Some(mine) = self.refusing.as_mut().filter(|r| r.dream == p.dream && r.id == p.id) {
            let id = egui::Id::new(("chat-refuse", &p.dream, &p.id));
            let edit = egui::TextEdit::singleline(&mut mine.why).hint_text(tr("Why? The next dream is told"));
            let field = boxed(ui, look, id, edit);
            if std::mem::take(&mut mine.focus) {
                field.request_focus();
                // The click that opened it takes the keyboard for its whole frame.
                mine.focus = ui.input(|i| i.pointer.any_click());
            }
            let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            let refused = change::button(ui, look, tr("Refuse"), true).clicked() || (field.lost_focus() && enter);
            let why = mine.why.clone();
            if refused || (field.lost_focus() && escape) {
                self.refusing = None;
            }
            return if refused { decide("refuse", &why) } else { None };
        }
        let mut ask = None;
        ui.horizontal_wrapped(|ui| {
            let accept = change::button(ui, look, tr("Accept"), p.outdated.is_none());
            if accept.clicked() {
                ask = decide("accept", "");
            }
            let refuse = change::button(ui, look, tr("Refuse"), true);
            if refuse.clicked() {
                ask = decide("refuse", "");
            }
            let held = ui.input(|i| i.key_down(Key::Enter) || i.key_down(Key::Space));
            if self.focus && self.refusing.is_none() && !held {
                self.focus = false;
                if p.outdated.is_none() { accept.request_focus() } else { refuse.request_focus() }
            }
            if change::button(ui, look, tr("Refuse, and say why"), true).clicked() {
                let (dream, id) = (p.dream.clone(), p.id.clone());
                self.refusing = Some(Refusing { dream, id, why: String::new(), focus: true });
                self.focus = false;
            }
        });
        // The next card's buttons take the keyboard once this one is gone.
        self.focus |= ask.is_some();
        ask
    }
}
