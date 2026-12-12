//! Settings › Hotkeys: every command the user can give a key to, filtered as they type. A
//! click on a command's key listens for the next one pressed, a click on its `+` for a key
//! more; a key another command has is given only after asking.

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
    /// `owner` has the key: taken from it if the user says so (`adding`: as a key more).
    Taken { command: &'static str, key: String, owner: &'static str, adding: bool },
}

/// The command waiting for a key: for its own (`adding` false), or for one more.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Listening {
    command: &'static str,
    adding: bool,
}

/// Which commands the list shows, by their keys (Obsidian's chips).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Shown {
    #[default]
    All,
    /// Those with a key.
    Assigned,
    /// Those whose key the user chose.
    Mine,
    /// Those without a key.
    Unassigned,
}

const CHIPS: [(Shown, &str); 4] = [
    (Shown::All, "All"),
    (Shown::Assigned, "Assigned"),
    (Shown::Mine, "Assigned by me"),
    (Shown::Unassigned, "Unassigned"),
];

/// The list's state while the settings are open.
#[derive(Default)]
pub struct Editor {
    filter: String,
    shown: Shown,
    /// The commands a key runs, pressed after a click on ⌨ (its name, as `Mod+F`).
    key_filter: Option<String>,
    /// ⌨ was clicked: the next key pressed filters the list.
    key_listening: bool,
    /// The command waiting for a key.
    listening: Option<Listening>,
    answer: Option<Answer>,
    /// A row's height with its separator, as last drawn: a row out of view takes its room
    /// only (some 500 commands).
    pitch: Option<f32>,
}

/// Room left at the list's right edge: the scroll bar floats over it.
const BAR_ROOM: f32 = 18.0;
/// What a key's button shows for a command without one.
const NO_KEY: &str = "—";

impl Editor {
    /// Take the key pressed for the command waiting for one. Runs before anything else reads
    /// the keys: Escape only stops listening, it doesn't close the window.
    pub(crate) fn listen(&mut self, ctx: &egui::Context, s: &Session, runs: &mut Vec<(String, Value)>) {
        if self.key_listening {
            if let Some((key, modifiers)) = take_key(ctx) {
                self.key_listening = false;
                if key != Key::Escape {
                    let (key, m) = mac_keys(key, modifiers);
                    self.key_filter = Some(shortcut_name(key, m.command, m.shift, m.alt));
                }
            }
            return;
        }
        let Some(Listening { command, adding }) = self.listening else { return };
        let Some((key, modifiers)) = take_key(ctx) else { return };
        self.listening = None;
        if key != Key::Escape {
            let (key, m) = mac_keys(key, modifiers);
            self.give(s, command, &shortcut_name(key, m.command, m.shift, m.alt), adding, runs);
        }
    }

    /// Stop what was going on (another section is shown).
    pub(crate) fn stop(&mut self) {
        self.listening = None;
        self.key_listening = false;
        self.answer = None;
    }

