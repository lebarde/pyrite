//! Rows of a name and what goes with it, the names in a column: a form's fields, a list of
//! commands and their keys. egui's `Grid` only goes from the left: in a right-to-left window its
//! columns were in the wrong order, and a column laid out in it had no width.

use egui::{Align, TextStyle, Ui, vec2};

/// The room between a name and what goes with it.
const GAP: f32 = 12.0;

/// Rows whose names take the same room.
#[derive(Clone, Copy)]
pub(crate) struct Pairs {
    names: f32,
}

impl Pairs {
    /// Room for the widest of `names`, as `ui` writes them, `most` at most.
    pub(crate) fn of<'a>(ui: &Ui, names: impl IntoIterator<Item = &'a str>, most: f32) -> Pairs {
        let font = TextStyle::Body.resolve(ui.style());
        let width = |name: &str| ui.painter().layout_no_wrap(name.to_string(), font.clone(), egui::Color32::WHITE);
        Pairs { names: names.into_iter().map(|n| width(n).size().x.ceil()).fold(0.0, f32::max).min(most) }
    }

    /// The room left in `ui` for what goes with a name.
    pub(crate) fn left(&self, ui: &Ui) -> f32 {
        (ui.available_width() - self.names - GAP).max(0.0)
    }

    /// One row: `name` in the names' column, then `with`, the way the window goes.
    pub(crate) fn row<R>(&self, ui: &mut Ui, name: impl FnOnce(&mut Ui), with: impl FnOnce(&mut Ui) -> R) -> R {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let size = vec2(self.names, ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(size, crate::mirror::row(Align::Center).with_main_wrap(true), |ui| {
                ui.set_width(self.names);
                name(ui);
            });
            with(ui)
        })
        .inner
    }
}
