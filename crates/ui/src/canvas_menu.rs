//! The board's context menus. On cards: duplicate, line up and set out, a card's file and part
//! of a note, a group's background, colours, remove. On an arrow: its label, ends, direction,
//! the cards at its ends. On the board: a group to jump to, snapping, read-only, the picture.
//! Each choice is a command, as everywhere on the board.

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

/// How cards line up: the parameter and the row's name.
const ALIGN: [(&str, &str, &str); 6] = [
    ("left", "line-start", "Left edges"),
    ("right", "line-end", "Right edges"),
    ("top", "arrow-up", "Top edges"),
    ("bottom", "arrow-down", "Bottom edges"),
    ("centerX", "chevrons-right", "Horizontal centres"),
    ("centerY", "chevrons-down", "Vertical centres"),
];

/// How cards are set out: the parameter, the row's name, and how many cards it needs.
const ARRANGE: [(&str, &str, &str, usize); 5] = [
    ("spreadX", "chevrons-right", "Space evenly across", 3),
    ("spreadY", "chevrons-down", "Space evenly down", 3),
    ("row", "arrow-right", "In a row", 2),
    ("column", "arrow-down", "In a column", 2),
    ("grid", "table", "In a grid", 2),
];

/// How a group's picture fills it.
const FILLS: [(&str, &str); 3] = [("cover", "Cover the group"), ("ratio", "Whole picture"), ("repeat", "Tiled")];

