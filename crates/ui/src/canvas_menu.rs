//! The board's context menu: the colour of the selected cards or of an arrow, and an arrow's
//! label, ends and direction. Each choice is a command, as everywhere on the board.

use egui::{Color32, Sense, Stroke, vec2};
use pyrite_engine::style::Node;
use pyrite_i18n::{fill, tr};
use serde_json::json;

use crate::canvas::{CANVAS, CanvasAsk, CanvasPane, Selected};
use crate::look::{Look, tint};

/// A colour's dot, in points.
const SWATCH: f32 = 18.0;
/// The preset colours of a canvas file.
const PRESETS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];

/// A dot for a colour; `None`: the hollow one, no colour.
fn swatch(ui: &mut egui::Ui, fill_with: Option<Color32>, ring: Color32, name: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
    let radius = SWATCH / 2.0 - 2.0;
    match fill_with {
        Some(c) => {
            ui.painter().circle_filled(rect.center(), radius, c);
        }
        None => {
            ui.painter().circle_stroke(rect.center(), radius, Stroke::new(1.0, ring));
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    resp.on_hover_text(name).clicked()
}

/// The row of colours: none, the six presets, a colour of one's own.
fn colours(ui: &mut egui::Ui, look: &mut Look, ids: &[String]) -> Option<CanvasAsk> {
    let mut chosen: Option<String> = None;
    let text = ui.visuals().text_color();
    ui.horizontal(|ui| {
        if swatch(ui, None, text, tr("No colour")) {
            chosen = Some(String::new());
        }
        for (k, preset) in PRESETS.iter().enumerate() {
            let class = format!("color-{preset}");
            let st = look.style(&[CANVAS, Node::with("card", &[class.as_str()])]);
            let name = fill(tr("Colour {n}"), &[("n", &(k + 1))]);
            if swatch(ui, Some(tint(st.border_color.top, &st)), text, &name) {
                chosen = Some((*preset).to_string());
            }
        }
        let mut rgb = [128, 128, 128];
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            let [r, g, b] = rgb;
            chosen = Some(format!("#{r:02x}{g:02x}{b:02x}"));
        }
    });
    chosen.map(|color| CanvasAsk::Run("canvas.setColor", json!({"ids": ids, "color": color})))
}

impl CanvasPane {
    /// The menu of what was right-clicked, kept selected.
    pub(crate) fn menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        board: &pyrite_engine::canvas::Canvas,
    ) -> Option<CanvasAsk> {
        let ask = match self.selected.clone()? {
            Selected::Card(_) => {
                let ids = self.selected_cards();
                let remove = crate::menu::item(ui, look, "minus-circle", tr("Remove Cards"), "", &["danger"], true);
                let removed = remove.clicked().then(|| CanvasAsk::Run("canvas.removeCards", json!({"ids": ids})));
                colours(ui, look, &ids).or(removed)
            }
            Selected::Arrow(id) => {
                let edge = board.edges.iter().find(|e| e.id == id)?.clone();
                self.arrow_menu(ui, look, &edge)
            }
        };
        if ask.is_some() {
            ui.close();
        }
        ask
    }

    fn arrow_menu(&mut self, ui: &mut egui::Ui, look: &mut Look, e: &pyrite_engine::canvas::Edge) -> Option<CanvasAsk> {
        let id = e.id.as_str();
        let run = |params| Some(CanvasAsk::Run("canvas.editArrow", params));
        let mut ask = None;
        let field = ui.add(egui::TextEdit::singleline(&mut self.arrow_label).hint_text(tr("Label")));
        if field.lost_focus() && self.arrow_label != e.label.clone().unwrap_or_default() {
            ask = run(json!({"id": id, "label": self.arrow_label}));
        }
        let head = |end: &Option<String>, by_default: bool| end.as_deref().map_or(by_default, |v| v == "arrow");
        let (start, end) = (head(&e.from_end, false), head(&e.to_end, true));
        let flip = |on: bool| if on { "none" } else { "arrow" };
        let toggle = |ui: &mut egui::Ui, look: &mut Look, on: bool, name: &str| {
            crate::menu::item(ui, look, if on { "check" } else { "" }, name, "", &[], true).clicked()
        };
        if toggle(ui, look, start, tr("Arrow at start")) {
            ask = run(json!({"id": id, "fromEnd": flip(start)}));
        }
        if toggle(ui, look, end, tr("Arrow at end")) {
            ask = run(json!({"id": id, "toEnd": flip(end)}));
        }
        if crate::menu::item(ui, look, "refresh", tr("Reverse arrow"), "", &[], true).clicked() {
            ask = run(json!({"id": id, "reverse": true}));
        }
        let ids = [e.id.clone()];
        let colour = colours(ui, look, &ids);
        if crate::menu::item(ui, look, "minus-circle", tr("Remove Arrow"), "", &["danger"], true).clicked() {
            ask = Some(CanvasAsk::Run("canvas.disconnect", json!({"id": id})));
        }
        ask.or(colour)
    }
}
