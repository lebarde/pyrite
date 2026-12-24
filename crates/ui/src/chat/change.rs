//! A change to a note in a box: what it does, the lines it removes and writes, then the buttons that
//! answer it. For a change the assistant asks to make, and for one a dream proposed. The theme
//! styles it (`.chat-question`, `.chat-removed`, `.chat-added`).

use pyrite_engine::style::Node;
use pyrite_harness::Call;

use super::written;
use crate::look::{Look, color};
use crate::shell::BACKLINKS;

/// Between the box's title, its sentences, its lines and its buttons.
const GAP: f32 = 6.0;

/// A button of a box's, tall enough for a finger on a touch screen.
pub(super) fn button(ui: &mut egui::Ui, look: &Look, label: &str, enabled: bool) -> egui::Response {
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let height = look.target(crate::models::ROW);
    ui.add_enabled(enabled, egui::Button::new(label).stroke(stroke).min_size(egui::vec2(0.0, height)))
}

/// What the box says.
pub(super) struct Card<'a> {
    pub title: String,
    /// Sentences under the title.
    pub details: &'a [String],
    pub call: &'a Call,
    /// The height of the lines removed and written, at most: more scroll, for the person says yes
    /// to all of them.
    pub height: f32,
}

impl Card<'_> {
    /// Show it, with `answers` at its foot; the title, which a click may open.
    pub fn show(
        self,
        ui: &mut egui::Ui,
        look: &mut Look,
        answers: impl FnOnce(&mut egui::Ui, &mut Look),
    ) -> egui::Response {
        let boxed = look.style(&[BACKLINKS, Node::with("div", &["chat-question"])]);
        let mut line_of = |class: &'static str| {
            let style = look.style(&[BACKLINKS, Node::with("div", &["chat-question"]), Node::with("span", &[class])]);
            (look.font(&style), color(style.color))
        };
        let (removed, added) = (line_of("chat-removed"), line_of("chat-added"));
        let (font, ink) = (look.font(&boxed), color(boxed.color));
        let shown = crate::look::frame(&boxed).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP;
            let title = egui::RichText::new(self.title).color(ink).font(font.clone()).strong();
            let title = ui.add(egui::Label::new(title).sense(egui::Sense::click()));
            for detail in self.details {
                ui.label(egui::RichText::new(detail).color(ink).font(font.clone()));
            }
            let scroll = egui::ScrollArea::vertical().id_salt(("chat-lines", &self.call.id));
            scroll.max_height(self.height).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for line in written::diff_lines(self.call).iter().filter(|l| !l.starts_with("```")) {
                    let (font, tint) = if line.starts_with('-') { removed.clone() } else { added.clone() };
                    ui.label(egui::RichText::new(line.replace("`\u{200b}``", "```")).font(font).color(tint));
                }
            });
            answers(ui, look);
            title
        });
        crate::look::paint_borders(ui.painter(), shown.response.rect, &boxed);
        shown.inner
    }
}
