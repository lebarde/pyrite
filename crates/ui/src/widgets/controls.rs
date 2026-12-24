//! The controls a module's fields are set with, in a panel: the window's own switch, and egui's. What
//! is being typed or dragged stays here until it is done: the command runs once, not at each letter.

use egui::{Id, Rect, UiBuilder};
use pyrite_engine::extend::{Field, FieldKind};
use pyrite_engine::style::value::parse_color;
use serde_json::{Value, json};

use crate::look::Look;

/// What is kept of a control while it is held or typed in, under its id.
fn held<T: Clone + Send + Sync + 'static>(ui: &egui::Ui, id: Id) -> Option<T> {
    ui.data(|d| d.get_temp::<T>(id))
}

/// Keep `value` while it isn't `done`; done, answer it.
fn keep<T: Clone + Send + Sync + 'static>(ui: &egui::Ui, id: Id, value: T, changed: bool, done: bool) -> Option<T> {
    if changed && !done {
        ui.data_mut(|d| d.insert_temp(id, value));
        return None;
    }
    let was = held::<T>(ui, id).is_some();
    if done && (was || changed) {
        ui.data_mut(|d| d.remove::<T>(id));
        return Some(value);
    }
    None
}

/// The control of `field` in `rect`; its new value once it is set.
pub(super) fn show(ui: &mut egui::Ui, look: &mut Look, field: &Field, rect: Rect) -> Option<Value> {
    // Known by what it sets, not by its place: a setting that comes or goes moves the others.
    let id = ui.id().with(("field", &field.action.command, field.action.params.to_string(), &field.label));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
    let ui = &mut child;
    ui.set_clip_rect(ui.clip_rect().intersect(rect.expand(3.0)));
    match &field.kind {
        FieldKind::Toggle => {
            let mut on = field.value.as_bool().unwrap_or(false);
            let toggled = ui.with_layout(crate::mirror::toward_end(egui::Align::Min), |ui| {
                crate::switch::switch(ui, look, &mut on, &field.label).changed()
            });
            toggled.inner.then(|| json!(on))
        }
        FieldKind::Text => {
            let mut text = held(ui, id).unwrap_or_else(|| field.value.as_str().unwrap_or("").to_string());
            let edit = egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY);
            let resp = ui.add(crate::mirror::field(edit));
            keep(ui, id, text, resp.changed(), resp.lost_focus()).map(|t| json!(t))
        }
        FieldKind::Number { min, max, step, slider } => {
            let mut n = held(ui, id).unwrap_or_else(|| field.value.as_f64().unwrap_or(*min));
            // By whole steps, it reads as a whole number.
            let decimals = if step.fract() == 0.0 && min.fract() == 0.0 { 0 } else { 3 };
            let resp = if *slider {
                ui.spacing_mut().slider_width = (rect.width() - 56.0).max(40.0);
                ui.add(egui::Slider::new(&mut n, *min..=*max).step_by(*step).max_decimals(decimals))
            } else {
                ui.add(egui::DragValue::new(&mut n).range(*min..=*max).speed(*step).max_decimals(decimals))
            };
            let done =
                resp.drag_stopped() || resp.lost_focus() || (resp.changed() && !resp.dragged() && !resp.has_focus());
            // A whole number stays one: what is kept, and shown, is what a person would write.
            keep(ui, id, n, resp.changed(), done).map(|n| if n.fract() == 0.0 { json!(n as i64) } else { json!(n) })
        }
        FieldKind::Choice(of) => {
            let value = field.value.as_str().unwrap_or("");
            let shown = of.iter().find(|c| c.value == value).map_or(value, |c| c.label.as_str());
            let mut chosen = None;
            let list = egui::ComboBox::from_id_salt(id).width(rect.width() - 8.0).selected_text(shown);
            list.show_ui(ui, |ui| {
                for c in of {
                    if ui.selectable_label(c.value == value, &c.label).clicked() {
                        chosen = Some(json!(c.value));
                    }
                }
            });
            chosen
        }
        FieldKind::Color => {
            let of = |t: &str| parse_color(t).map(|c| [c.r, c.g, c.b]);
            let mut rgb = held(ui, id).or_else(|| of(field.value.as_str()?)).unwrap_or([128, 128, 128]);
            let resp = ui.color_edit_button_srgb(&mut rgb);
            // Once the pointer lets go of the picker.
            let done = !ui.input(|i| i.pointer.any_down());
            keep(ui, id, rgb, resp.changed(), done).map(|[r, g, b]| json!(format!("#{r:02x}{g:02x}{b:02x}")))
        }
    }
}
