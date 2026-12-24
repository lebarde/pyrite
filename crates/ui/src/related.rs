//! The related notes (`link.related`), in the right panel: those that speak of the same things as the open
//! one, first those it isn't linked to. A click opens one, Link writes a link to it at the caret. Under
//! each name, the words that bring the two together: a reason, not a score.

use pyrite_engine::Session;
use pyrite_engine::model::VaultPath;
use pyrite_engine::style::Node;
use pyrite_engine::vault_map;
use pyrite_i18n::tr;
use serde_json::{Value, json};

use crate::look::{Look, color};
use crate::panels::hint;
use crate::shell::{Ask, BACKLINKS, heading, open_ask, row, split_name};

/// The panel, and what it shows until something changes.
#[derive(Default)]
pub struct Related {
    /// The note, the map's version, the links' version.
    key: Option<(String, u64, u64)>,
    notes: Vec<Value>,
}

impl Related {
    /// Show the notes related to `current`; what the person asks of the window comes back.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session, current: Option<&str>) -> Option<Ask> {
        heading(ui, look, BACKLINKS, tr("Related Notes"));
        let Some(current) = current else {
            hint(ui, look, BACKLINKS, tr("Open a note of a vault"));
            return None;
        };
        if let Some(reason) = vault_map::refused(s) {
            hint(ui, look, BACKLINKS, tr(reason));
            return None;
        }
        if vault_map::shown(s).is_none() {
            hint(ui, look, BACKLINKS, tr("Reading the vault…"));
            return None;
        }
        let key = (current.to_string(), s.vault_map.version, s.graph.version());
        if self.key.as_ref() != Some(&key) {
            let answer = s.run("link.related", &json!({"path": current})).unwrap_or_default();
            self.notes = answer.get("related").and_then(Value::as_array).cloned().unwrap_or_default();
            self.key = Some(key);
        }
        let mut ask = None;
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            for (title, linked) in [(tr("Not linked yet"), false), (tr("Linked"), true)] {
                let own = |n: &&Value| n.get("linked").and_then(Value::as_bool) == Some(linked);
                let count = self.notes.iter().filter(own).count();
                if count == 0 && linked {
                    continue;
                }
                row(ui, look, BACKLINKS, &["section"], 0.0, title, &count.to_string(), None);
                if count == 0 {
                    hint(ui, look, BACKLINKS, tr("No other note speaks of the same things"));
                }
                for note in self.notes.iter().filter(own) {
                    ask = related_row(ui, look, s, note, linked).or(ask.take());
                }
            }
        });
        ask
    }
}

/// A note, why it is there, and, when it isn't linked yet, the way to link it.
fn related_row(ui: &mut egui::Ui, look: &mut Look, s: &Session, note: &Value, linked: bool) -> Option<Ask> {
    let path = note.get("path").and_then(Value::as_str)?;
    let (folder, name) = split_name(path);
    let resp = row(ui, look, BACKLINKS, &["note"], 0.0, &name, &folder, None);
    let mut ask = open_ask(ui, &resp, path.to_string(), "related");
    let words: Vec<&str> =
        note.get("words").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let can_write = s.tab.graph_view.is_none() && s.appearance.mode != pyrite_engine::render::Mode::Reading;
    let faint = look.style(&[BACKLINKS, Node::with("span", &["hint"])]);
    let action = look.style(&[BACKLINKS, Node::with("item", &["action"])]);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
            if !linked && can_write {
                let text = egui::RichText::new(tr("Link")).color(color(action.color)).font(look.font(&action));
                let link = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    ask = Some(Ask::Run("link.insertWikilink", json!({"target": link_name(s, path)})));
                }
            }
            ui.with_layout(crate::mirror::row(egui::Align::Center), |ui| {
                let text = egui::RichText::new(words.join(" · ")).color(color(faint.color)).font(look.font(&faint));
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
    ask
}

/// How a link names the note at `path`: by its name when that leads there, else by its path.
fn link_name(s: &Session, path: &str) -> String {
    let whole = path.strip_suffix(".md").unwrap_or(path);
    let name = whole.rsplit('/').next().unwrap_or(whole);
    let there = VaultPath::new(path).ok();
    if s.graph.resolve(name) == there.as_ref() { name.to_string() } else { whole.to_string() }
}