    /// Give `key` (`""`: none) to a command, as its own or one more (`adding`), or say why not.
    fn give(&mut self, s: &Session, command: &'static str, key: &str, adding: bool, runs: &mut Vec<(String, Value)>) {
        self.answer = None;
        match s.key_problem(command, key).filter(|_| !key.is_empty()) {
            None => runs.push(run(command, key, adding, false)),
            Some(KeyProblem::Reserved) => self.answer = Some(Answer::Reserved(command)),
            Some(KeyProblem::UsedBy(owner)) => {
                self.answer = Some(Answer::Taken { command, key: key.to_string(), owner, adding })
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, s: &Session, runs: &mut Vec<(String, Value)>) {
        ui.horizontal(|ui| {
            // ⌨: the next key pressed shows the commands it runs; clicked again, all of them.
            let by_key = self.key_listening || self.key_filter.is_some();
            let keyboard = ui.selectable_label(by_key, "⌨").on_hover_text(tr("Search by key"));
            if keyboard.clicked() {
                self.key_listening = !by_key;
                self.key_filter = None;
                self.listening = None;
            }
            let hint = if self.key_listening { tr("Press a key…") } else { tr("Filter commands…") };
            match &self.key_filter {
                Some(key) => {
                    ui.label(egui::RichText::new(key_label(key)).strong());
                }
                None => {
                    let filter = crate::mirror::field(egui::TextEdit::singleline(&mut self.filter)).hint_text(hint);
                    ui.add(filter.desired_width(f32::INFINITY));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (shown, label) in CHIPS {
                if ui.selectable_label(self.shown == shown, tr(label)).clicked() {
                    self.shown = shown;
                }
            }
        });
        ui.separator();
        let by_key = self.key_filter.clone();
        let by_key = by_key.as_deref();
        let wanted = self.shown;
        let keep = |h: &Hotkey| {
            let has_key = !h.key.is_empty() || !h.more.is_empty();
            let shown = match wanted {
                Shown::All => true,
                Shown::Assigned => has_key,
                Shown::Mine => h.custom || !h.more.is_empty(),
                Shown::Unassigned => !has_key,
            };
            shown && by_key.is_none_or(|k| h.key == k || h.more.iter().any(|m| m == k))
        };
        let filter = if by_key.is_some() { String::new() } else { self.filter.clone() };
        let list: Vec<Hotkey> = rows(s, &filter).into_iter().filter(keep).collect();
        let width = ui.available_width();
        for hotkey in list {
            // A row waiting for a key, or saying what became of it, is always drawn.
            let busy = self.listening.is_some_and(|l| l.command == hotkey.spec_id) || self.answer.is_some();
            if let Some(pitch) = self.pitch
                && !busy
                && !ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, pitch)))
            {
                ui.add_space(pitch);
                continue;
            }
            let top = ui.cursor().min.y;
            self.row(ui, s, &hotkey, runs);
            ui.separator();
            if !busy {
                self.pitch = Some(ui.cursor().min.y - top);
            }
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, s: &Session, h: &Hotkey, runs: &mut Vec<(String, Value)>) {
        ui.horizontal(|ui| {
            ui.label(tr(h.label));
            // Two commands can have the same name (a panel's tab and its button).
            ui.weak(tr(h.location));
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                ui.add_space(BAR_ROOM);
                let listening = self.listening;
                let waiting = |adding| listening == Some(Listening { command: h.spec_id, adding });
                let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
                if !h.key.is_empty() || waiting(true) {
                    let plus =
                        if waiting(true) { tr("Press the keys… Esc to cancel").to_string() } else { "+".into() };
                    if ui.add(egui::Button::new(plus).stroke(stroke)).on_hover_text(tr("Add a hotkey")).clicked() {
                        self.listening = Some(Listening { command: h.spec_id, adding: true });
                        self.answer = None;
                    }
                }
                // From the end: `+`, the keys added (each with its ×), the command's own.
                for key in h.more.iter().rev() {
                    if ui.small_button("×").on_hover_text(tr("Remove hotkey")).clicked() {
                        runs.push(run(h.spec_id, key, true, true));
                    }
                    ui.add(egui::Button::new(key_label(key)).stroke(stroke).sense(egui::Sense::hover()));
                }
                let shown = match (waiting(false), h.key.is_empty()) {
                    (true, _) => tr("Press the keys… Esc to cancel").to_string(),
                    (false, true) => NO_KEY.to_string(),
                    (false, false) => key_label(&h.key),
                };
                if ui.add(egui::Button::new(shown).stroke(stroke)).clicked() {
                    self.listening = Some(Listening { command: h.spec_id, adding: false });
                    self.answer = None;
                }
                if h.custom && ui.small_button(tr("Reset")).clicked() {
                    self.give(s, h.spec_id, h.default, false, runs);
                }
                if !h.key.is_empty() && ui.small_button("×").on_hover_text(tr("Remove hotkey")).clicked() {
                    self.give(s, h.spec_id, "", false, runs);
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
            Some(Answer::Taken { command, key, owner, adding }) if *command == h.spec_id => {
                let label = s.registry().get(owner).map_or(*owner, |spec| tr(spec.label));
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.weak(tr("Already used by {command}").replace("{command}", label));
                    if ui.button(tr("Reassign")).clicked() {
                        let (id, mut params) = run(command, key, *adding, false);
                        if let Some(o) = params.as_object_mut() {
                            o.insert("replace".into(), json!(true));
                        }
                        runs.push((id, params));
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

/// The command that gives `key` to `command`: as its own (`hotkeys.set`), or one more
/// (`hotkeys.add`), or that takes an added one off (`remove`).
fn run(command: &str, key: &str, adding: bool, remove: bool) -> (String, Value) {
    if adding {
        ("hotkeys.add".into(), json!({"command": command, "key": key, "remove": remove}))
    } else {
        ("hotkeys.set".into(), json!({"command": command, "key": key}))
    }
}

/// The key pressed in this frame, if any: taken, no one else sees the keys of this frame.
fn take_key(ctx: &egui::Context) -> Option<(Key, egui::Modifiers)> {
    ctx.input_mut(|i| {
        let found = i.events.iter().find_map(|e| match e {
            Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
            _ => None,
        });
        if found.is_some() {
            i.events.clear();
        }
        found
    })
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
