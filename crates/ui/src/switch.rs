//! An on/off switch, drawn from the theme's `switch` node: a track (its background, its
//! radius) and a knob (its colour). `.is-enabled` when on. Settings and the graph's filters
//! use it, so an option that is off still shows something to click.

use egui::{Sense, vec2};
use pyrite_engine::style::transition::Animated;
use pyrite_engine::style::{Node, State};

use crate::look::{Look, color};

/// The track's width, in heights.
const ASPECT: f32 = 1.8;

/// The switch alone, at the cursor; `label` names it for the accessibility tree. A click
/// flips `on` (the response is `changed`).
pub fn switch(ui: &mut egui::Ui, look: &mut Look, on: &mut bool, label: &str) -> egui::Response {
    let base = look.style(&[node(*on, 0)]);
    let h = (base.font_size * 1.25).round().max(12.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(h * ASPECT, h), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    // Known by its name too: other settings may take its place.
    let id = resp.id.with(label);
    let st = look.style_of(id, &[node(*on, if resp.hovered() { State::HOVER } else { 0 })]);
    let r = st.border_radius.clamp(0.0, h / 2.0);
    ui.painter().rect_filled(rect, r, color(st.background));
    // The knob: inside the padding, at the end its state says.
    let pad = st.padding.left.clamp(0.0, h / 4.0);
    let k = h / 2.0 - pad;
    let slid = look.moved(id, Animated::Translate, f32::from(*on), &st).value;
    let x = egui::lerp(rect.left() + pad + k..=rect.right() - pad - k, slid);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), k, color(st.color));
    let on = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, label));
    resp
}

fn node(on: bool, state: u8) -> Node<'static> {
    Node::with("switch", if on { &["is-enabled"] } else { &[] }).state(state)
}
