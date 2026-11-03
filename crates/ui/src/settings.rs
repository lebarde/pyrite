//! The settings window, drawn from `workspace.openSettings`'s description: sections on the
//! left, their settings on the right. Each control runs the setting's own command, so the
//! window can show nothing an agent can't do.

use egui::{Align2, Key, Modifiers};
use pyrite_engine::style::value::parse_color;
use pyrite_i18n::{tr, trc};
use serde_json::{Value, json};

use crate::App;

/// The settings window's state while it is open.
#[derive(Default)]
pub struct Dialog {
    pub section: usize,
    /// A number being dragged: its setting and value (the command runs when the drag ends).
    dragging: Option<(String, f64)>,
    /// A text being typed: its setting and text (the command runs on Enter or when the field
    /// loses focus).
    editing: Option<(String, String)>,
}

/// A field of a description (null when it is missing).
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `#rrggbb` as bytes.
fn rgb(hex: &str) -> Option<[u8; 3]> {
    parse_color(hex).map(|c| [c.r, c.g, c.b])
}

impl App {
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.settings.take() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let desc = pyrite_engine::cmd::settings::describe(&self.session);
        let sections = at(&desc, "sections").as_array().cloned().unwrap_or_default();
        dialog.section = dialog.section.min(sections.len().saturating_sub(1));
        // The theme's own accent, shown when no accent is set.
        let accent = self.look.style(&[]).var("--accent").and_then(|c| rgb(&c)).unwrap_or([128, 128, 128]);
        let mut runs: Vec<(String, Value)> = Vec::new();
        egui::Window::new(tr("Settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(620.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(130.0);
                        for (i, sec) in sections.iter().enumerate() {
                            let label = tr(at(sec, "label").as_str().unwrap_or(""));
                            if ui.selectable_label(i == dialog.section, label).clicked() {
                                dialog.section = i;
                                dialog.dragging = None;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(440.0);
                        let settings = sections.get(dialog.section).and_then(|s| at(s, "settings").as_array());
                        for set in settings.into_iter().flatten() {
                            setting(ui, set, accent, &mut dialog, &mut runs);
                            ui.separator();
                        }
                    });
                });
            });
        for (id, params) in runs {
            self.run(&id, params);
        }
        if open {
            self.settings = Some(dialog);
        }
    }
}

/// One setting: its name and description, then its control.
fn setting(ui: &mut egui::Ui, set: &Value, accent: [u8; 3], dialog: &mut Dialog, runs: &mut Vec<(String, Value)>) {
    let id = at(set, "id").as_str().unwrap_or("").to_string();
    let command = at(set, "command").as_str().unwrap_or("").to_string();
    let param = at(set, "param").as_str().unwrap_or("").to_string();
    let value = &at(set, "value");
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(250.0);
            let label = tr(at(set, "label").as_str().unwrap_or(""));
            if at(set, "kind").as_str() == Some("toggle") {
                // A switch: its name is its label (a click on either toggles it).
                let mut on = value.as_bool().unwrap_or(false);
                if ui.checkbox(&mut on, egui::RichText::new(label).strong()).changed() {
                    runs.push((command.clone(), json!({ param.clone(): on })));
                }
            } else {
                ui.strong(label);
            }
            ui.weak(tr(at(set, "doc").as_str().unwrap_or("")));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match at(set, "kind").as_str() {
            Some("choice") => {
                let options = at(set, "options").as_array().cloned().unwrap_or_default();
                let current = value.as_str().unwrap_or("");
                let shown = options
                    .iter()
                    .find(|o| at(o, "value").as_str() == Some(current))
                    .and_then(|o| at(o, "label").as_str())
                    .map(tr)
                    .unwrap_or(current)
                    .to_string();
                egui::ComboBox::from_id_salt(("setting", &id)).selected_text(shown).width(180.0).show_ui(ui, |ui| {
                    for o in &options {
                        let selected = at(o, "value").as_str() == Some(current);
                        let label = tr(at(o, "label").as_str().unwrap_or(""));
                        // An option without parameters can't be chosen again (a custom theme).
                        if ui.selectable_label(selected, label).clicked() && !selected && at(o, "params").is_object() {
                            runs.push((command.clone(), at(o, "params").clone()));
                        }
                    }
                });
            }
            Some("color") => {
                if !value.is_null() && ui.small_button(tr("Reset")).on_hover_text(tr("The theme's own")).clicked() {
                    runs.push((command.clone(), json!({})));
                }
                let mut c = value.as_str().and_then(rgb).unwrap_or(accent);
                if ui.color_edit_button_srgb(&mut c).changed() {
                    let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                    runs.push((command, json!({ param: hex })));
                }
            }
            Some("text") => {
                let mut text = match &dialog.editing {
                    Some((d, t)) if *d == id => t.clone(),
                    _ => value.as_str().unwrap_or("").to_string(),
                };
                // A placeholder may be a default value (a folder's name): only those meant as
                // words are translated.
                let hint = trc("placeholder", at(set, "placeholder").as_str().unwrap_or(""));
                let resp = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(180.0));
                if resp.lost_focus() {
                    dialog.editing = None;
                    if Some(text.as_str()) != value.as_str() {
                        runs.push((command, json!({ param: text })));
                    }
                } else if resp.has_focus() {
                    dialog.editing = Some((id, text));
                }
            }
            Some("number") => {
                let resets = at(set, "reset").as_bool() == Some(true);
                if resets
                    && !value.is_null()
                    && ui.small_button(tr("Reset")).on_hover_text(tr("The theme's own")).clicked()
                {
                    runs.push((command.clone(), json!({})));
                    dialog.dragging = None;
                }
                let unit = at(set, "unit").as_str().map(|u| format!(" {}", tr(u))).unwrap_or_default();
                let (min, max) = (at(set, "min").as_f64().unwrap_or(0.0), at(set, "max").as_f64().unwrap_or(100.0));
                let mut v = match &dialog.dragging {
                    Some((d, v)) if *d == id => *v,
                    _ => value.as_f64().unwrap_or(16.0),
                };
                let resp = ui.add(egui::Slider::new(&mut v, min..=max).step_by(1.0).suffix(unit));
                if resp.dragged() {
                    dialog.dragging = Some((id, v));
                } else if resp.changed() || resp.drag_stopped() {
                    dialog.dragging = None;
                    runs.push((command, json!({ param: v })));
                }
            }
            _ => {}
        });
    });
}