impl CanvasPane {
    /// The menu of what was right-clicked, kept selected; the board's own when nothing is.
    pub(crate) fn menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &pyrite_engine::Session,
        board: &pyrite_engine::canvas::Canvas,
    ) -> Option<CanvasAsk> {
        let read_only = s.tab.canvas.as_ref().is_some_and(|c| c.read_only);
        let ask = match self.selected.clone() {
            Some(Selected::Card(_)) => {
                let ids = self.selected_cards();
                let mut ask = self.cards_menu(ui, look, board, &ids, read_only);
                if !read_only {
                    ask = colours(ui, look, &ids).or(ask);
                }
                let remove =
                    crate::menu::item(ui, look, "minus-circle", tr("Remove Cards"), "", &["danger"], !read_only);
                if remove.clicked() {
                    ask = Some(CanvasAsk::Run("canvas.removeCards", json!({"ids": ids})));
                }
                ask
            }
            Some(Selected::Arrow(id)) => {
                let edge = board.edges.iter().find(|e| e.id == id)?.clone();
                self.arrow_menu(ui, look, &edge, read_only)
            }
            None => board_menu(ui, look, s, self.view_center()),
        };
        if ask.is_some() {
            ui.close();
        }
        ask
    }

    /// What acts on the selected cards `ids` (a card alone: its file, its part, its picture).
    fn cards_menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        board: &pyrite_engine::canvas::Canvas,
        ids: &[String],
        read_only: bool,
    ) -> Option<CanvasAsk> {
        let mut ask = None;
        let run = |id: &'static str, params| Some(CanvasAsk::Run(id, params));
        let key = |k: &str| crate::bars::key_label(k);
        if crate::menu::item(ui, look, "copy", tr("Duplicate Cards"), &key("Mod+D"), &[], !read_only).clicked() {
            ask = run("canvas.duplicate", json!({"ids": ids}));
        }
        if crate::menu::item(ui, look, "zoom-in", tr("Zoom to Selection"), &key("Shift+2"), &[], true).clicked() {
            ask = run("canvas.zoomToSelection", json!({"ids": ids}));
        }
        if ids.len() >= 2 && !read_only {
            let lined = crate::menu::submenu(ui, look, "line-start", tr("Align Cards"), |ui, look| {
                ALIGN.iter().find_map(|(to, icon, name)| {
                    crate::menu::item(ui, look, icon, tr(name), "", &[], true).clicked().then_some(*to)
                })
            });
            if let Some(to) = lined.flatten() {
                ask = run("canvas.align", json!({"ids": ids, "to": to}));
            }
            let set = crate::menu::submenu(ui, look, "table", tr("Arrange Cards"), |ui, look| {
                ARRANGE.iter().find_map(|(how, icon, name, least)| {
                    let can = ids.len() >= *least;
                    crate::menu::item(ui, look, icon, tr(name), "", &[], can).clicked().then_some(*how)
                })
            });
            if let Some(how) = set.flatten() {
                ask = run("canvas.arrange", json!({"ids": ids, "how": how}));
            }
        }
        let [only] = ids else { return ask };
        let Some(card) = board.card(only) else { return ask };
        let choose = |id: &'static str, params| Some(CanvasAsk::Choose(id, params));
        match card.kind.as_str() {
            "text" if !read_only => {
                if crate::menu::item(ui, look, "file-text", tr("Convert to File"), "", &[], true).clicked() {
                    ask = run("canvas.convertToFile", json!({"id": only}));
                }
            }
            "file" if !read_only => {
                if crate::menu::item(ui, look, "refresh", tr("Swap File"), "…", &[], true).clicked() {
                    ask = choose("canvas.swapFile", json!({"id": only}));
                }
                let note = card.file.as_deref().is_some_and(|f| f.to_ascii_lowercase().ends_with(".md"));
                if note && crate::menu::item(ui, look, "heading", tr("Show Part of Note"), "…", &[], true).clicked() {
                    ask = choose("canvas.narrowCard", json!({"id": only}));
                }
                if card.subpath.is_some()
                    && crate::menu::item(ui, look, "file-text", tr("Show Whole Note"), "", &[], true).clicked()
                {
                    ask = run("canvas.narrowCard", json!({"id": only, "subpath": ""}));
                }
            }
            "group" if !read_only => {
                if crate::menu::item(ui, look, "image", tr("Set Group Background"), "…", &[], true).clicked() {
                    ask = choose("canvas.setGroupBackground", json!({"id": only}));
                }
                if let Some(bg) = card.background.clone() {
                    let now = card.background_style.clone().unwrap_or_else(|| "cover".into());
                    let fill = crate::menu::submenu(ui, look, "fit", tr("Background Fill"), |ui, look| {
                        FILLS.iter().find_map(|(how, name)| {
                            let icon = if *how == now { "check" } else { "" };
                            crate::menu::item(ui, look, icon, tr(name), "", &[], true).clicked().then_some(*how)
                        })
                    });
                    if let Some(how) = fill.flatten() {
                        ask = run("canvas.setGroupBackground", json!({"id": only, "file": bg, "fill": how}));
                    }
                    if crate::menu::item(ui, look, "x", tr("Remove Background"), "", &[], true).clicked() {
                        ask = run("canvas.setGroupBackground", json!({"id": only, "file": ""}));
                    }
                }
            }
            _ => {}
        }
        if board.edges.iter().any(|e| e.from_node == *only)
            && crate::menu::item(ui, look, "arrow-right", tr("Follow Arrow"), "", &[], true).clicked()
        {
            ask = run("canvas.followArrow", json!({"id": only}));
        }
        ask
    }

    fn arrow_menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        e: &pyrite_engine::canvas::Edge,
        read_only: bool,
    ) -> Option<CanvasAsk> {
        let id = e.id.as_str();
        let run = |params| Some(CanvasAsk::Run("canvas.editArrow", params));
        let mut ask = None;
        let follow = |toward: &str| Some(CanvasAsk::Run("canvas.followArrow", json!({"id": id, "toward": toward})));
        if crate::menu::item(ui, look, "arrow-right", tr("Go to Target"), "", &[], true).clicked() {
            ask = follow("to");
        }
        if crate::menu::item(ui, look, "arrow-left", tr("Go to Source"), "", &[], true).clicked() {
            ask = follow("from");
        }
        if read_only {
            return ask;
        }
        let field =
            ui.add(crate::mirror::field(egui::TextEdit::singleline(&mut self.arrow_label)).hint_text(tr("Label")));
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

/// The board's own menu (nothing selected): a group to jump to, the whole board in view,
/// snapping, read-only, the picture.
/// The board's menu (a right click on it, or a long touch): what to add, then the board's
/// options. `(cx, cy)`: the middle of the view, where what is added goes.
fn board_menu(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &pyrite_engine::Session,
    (cx, cy): (i64, i64),
) -> Option<CanvasAsk> {
    let mut ask = None;
    // What to add, first, as Obsidian's menu on a phone has it (where the board has no button
    // bar of its own, it is the way to add).
    let editable = s.tab.canvas.as_ref().is_some_and(|c| !c.read_only);
    if crate::menu::item(ui, look, "card-plus", tr("Add card"), "", &[], editable).clicked() {
        ask = Some(CanvasAsk::AddAndEdit(cx - 125, cy - 30));
    }
    if crate::menu::item(ui, look, "file-text", tr("Add note"), "", &[], editable).clicked() {
        ask = Some(CanvasAsk::PickNote(cx - 200, cy - 200));
    }
    if crate::menu::item(ui, look, "image", tr("Add media from vault"), "", &[], editable).clicked() {
        ask = Some(CanvasAsk::PickMedia(cx - 200, cy - 150));
    }
    if crate::menu::item(ui, look, "stack", tr("Create group"), "", &[], editable).clicked() {
        ask =
            Some(CanvasAsk::Run("canvas.addGroup", json!({"x": cx - 250, "y": cy - 200, "width": 500, "height": 400})));
    }
    ui.separator();
    let has_groups = s.tab.canvas.as_ref().is_some_and(|c| c.canvas.nodes.iter().any(|n| n.kind == "group"));
    if crate::menu::item(ui, look, "stack", tr("Jump to Group"), "…", &[], has_groups).clicked() {
        ask = Some(CanvasAsk::Choose("canvas.jumpToGroup", json!({})));
    }
    let fit_key = crate::bars::key_label("Shift+1");
    if crate::menu::item(ui, look, "fit", tr("Zoom to fit"), &fit_key, &[], true).clicked() {
        ask = Some(CanvasAsk::Run("canvas.zoomToSelection", json!({})));
    }
    let check = |on: bool| if on { "check" } else { "" };
    let (grid, objects) = (s.options.canvas_snap_grid, s.options.canvas_snap_objects);
    if crate::menu::item(ui, look, check(grid), tr("Snap to Grid"), "", &[], true).clicked() {
        ask = Some(CanvasAsk::Run("canvas.setSnap", json!({"grid": !grid})));
    }
    if crate::menu::item(ui, look, check(objects), tr("Snap to Cards"), "", &[], true).clicked() {
        ask = Some(CanvasAsk::Run("canvas.setSnap", json!({"objects": !objects})));
    }
    let read_only = s.tab.canvas.as_ref().is_some_and(|c| c.read_only);
    if crate::menu::item(ui, look, check(read_only), tr("Read-only"), "", &[], true).clicked() {
        ask = Some(CanvasAsk::Run("canvas.setReadOnly", json!({})));
    }
    if crate::menu::command(ui, look, s, "canvas.addBase", Some("Add Base…")) {
        ask = Some(CanvasAsk::Choose("canvas.addBase", json!({})));
    }
    if crate::menu::command(ui, look, s, "canvas.exportPng", None) {
        ask = Some(CanvasAsk::Run("canvas.exportPng", json!({})));
    }
    ask
}
