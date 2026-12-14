//! Export to PDF's dialog, as Obsidian asks before it exports: the note's name as title, the
//! page's size, on its side or not, the margins, the page numbers. Run from the window without
//! options (the palette, a menu), `file.exportPdf` asks here ([`Shows::Asks`]); agents and the
//! command line give the options themselves. The choices are kept for the next export.
//!
//! [`Shows::Asks`]: pyrite_engine::shows::Shows::Asks

use egui::{Align2, Key, Modifiers};
use pyrite_i18n::{tr, trc};
use serde_json::json;

use crate::App;

/// The dialog's width, in points.
const WIDTH: f32 = 340.0;

/// What the dialog exports with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Choices {
    title: bool,
    letter: bool,
    landscape: bool,
    /// `file.exportPdf`'s `margins`: "default", "small" or "none".
    margins: &'static str,
    page_numbers: bool,
}

impl Default for Choices {
    /// `file.exportPdf`'s defaults.
    fn default() -> Self {
        Choices { title: true, letter: false, landscape: false, margins: "default", page_numbers: false }
    }
}

impl Choices {
    /// The command's parameters.
    fn params(self) -> serde_json::Value {
        json!({
            "title": self.title,
            "pageSize": if self.letter { "letter" } else { "a4" },
            "landscape": self.landscape,
            "margins": self.margins,
            "pageNumbers": self.page_numbers,
        })
    }
}

/// The margins' choices: the parameter's value, and its name in the dialog.
fn margins() -> [(&'static str, &'static str); 3] {
    [("default", trc("margin", "Default")), ("small", trc("margin", "Small")), ("none", trc("margin", "None"))]
}

impl App {
    /// Ask for the export's options, last time's chosen.
    pub(crate) fn ask_export_pdf(&mut self) {
        self.export_pdf = Some(self.export_choices);
    }

    /// Show the dialog: Export to PDF runs the command with the choices, Cancel or Escape closes.
    pub(crate) fn export_pdf_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.export_pdf.take() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut export = false;
        egui::Window::new(tr("Export to PDF"))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.set_max_width(WIDTH);
                    ui.checkbox(&mut c.title, tr("The note's name as title"));
                    egui::ComboBox::from_label(tr("Page size"))
                        .selected_text(if c.letter { trc("paper", "Letter") } else { "A4" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.letter, false, "A4");
                            ui.selectable_value(&mut c.letter, true, trc("paper", "Letter"));
                        });
                    ui.checkbox(&mut c.landscape, tr("Landscape"));
                    let shown = margins().into_iter().find(|(v, _)| *v == c.margins).map_or("", |(_, n)| n);
                    egui::ComboBox::from_label(tr("Margins")).selected_text(shown).show_ui(ui, |ui| {
                        for (value, name) in margins() {
                            ui.selectable_value(&mut c.margins, value, name);
                        }
                    });
                    ui.checkbox(&mut c.page_numbers, tr("Page numbers"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let go = ui.button(tr("Export to PDF"));
                        self.dialog_focus.default_button("export-pdf", &go);
                        export = go.clicked();
                        done |= ui.button(tr("Cancel")).clicked();
                    });
                });
            });
        if export {
            self.export_choices = c;
            self.run("file.exportPdf", c.params());
            done = true;
        }
        if done {
            self.dialog_focus.closed("export-pdf");
        } else {
            self.export_pdf = Some(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_commands() {
        assert_eq!(
            Choices::default().params(),
            json!({"title": true, "pageSize": "a4", "landscape": false, "margins": "default", "pageNumbers": false})
        );
    }
}
