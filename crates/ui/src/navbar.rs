//! A phone's navigation buttons (#35, M1), as Obsidian's: back, forward, the Quick Switcher, a
//! new tab, the tabs (their number) and the ribbon's menu (≡). A pill floating over the foot of
//! the note, or a bar at the bottom (Settings › Toolbars › Floating navigation); hidden while
//! the keyboard shows, which needs the room.

use egui::{Rect, Sense, Vec2};
use pyrite_engine::style::Node;
use serde_json::json;

use crate::App;
use crate::look;

/// The style tree's node.
const NAVBAR: &str = "navbar";
/// Between the pill and the foot of the note, in points.
const FLOAT_GAP: f32 = 12.0;

impl App {
    /// Whether the navigation shows: on a narrow window, out of Focus Mode, the keyboard
    /// hidden.
    fn navbar_shows(&self) -> bool {
        self.compact && !self.session.focus_mode() && !self.editor.keyboard_shown && !self.bars_hidden
    }

    /// The bar at the bottom, before the panes take their room (Floating navigation off).
    pub(crate) fn docked_navbar(&mut self, ui: &mut egui::Ui) {
        if !self.navbar_shows() || self.session.appearance.floating_nav {
            return;
        }
        let style = self.look.style(&[Node::with(NAVBAR, &["docked"])]);
        if style.hidden {
            return;
        }
        let r = crate::frame::panel(egui::Panel::bottom("navbar")).frame(look::frame(&style)).show(ui, |ui| {
            // The buttons spread over the width, each in the middle of its share, as a phone's.
            ui.spacing_mut().item_spacing.x = 0.0;
            let cell = ui.available_width() / NAV_BUTTONS as f32;
            ui.horizontal(|ui| self.navbar_buttons(ui, Node::with(NAVBAR, &["docked"]), cell));
        });
        look::paint_borders(&ui.ctx().layer_painter(r.response.layer_id), r.response.rect, &style);
    }

    /// The pill over the foot of the note (`room`, the note's), once the panes are drawn.
    pub(crate) fn floating_navbar(&mut self, ctx: &egui::Context, room: Option<Rect>) {
        if !self.navbar_shows() || !self.session.appearance.floating_nav {
            return;
        }
        let style = self.look.style(&[Node::with(NAVBAR, &["floating"])]);
        if style.hidden {
            return;
        }
        let room = room.unwrap_or_else(|| ctx.content_rect());
        let at = egui::pos2(room.center().x, room.bottom() - FLOAT_GAP);
        // Over the note, under what opens over it (a menu, a window, a drawer): above them, it
        // hid a menu's rows (seen on a phone, 2026-11-26).
        egui::Area::new(egui::Id::new("navbar"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(at)
            .show(ctx, |ui| {
                look::frame(&style).show(ui, |ui| {
                    let side = self.look.target(crate::bars::BUTTON);
                    ui.horizontal(|ui| self.navbar_buttons(ui, Node::with(NAVBAR, &["floating"]), side));
                });
            });
    }

    /// The buttons, in `bar`, left to right (turned in a right-to-left window), each in the
    /// middle of a `cell` that wide.
    fn navbar_buttons(&mut self, ui: &mut egui::Ui, bar: Node<'static>, cell: f32) {
        let side = self.look.target(crate::bars::BUTTON);
        let place = egui::vec2(cell.max(side), side);
        let centered = egui::Layout::top_down(egui::Align::Center);
        crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
            let rtl = crate::mirror::window();
            let ways = if rtl { ["arrow-right", "arrow-left"] } else { ["arrow-left", "arrow-right"] };
            let buttons = [
                ("nav.back", Some(ways[0])),
                ("nav.forward", Some(ways[1])),
                ("nav.quickSwitcher", None),
                ("workspace.newTab", None),
            ];
            for (id, icon) in buttons {
                let shown = ui.allocate_ui_with_layout(place, centered, |ui| self.button(ui, NAVBAR, id, icon, None));
                if let Some((resp, on)) = shown.inner
                    && resp.clicked()
                    && on
                {
                    self.run(id, json!({}));
                    self.editor.reveal = true;
                }
            }
            let width = ui.ctx().content_rect().width() - 32.0;
            let ask = ui.allocate_ui_with_layout(place, centered, |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                self.tabs_button(ui, rect, bar, width)
            });
            if let Some(ask) = ask.inner {
                self.tab_ask(ask);
            }
            ui.allocate_ui_with_layout(place, centered, |ui| self.ribbon_menu(ui));
        });
    }

    /// ≡: the ribbon's buttons as a menu (Settings › Toolbars › Ribbon), as Obsidian's on a
    /// phone, a sheet; then Settings. With a quick access item (Settings › Toolbars), a tap
    /// runs it, and shows its icon; a long press (a right click) still opens the menu.
    fn ribbon_menu(&mut self, ui: &mut egui::Ui) {
        let side = self.look.target(crate::bars::BUTTON);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        let quick = Some(self.session.appearance.ribbon_quick_access.clone()).filter(|id| {
            self.session.registry().get(id).is_some_and(|c| !pyrite_engine::plugins::turned_off(&self.session, c.id))
        });
        let label = match &quick {
            Some(id) => self.session.registry().get(id).map_or("", |c| pyrite_i18n::tr(c.label)),
            None => pyrite_i18n::tr("Ribbon"),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let state = look::button_state(&resp, true);
        let style = self.look.style_of(resp.id, &[Node::new(NAVBAR), Node::new("button").state(state)]);
        look::paint_box(ui.painter(), rect, &style);
        let icon = quick.as_deref().map_or("menu", pyrite_engine::icons::for_command);
        crate::icons::paint_styled(icon, ui.painter(), rect.shrink(side / 4.0), &style);
        let open = if resp.secondary_clicked() {
            Some(egui::SetOpenCommand::Bool(true))
        } else if resp.clicked() && quick.is_none() {
            Some(egui::SetOpenCommand::Toggle)
        } else {
            None
        };
        if let (Some(id), true) = (&quick, resp.clicked()) {
            self.run(id, json!({}));
        }
        let mut chosen = None;
        let items = pyrite_engine::plugins::ribbon(&self.session);
        crate::menu::show(egui::Popup::menu(&resp).open_memory(open), |ui| {
            crate::sheet::card(ui, |ui| {
                for id in items.iter().map(String::as_str).chain(["workspace.openSettings"]) {
                    if crate::menu::command(ui, &mut self.look, &self.session, id, None) {
                        chosen = Some(id.to_string());
                    }
                }
            });
        });
        if let Some(id) = chosen {
            self.run(&id, json!({}));
        }
    }
}

/// How many buttons the bar has: back, forward, the Quick Switcher, a new tab, the tabs, ≡.
const NAV_BUTTONS: usize = 6;
