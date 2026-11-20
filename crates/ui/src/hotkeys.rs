//! Settings › Hotkeys: every command the user can give a key to, filtered as they type. A
//! click on a command's key listens for the next one pressed; a key another command has is
//! given only after asking.

use egui::{Event, Key};
use pyrite_engine::Session;
use pyrite_engine::fuzzy;
use pyrite_engine::hotkeys::{Hotkey, KeyProblem};
use pyrite_i18n::tr;
use serde_json::{Value, json};

use crate::bars::key_label;
use crate::keys::{mac_keys, shortcut_name};

/// What came of the key pressed for a command, shown under it.
enum Answer {
    /// The key can't be given.
    Reserved(&'static str),
    /// `owner` has the key: taken from it if the user says so.
    Taken { command: &'static str, key: String, owner: &'static str },
}

/// The list's state while the settings are open.
#[derive(Default)]
pub struct Editor {
    filter: String,
    /// The command waiting for its key.
    listening: Option<&'static str>,
    answer: Option<Answer>,
}

/// Room left at the list's right edge: the scroll bar floats over it.
const BAR_ROOM: f32 = 18.0;
/// What a key's button shows for a command without one.
const NO_KEY: &str = "—";

impl Editor {
    /// Take the key pressed for the command waiting for one. Runs before anything else reads
    /// the keys: Escape only stops listening, it doesn't close the window.
    pub(crate) fn listen(&mut self, ctx: &egui::Context, s: &Session, runs: &mut Vec<(String, Value)>) {
        let Some(command) = self.listening else { return };
        let pressed = ctx.input_mut(|i| {
            let found = i.events.iter().find_map(|e| match e {
                Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            });
            if found.is_some() {
                i.events.clear();
            }
            found
        });
        let Some((key, modifiers)) = pressed else { return };
        self.listening = None;
        if key != Key::Escape {
            let (key, m) = mac_keys(key, modifiers);
            self.give(s, command, &shortcut_name(key, m.command, m.shift, m.alt), runs);
        }
    }

    /// Stop what was going on (another section is shown).
    pub(crate) fn stop(&mut self) {
        self.listening = None;
        self.answer = None;
    }

    /// Give `key` (`""`: none) to a command, or say why not.
    fn give(&mut self, s: &Session, command: &'static str, key: &str, runs: &mut Vec<(String, Value)>) {
        self.answer = None;
        match s.key_problem(command, key).filter(|_| !key.is_empty()) {
            None => runs.push(("hotkeys.set".into(), json!({"command": command, "key": key}))),
            Some(KeyProblem::Reserved) => self.answer = Some(Answer::Reserved(command)),
            Some(KeyProblem::UsedBy(owner)) => {
                self.answer = Some(Answer::Taken { command, key: key.to_string(), owner })
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, s: &Session, runs: &mut Vec<(String, Value)>) {
        let filter =
            crate::mirror::field(egui::TextEdit::singleline(&mut self.filter)).hint_text(tr("Filter commands…"));
        ui.add(filter.desired_width(f32::INFINITY));
        ui.separator();
        for hotkey in rows(s, &self.filter) {
            self.row(ui, s, &hotkey, runs);
            ui.separator();
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, s: &Session, h: &Hotkey, runs: &mut Vec<(String, Value)>) {
        ui.horizontal(|ui| {
            ui.label(tr(h.label));
            // Two commands can have the same name (a panel's tab and its button).
            ui.weak(tr(h.location));
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                ui.add_space(BAR_ROOM);
                let shown = match (self.listening == Some(h.spec_id), h.key.is_empty()) {
                    (true, _) => tr("Press the keys… Esc to cancel").to_string(),
                    (false, true) => NO_KEY.to_string(),
                    (false, false) => key_label(&h.key),
                };
                let button = egui::Button::new(shown).stroke(ui.visuals().widgets.noninteractive.bg_stroke);
                if ui.add(button).clicked() {
                    self.listening = Some(h.spec_id);
                    self.answer = None;
                }
                if h.custom && ui.small_button(tr("Reset")).clicked() {
                    self.give(s, h.spec_id, h.default, runs);
                }
                if !h.key.is_empty() && ui.small_button("×").on_hover_text(tr("Remove hotkey")).clicked() {
                    self.give(s, h.spec_id, "", runs);
                }
            });
        });
        self.answer_row(ui, s, h, runs);
    }

    /// Under a command, what became of the key pressed for it.
    fn answer_row(&mut self, ui: &mut egui::Ui, s: &Session, h: &Hotkey, runs: &mut Vec<(String, Value)>) {
        match &self.answer {
            Some(Answer::Reserved(command)) if *command == h.spec_id => {
                ui.weak(tr("Pyrite keeps this key: choose another one"));
            }
            Some(Answer::Taken { command, key, owner }) if *command == h.spec_id => {
                let label = s.registry().get(owner).map_or(*owner, |spec| tr(spec.label));
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.weak(tr("Already used by {command}").replace("{command}", label));
                    if ui.button(tr("Reassign")).clicked() {
                        runs.push(("hotkeys.set".into(), json!({"command": command, "key": key, "replace": true})));
                        close = true;
                    }
                    close |= ui.button(tr("Cancel")).clicked();
                });
                if close {
                    self.answer = None;
                }
            }
            _ => {}
        }
    }
}

/// How well a command matches what is typed: its name in the user's language first, then in
/// English, its id, and last its key.
fn score(h: &Hotkey, q: &str) -> Option<i32> {
    let named = [(tr(h.label), 10), (h.label, 5), (h.spec_id, 0)];
    let best = named.iter().filter_map(|(t, bonus)| Some(fuzzy::score(q, t)?.score.saturating_add(*bonus))).max();
    best.or_else(|| key_label(&h.key).to_lowercase().contains(&q.to_lowercase()).then_some(0))
}

/// The commands that match what is typed, the best first; all of them by name when nothing is.
fn rows(s: &Session, filter: &str) -> Vec<Hotkey> {
    let q = filter.trim();
    let mut rows: Vec<(i32, Hotkey)> = s.hotkeys().into_iter().filter_map(|h| Some((score(&h, q)?, h))).collect();
    rows.sort_by_key(|(_, h)| tr(h.label).to_lowercase());
    if !q.is_empty() {
        rows.sort_by_key(|(sc, _)| std::cmp::Reverse(*sc));
    }
    rows.into_iter().map(|(_, h)| h).collect()
}
