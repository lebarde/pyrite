//! The square buttons with an icon (a panel's views, the explorer's row, the graph's and the
//! board's tools, the time-lapse's bar): one widget, drawn from the theme's `button` under the
//! node it sits in, with its label (and key) on hover and in the accessibility tree.

use egui::{Sense, vec2};
use pyrite_engine::style::{Node, State};

use crate::look::{Look, paint_box, tint};

/// A square button with an icon. [`IconButton::new`], then what differs, then
/// [`IconButton::show`].
pub struct IconButton<'a> {
    /// The node it sits in (`toolbar`, a panel): its `button` gives the look.
    context: Node<'static>,
    icon: &'a str,
    label: &'a str,
    /// The shortcut shown after the label (`Mod+O`), if any.
    key: &'a str,
    side: f32,
    /// Between the button's edge and its icon.
    inset: f32,
    /// A toggle's state: `.is-active` when on, and a toggle in the accessibility tree.
    on: Option<bool>,
    enabled: bool,
}

impl<'a> IconButton<'a> {
    /// A button `side` pixels square in `context`, showing `icon`, named `label`.
    pub fn new(context: Node<'static>, icon: &'a str, label: &'a str, side: f32) -> Self {
        IconButton { context, icon, label, key: "", side, inset: 5.0, on: None, enabled: true }
    }

    /// The shortcut named after the label on hover.
    pub fn key(self, key: &'a str) -> Self {
        IconButton { key, ..self }
    }

    /// Between the edge and the icon (5 pixels by default).
    pub fn inset(self, inset: f32) -> Self {
        IconButton { inset, ..self }
    }

    /// A toggle, on or off.
    pub fn on(self, on: Option<bool>) -> Self {
        IconButton { on, ..self }
    }

    /// Greyed (`:disabled`) and not clickable when `false`.
    pub fn enabled(self, enabled: bool) -> Self {
        IconButton { enabled, ..self }
    }

    /// Draw it; clicked only when enabled.
    pub fn show(self, ui: &mut egui::Ui, look: &mut Look) -> egui::Response {
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        // For a finger, the button grows around its icon.
        let side = look.target(self.side);
        let inset = self.inset + (side - self.side) / 2.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(side, side), sense);
        let state = if !self.enabled {
            State::DISABLED
        } else if resp.hovered() {
            State::HOVER
        } else {
            0
        };
        let classes: &[&str] = if self.on == Some(true) { &["is-active"] } else { &[] };
        let style = look.style(&[self.context, Node::with("button", classes).state(state)]);
        paint_box(ui.painter(), rect, &style);
        crate::icons::paint(self.icon, ui.painter(), rect.shrink(inset), tint(style.color, &style));
        let (label, enabled) = (self.label, self.enabled);
        resp.widget_info(|| match self.on {
            Some(on) => egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, label),
            None => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label),
        });
        let tip = if self.key.is_empty() {
            label.to_string()
        } else {
            format!("{label} ({})", crate::bars::key_label(self.key))
        };
        resp.on_hover_text(tip)
    }
}
