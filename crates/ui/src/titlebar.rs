//! The window's frame, drawn by Pyrite (the system's title bar is off on the desktop): one bar
//! at the top holds the left panel's toggle (above the ribbon), Pyrite's icon, the tabs of the
//! panes along the top, the view's button, the right panel's toggle and the window's buttons
//! (minimize, maximize or restore, close). Its empty part moves the window; a double click
//! maximizes it. Under it, the ribbon runs down the left side (`bars.rs`); the left panel ends
//! with the vault switcher, Help and Settings. Every button is a command
//! (`workspace.toggleLeftSidebar`, `window.minimize`…): an agent can do what it does. Themed by
//! `titlebar > button` (`.close`, `.is-active`).

use egui::{Align2, Rect, Sense, Vec2, pos2, vec2};
use pyrite_engine::render::Mode;
use pyrite_engine::style::Node;
use pyrite_engine::window::Request;
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::at;
use crate::look;
use crate::{App, icons, tabs};

/// The title bar's node in the style tree.
pub const TITLEBAR: Node<'static> = Node::new("titlebar");

/// Side of a title bar button (the window's buttons are wider, as on most systems).
const BUTTON: f32 = 28.0;
const WINDOW_BUTTON: f32 = 40.0;
/// Pixels along the window's edges that resize it (a frameless window has no border of its own).
const EDGE: f32 = 5.0;
/// The narrowest room a pane's tabs get in the title bar (narrower: the pane keeps its own).
pub(crate) const MIN_STRIP: f32 = 80.0;
/// The gap around the tabs in the title bar.
const GAP: f32 = 8.0;

/// What the left panel's footer asks for.
enum Footer {
    Run(&'static str, Value),
    ManageVaults,
}

impl App {
    /// The ribbon's width: a button and the `toolbar` node's padding and border. The left
    /// panel's toggle sits above it, in the title bar.
    pub(crate) fn ribbon_width(&mut self) -> f32 {
        let s = self.look.style(&[Node::new("toolbar")]);
        self.look.target(crate::bars::BUTTON)
            + s.padding.left
            + s.padding.right
            + s.border_width.left
            + s.border_width.right
    }

    /// The side of a title bar button (bigger for a finger).
    fn title_side(&self) -> f32 {
        self.look.target(BUTTON)
    }

    /// The title bar's height: the tab bar's, so the tabs fit in it.
    pub(crate) fn titlebar_height(&mut self) -> f32 {
        tabs::bar_height(&mut self.look).max(self.title_side() + 4.0)
    }

    /// The icon's side in a title bar `h` high.
    fn icon_side(h: f32) -> f32 {
        (h - 10.0).clamp(12.0, 22.0)
    }

    /// Where the tabs may go in the title bar at `full`: between the icon and the buttons at
    /// the right (the view, the right panel's toggle, the window's buttons).
    pub(crate) fn title_room(&mut self, full: Rect) -> (f32, f32) {
        let v = self.title_ground(full);
        let b = self.title_side();
        // Back and forward, but on a narrow window (they are in the navigation bar).
        let ways = if self.compact { 0.0 } else { 2.0 * (b + 2.0) };
        let lo = v.left() + self.road_left(full.height()) + ways + GAP;
        let window = if self.frameless && !crate::mirror::window() { Self::window_buttons() } else { 0.0 };
        let hi = v.right() - window - (b + 4.0) - (b + 2.0) - GAP;
        if crate::mirror::window() { (v.left() + v.right() - hi, v.left() + v.right() - lo) } else { (lo, hi) }
    }

    /// The room the window's buttons take.
    fn window_buttons() -> f32 {
        3.0 * WINDOW_BUTTON + 6.0
    }

    /// Where the bar's own buttons and tabs go: the whole bar; in a right-to-left window, the
    /// bar but the window's buttons, which stay at its right, the rest turned in it.
    fn title_ground(&self, full: Rect) -> Rect {
        if crate::mirror::window() && self.frameless {
            Rect::from_min_max(full.min, pos2(full.right() - Self::window_buttons(), full.bottom()))
        } else {
            full
        }
    }

    /// Where the back and forward buttons start, right of Pyrite's icon.
    fn road_left(&mut self, height: f32) -> f32 {
        self.ribbon_width() + 6.0 + Self::icon_side(height) + 4.0
    }

    /// The note's ⋮ on a phone: the note's menu, as a sheet (`menu::note_more`).
    fn note_menu_button(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let resp = ui.interact(rect, ui.id().with("note-menu"), Sense::click());
        self.title_taken.push(rect);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Open the menu")));
        let state = look::button_state(&resp, true);
        let style = self.look.style_of(resp.id, &[TITLEBAR, Node::new("button").state(state)]);
        look::paint_box(ui.painter(), rect, &style);
        let glyph = Rect::from_center_size(rect.center(), Vec2::splat(rect.width() / 2.0));
        icons::paint_styled("more", ui.painter(), glyph, &style);
        let (session, look) = (&self.session, &mut self.look);
        let chosen = crate::menu::show(egui::Popup::menu(&resp), |ui| crate::menu::note_more(ui, look, session));
        if let Some((id, params)) = chosen.flatten() {
            self.run(id, params);
        }
    }

    /// One of the title bar's buttons at `rect`: the command's icon (or `icon`), its label and
    /// shortcut as a tooltip. Whether it was clicked and can run.
    fn title_button(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        id: &'static str,
        icon: Option<&'static str>,
        classes: &'static [&'static str],
    ) -> bool {
        let Some(spec) = self.session.registry().get(id) else { return false };
        let (label, shortcut, why) =
            (tr(spec.label), self.session.shortcut(spec).to_string(), self.session.why_off(spec).map(tr));
        let icon = icon.unwrap_or(spec.icon);
        let resp = ui.interact(rect, ui.id().with(("title-button", id)), Sense::click());
        self.title_taken.push(rect);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, why.is_none(), label));
        let state = look::button_state(&resp, why.is_none());
        let style = self.look.style_of(resp.id, &[TITLEBAR, Node::with("button", classes).state(state)]);
        if style.hidden {
            return false;
        }
        look::paint_box(ui.painter(), rect, &style);
        let side = rect.height().min(rect.width()).min(BUTTON);
        let inset = style.padding.top.max(style.padding.left) + 2.0;
        let glyph = Rect::from_center_size(rect.center(), Vec2::splat(side)).shrink(inset.min(side / 3.0));
        icons::paint_styled(icon, ui.painter(), glyph, &style);
        let tip = match why {
            Some(reason) => format!("{label} — {reason}"),
            None if shortcut.is_empty() => label.to_string(),
            None => format!("{label} ({})", crate::bars::key_label(&shortcut)),
        };
        resp.on_hover_text(tip).clicked() && why.is_none()
    }

    /// The title bar, across the window's width.
    pub(crate) fn titlebar(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        // The bar's empty part: it moves the window, a double click maximizes it. Interacted
        // with first, so the buttons over it win.
        let ground = ui.interact(full, ui.id().with("titlebar-ground"), Sense::click_and_drag());
        if self.frameless && ground.double_clicked() {
            self.run("window.toggleMaximize", json!({}));
        }
        // What is on the ground (buttons, tabs): a press there never moves the window.
        self.title_taken.clear();
        self.title_start(ui, full);
        self.title_end(ui, full);

        // The middle: the tabs of the panes along the top, each over its pane; on a narrow
        // window, the note's title and the list of tabs.
        let (lo, hi) = self.title_room(full);
        let layout = self.main_panes();
        let mut asked = None;
        if self.compact {
            self.phone_title(ui, Rect::from_x_y_ranges(lo..=hi, full.y_range()));
        }
        for (pane_id, x0, x1) in self.top_strips.clone() {
            let (x0, x1) = (x0.max(lo), x1.min(hi));
            let Some(pane) = layout.panes().into_iter().find(|p| p.id == pane_id) else { continue };
            let rect = Rect::from_x_y_ranges(x0..=x1, full.y_range());
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("title-tabs", pane_id)), |ui| {
                let (a, used) = tabs::bar(ui, &mut self.look, &self.session, pane, &mut self.drops);
                asked = a.or(asked);
                self.title_taken.extend(used);
            });
        }
        if self.frameless && ground.drag_started() {
            self.move_window(ui.ctx());
        }
        if let Some(a) = asked {
            self.tab_ask(a);
        }
    }

    /// A button of the title bar for a command: a click runs it.
    fn title_command(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        id: &'static str,
        icon: Option<&'static str>,
        classes: &'static [&'static str],
    ) -> bool {
        let clicked = self.title_button(ui, rect, id, icon, classes);
        if clicked {
            self.run(id, json!({}));
        }
        clicked
    }

    /// Where a button centred at `x` goes: laid out left to right in the bar's ground, then
    /// turned there in a right-to-left window.
    fn title_spot(&self, full: Rect, x: f32) -> Rect {
        let button = Rect::from_center_size(pos2(x, full.center().y), Vec2::splat(self.title_side()));
        crate::mirror::turned(button, self.title_ground(full))
    }

    /// The bar's start: the left panel's toggle, above the ribbon; the icon; back and forward
    /// through what the tab has shown.
    fn title_start(&mut self, ui: &mut egui::Ui, full: Rect) {
        let ground = self.title_ground(full);
        let ribbon = self.ribbon_width();
        let active = |on: bool| if on { &["is-active"][..] } else { &[] };
        let toggle = self.title_spot(full, ground.left() + ribbon / 2.0);
        let open = self.session.workspace.left_sidebar;
        self.title_command(ui, toggle, "workspace.toggleLeftSidebar", None, active(open));
        if let Some(tex) = self.icon_texture(ui.ctx()) {
            let side = Self::icon_side(full.height());
            let at = pos2(ground.left() + ribbon + 6.0 + side / 2.0, full.center().y);
            let icon = crate::mirror::turned(Rect::from_center_size(at, Vec2::splat(side)), ground);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(tex.id(), icon, whole, egui::Color32::WHITE);
        }
        // On a narrow window they are in the navigation bar (`navbar`), as on a phone.
        if self.compact {
            return;
        }
        // (From the right, pointing right, in a right-to-left window.)
        let (back, forward) =
            if crate::mirror::window() { ("arrow-right", "arrow-left") } else { ("arrow-left", "arrow-right") };
        let side = self.title_side();
        let mut x = ground.left() + self.road_left(full.height()) + side / 2.0;
        for (id, icon) in [("nav.back", back), ("nav.forward", forward)] {
            let r = self.title_spot(full, x);
            if self.title_command(ui, r, id, Some(icon), &[]) {
                self.editor.reveal = true;
            }
            x += side + 2.0;
        }
    }

    /// The bar's end, from the edge: the window's buttons, the note's menu on a phone, the
    /// right panel's toggle, the view.
    fn title_end(&mut self, ui: &mut egui::Ui, full: Rect) {
        let mut x = full.right();
        if self.frameless {
            x = self.draw_window_buttons(ui, full);
        }
        // Turned, the rest goes from the left of the window's buttons.
        if crate::mirror::window() {
            x = self.title_ground(full).right();
        }
        let side = self.title_side();
        // On a phone, the note's menu is at the very end, as Obsidian's (⋮).
        if self.compact {
            x -= side + 4.0;
            let r = self.title_spot(full, x + side / 2.0);
            self.note_menu_button(ui, r);
        }
        x -= side + 4.0;
        let r = self.title_spot(full, x + side / 2.0);
        let classes: &[&str] = if self.session.workspace.right_sidebar { &["is-active"] } else { &[] };
        self.title_command(ui, r, "workspace.toggleRightSidebar", None, classes);
        // The note's view: the book reads it, the pencil edits it again.
        x -= side + 2.0;
        let r = self.title_spot(full, x + side / 2.0);
        let icon = if self.session.appearance.mode == Mode::Reading { "edit" } else { "read" };
        self.title_command(ui, r, "workspace.togglePreviewMode", Some(icon), &[]);
    }

    /// The buttons that close, maximize and minimize a window without the system's frame, from
    /// the right edge; where what goes before them ends.
    fn draw_window_buttons(&mut self, ui: &mut egui::Ui, full: Rect) -> f32 {
        let maximized = ui.ctx().input(|i| i.viewport().maximized == Some(true));
        let maximize = if maximized { "window-restore" } else { "window-maximize" };
        let mut x = full.right();
        for (id, icon, classes) in [
            ("window.close", None, &["close"][..]),
            ("window.toggleMaximize", Some(maximize), &[]),
            ("window.minimize", None, &[]),
        ] {
            x -= WINDOW_BUTTON;
            let r = Rect::from_min_size(pos2(x, full.top()), vec2(WINDOW_BUTTON, full.height()));
            self.title_command(ui, r, id, icon, classes);
        }
        x - 6.0
    }

    /// A narrow window's title, in `room` of the title bar, as Obsidian's on a phone: the
    /// active tab's (its tabs are listed from the navigation bar, [`Self::tabs_button`]).
    fn phone_title(&mut self, ui: &mut egui::Ui, room: Rect) {
        let open = crate::tabs::shown_tabs(&self.session);
        let tab_style = self.look.style(&[tabs::TABBAR, Node::with("tab", &["is-active"])]);
        let title = open.iter().find(|t| t.active).map(|t| t.title.clone()).unwrap_or_default();
        if room.width() > 0.0 {
            let text = egui::RichText::new(title).font(self.look.font(&tab_style)).color(look::color(tab_style.color));
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| ui.add(egui::Label::new(text).truncate().selectable(false)),
            );
        }
    }

    /// A button at `button` in `bar` with the number of tabs (`workspace.tabs`'s label), as
    /// Obsidian's on a phone, which lists them: a touch goes to one, its cross closes it, New
    /// Tab opens one. The list is at least `width` wide.
    pub(crate) fn tabs_button(
        &mut self,
        ui: &mut egui::Ui,
        button: Rect,
        bar: Node<'static>,
        width: f32,
    ) -> Option<tabs::TabAsk> {
        let open = crate::tabs::shown_tabs(&self.session);
        let label = self.session.registry().get("workspace.tabs").map(|c| tr(c.label)).unwrap_or_default();
        let resp = ui.interact(button, ui.id().with("tab-list"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let state = look::button_state(&resp, true);
        let style = self.look.style_of(resp.id, &[bar, Node::new("button").state(state)]);
        look::paint_box(ui.painter(), button, &style);
        // The count in a rounded square, as on a phone.
        let ink = look::tint(style.color, &style);
        let square = Rect::from_center_size(button.center(), Vec2::splat(BUTTON * 0.7));
        ui.painter().rect_stroke(square, 4.0, egui::Stroke::new(1.5, ink), egui::StrokeKind::Inside);
        let font = egui::FontId::proportional(BUTTON * 0.4);
        ui.painter().text(square.center(), egui::Align2::CENTER_CENTER, open.len().to_string(), font, ink);

        let mut ask = None;
        let row = self.look.target(BUTTON);
        let close = tr("Close");
        let new_tab = self.session.registry().get("workspace.newTab").map(|c| tr(c.label)).unwrap_or_default();
        crate::menu::show(egui::Popup::menu(&resp).width(width.max(240.0)), |ui| {
            for (i, t) in open.iter().enumerate() {
                ui.horizontal(|ui| {
                    let room = ui.available_width() - row - ui.spacing().item_spacing.x;
                    let pick = ui.add_sized([room, row], egui::Button::selectable(t.active, &t.title).truncate());
                    if pick.clicked() {
                        ask = Some(tabs::TabAsk::Activate(i));
                    }
                    let x =
                        crate::button::IconButton::new(tabs::TABBAR, "x", close, row - 8.0).show(ui, &mut self.look);
                    if x.clicked() {
                        ask = Some(tabs::TabAsk::Close(i));
                    }
                });
            }
            ui.separator();
            if ui.add_sized([ui.available_width(), row], egui::Button::new(new_tab)).clicked() {
                ask = Some(tabs::TabAsk::New);
            }
        });
        ask
    }

    /// Pyrite's icon on a transparent ground, made once.
    fn icon_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.icon.is_none() {
            let (rgba, size) = pyrite_icon::rgba(64);
            let side = size as usize;
            let image = egui::ColorImage::from_rgba_unmultiplied([side, side], &rgba);
            self.icon = Some(ctx.load_texture("pyrite-icon", image, egui::TextureOptions::LINEAR));
        }
        self.icon.clone()
    }

    /// The bottom of the left panel: the vault switcher (the vaults opened so far, the open one
    /// first, then Manage vaults…), Help and Settings.
    pub(crate) fn left_footer(&mut self, ui: &mut egui::Ui) {
        let mut ask = None;
        if self.vault_list.as_ref().is_none_or(|(v, _)| *v != self.session.files_version) {
            // A session without a list of vaults (tests, the web) has none to offer.
            let list = if self.session.recent_vaults.is_some() {
                self.session.run("vault.recent", &json!({})).ok()
            } else {
                None
            }
            .and_then(|r| r.get("vaults").and_then(Value::as_array).cloned())
            .unwrap_or_default();
            self.vault_list = Some((self.session.files_version, list));
        }
        let vaults = self.vault_list.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
        let current = self
            .session
            .vault_root
            .as_ref()
            .and_then(|r| r.file_name())
            .map_or(tr("No vault").to_string(), |n| n.to_string_lossy().into_owned());
        // A temporary vault says so, and what it means (`pyrite DIR` on a folder that is no vault).
        let temporary = self.session.vault_temporary && self.session.vault_root.is_some();
        let current = if temporary { fill(tr("{name} (temporary)"), &[("name", &current)]) } else { current };
        let side = self.look.target(crate::bars::BUTTON);
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let room = (ui.available_width() - 2.0 * (side + spacing)).max(40.0);
            let shown = current.clone();
            // As tall as Help and Settings, its text centred (egui puts it at the top of a
            // taller box: the padding centres it).
            let text_h = ui.text_style_height(&egui::TextStyle::Button);
            let sp = ui.spacing_mut();
            sp.interact_size.y = side;
            sp.button_padding.y = ((side - text_h) / 2.0).max(sp.button_padding.y);
            let hint = if temporary { tr("A temporary vault: Pyrite writes nothing in this folder but the notes you edit, and forgets its settings, tabs and bookmarks when it closes.") } else { tr("Switch vault") };
            let combo = if self.compact {
                self.vault_sheet(ui, room, side, &shown, &vaults, &mut ask)
            } else {
                egui::ComboBox::from_id_salt("vault-switcher")
                .selected_text(current)
                .width(room)
                .show_ui(ui, |ui| {
                    let open: Vec<&Value> = vaults.iter().filter(|v| *at(v, "open") == json!(true)).collect();
                    let others = vaults.iter().filter(|v| *at(v, "open") != json!(true));
                    for v in open.into_iter().chain(others) {
                        let (Some(path), name) = (at(v, "path").as_str(), at(v, "name").as_str().unwrap_or("")) else {
                            continue;
                        };
                        let exists = *at(v, "exists") == json!(true);
                        let is_open = *at(v, "open") == json!(true);
                        let resp = ui.add_enabled(exists, egui::Button::selectable(is_open, name)).on_hover_text(path);
                        if resp.clicked() {
                            if !is_open {
                                ask = Some(Footer::Run("vault.open", json!({"path": path})));
                            }
                            ui.close();
                        }
                    }
                    if !vaults.is_empty() {
                        ui.separator();
                    }
                    if ui.button(tr("Manage vaults…")).clicked() {
                        ask = Some(Footer::ManageVaults);
                        ui.close();
                    }
                })
                .response
            }
            .on_hover_text(hint);
            // Read aloud: what it does, and the vault open (temporary or not).
            combo.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, tr("Switch vault"));
                info.current_text_value = Some(shown.clone());
                info
            });
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                for id in ["workspace.openSettings", "workspace.openHelp"] {
                    if let Some((resp, on)) = self.button(ui, "sidebar", id, None, None)
                        && resp.clicked()
                        && on
                    {
                        ask = Some(Footer::Run(id, json!({})));
                    }
                }
            });
        });
        match ask {
            Some(Footer::Run(id, params)) => self.run(id, params),
            Some(Footer::ManageVaults) => self.browse(None),
            None => {}
        }
    }

    /// The vault switcher on a phone: a button that opens the vaults as a sheet, the open one
    /// checked, Manage vaults… last, every row as tall as a finger touches (`menu::item`).
    fn vault_sheet(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        side: f32,
        shown: &str,
        vaults: &[Value],
        ask: &mut Option<Footer>,
    ) -> egui::Response {
        let resp = ui.add_sized([width, side], egui::Button::new(shown));
        // The arrow of a drop-down, at the button's end.
        let arrow =
            Rect::from_center_size(pos2(resp.rect.right() - side / 2.0, resp.rect.center().y), Vec2::splat(side / 3.0));
        crate::icons::paint("chevron-down", ui.painter(), arrow, ui.visuals().text_color());
        resp.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Switch vault"));
            info.current_text_value = Some(shown.to_string());
            info
        });
        crate::menu::show(egui::Popup::menu(&resp), |ui| {
            let open = vaults.iter().filter(|v| *at(v, "open") == json!(true));
            let others = vaults.iter().filter(|v| *at(v, "open") != json!(true));
            for v in open.chain(others) {
                let (Some(path), name) = (at(v, "path").as_str(), at(v, "name").as_str().unwrap_or("")) else {
                    continue;
                };
                let exists = *at(v, "exists") == json!(true);
                let is_open = *at(v, "open") == json!(true);
                let icon = if is_open { "check" } else { "" };
                let row = crate::menu::item(ui, &mut self.look, icon, name, "", &[], exists);
                if row.on_hover_text(path).clicked() {
                    if !is_open {
                        *ask = Some(Footer::Run("vault.open", json!({"path": path})));
                    }
                    ui.close();
                }
            }
            if !vaults.is_empty() {
                ui.separator();
            }
            if crate::menu::item(ui, &mut self.look, "", tr("Manage vaults…"), "", &[], true).clicked() {
                *ask = Some(Footer::ManageVaults);
                ui.close();
            }
        });
        resp
    }

    /// The help window (`workspace.openHelp`): the main commands and their shortcuts.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        let Some(help) = self.help.clone() else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut run = None;
        egui::Window::new(tr("Help"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::LEFT_BOTTOM, [self.ribbon_width() + 12.0, -48.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.strong(shown_version(&help));
                    ui.add_space(4.0);
                    let commands: Vec<(&str, &str, String)> = at(&help, "commands")
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|c| {
                            let keys = crate::bars::key_label(at(c, "shortcut").as_str().unwrap_or(""));
                            Some((at(c, "id").as_str()?, tr(at(c, "label").as_str()?), keys))
                        })
                        .collect();
                    let rows = crate::pairs::Pairs::of(ui, commands.iter().map(|(_, label, _)| *label), 400.0);
                    for (id, label, keys) in commands {
                        let link = |ui: &mut egui::Ui| {
                            if ui.link(label).clicked() {
                                run = self.session.registry().get(id).map(|s| s.id);
                            }
                        };
                        rows.row(ui, link, |ui| ui.label(egui::RichText::new(keys).weak().monospace()));
                    }
                    ui.add_space(4.0);
                    ui.label(tr(at(&help, "more").as_str().unwrap_or("")));
                    if ui.button(tr("Close")).clicked() {
                        close = true;
                    }
                })
            });
        if let Some(id) = run {
            close = true;
            self.run(id, json!({}));
        }
        if close {
            self.help = None;
        }
    }

    /// The release notes (`app.releaseNotes`): what each day brought, most recent first.
    pub(crate) fn release_notes_window(&mut self, ctx: &egui::Context) {
        let Some(notes) = self.release_notes.as_ref() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let version = shown_version(notes);
        let rows = at(notes, "notes").as_array().cloned().unwrap_or_default();
        egui::Window::new(tr("Release Notes")).open(&mut open).collapsible(false).default_size([560.0, 480.0]).show(
            ctx,
            |ui| {
                ui.strong(version);
                ui.add_space(4.0);
                crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
                    for row in &rows {
                        ui.label(egui::RichText::new(at(row, "date").as_str().unwrap_or("")).weak());
                        ui.label(at(row, "text").as_str().unwrap_or(""));
                        ui.add_space(8.0);
                    }
                });
            },
        );
        if !open {
            self.release_notes = None;
        }
    }

    /// Do what a `window.*` command asked of the window.
    pub(crate) fn window_request(&mut self, ctx: &egui::Context) {
        let Some(r) = self.session.window_request.take() else { return };
        let cmd = match r {
            Request::Minimize => egui::ViewportCommand::Minimized(true),
            Request::ToggleMaximize => {
                egui::ViewportCommand::Maximized(!ctx.input(|i| i.viewport().maximized == Some(true)))
            }
            Request::Close => egui::ViewportCommand::Close,
        };
        ctx.send_viewport_cmd(cmd);
    }

    /// The title bar's ground is dragged: the window manager moves the window, if the press
    /// was on the bare ground and the button is still down. Asked otherwise (a press on a tab,
    /// or already released), GNOME keeps the move waiting and swallows the next click: each
    /// click then acted on the tab clicked before (owner's bug, 2026-11-03).
    fn move_window(&mut self, ctx: &egui::Context) {
        let (origin, down) = ctx.input(|i| (i.pointer.press_origin(), i.pointer.primary_down()));
        let on_ground = origin.is_some_and(|p| !self.title_taken.iter().any(|r| r.contains(p)));
        if on_ground && down {
            pyrite_engine::log::debug("window: moved by the title bar");
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            self.grabbed = true;
        }
    }

    /// Without the system's frame, the window's edges resize it (not while maximized or full
    /// screen).
    pub(crate) fn resize_edges(&mut self, ctx: &egui::Context) {
        use egui::viewport::ResizeDirection as D;
        if !self.frameless {
            return;
        }
        let (maximized, fullscreen, area, pointer, pressed) = ctx.input(|i| {
            (
                i.viewport().maximized == Some(true),
                i.viewport().fullscreen == Some(true),
                i.viewport_rect(),
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
            )
        });
        let Some(p) = pointer else { return };
        if maximized || fullscreen {
            return;
        }
        let (w, e) = (p.x - area.left() < EDGE, area.right() - p.x < EDGE);
        let (n, s) = (p.y - area.top() < EDGE, area.bottom() - p.y < EDGE);
        let dir = match (n, s, w, e) {
            (true, _, true, _) => D::NorthWest,
            (true, _, _, true) => D::NorthEast,
            (_, true, true, _) => D::SouthWest,
            (_, true, _, true) => D::SouthEast,
            (true, ..) => D::North,
            (_, true, ..) => D::South,
            (_, _, true, _) => D::West,
            (_, _, _, true) => D::East,
            _ => return,
        };
        // The edge's own cursor, as window managers show it (each has a core X11 cursor).
        ctx.set_cursor_icon(match dir {
            D::North => egui::CursorIcon::ResizeNorth,
            D::South => egui::CursorIcon::ResizeSouth,
            D::East => egui::CursorIcon::ResizeEast,
            D::West => egui::CursorIcon::ResizeWest,
            D::NorthWest => egui::CursorIcon::ResizeNorthWest,
            D::NorthEast => egui::CursorIcon::ResizeNorthEast,
            D::SouthWest => egui::CursorIcon::ResizeSouthWest,
            D::SouthEast => egui::CursorIcon::ResizeSouthEast,
        });
        if pressed {
            pyrite_engine::log::debug(&format!("window: resized by its {dir:?} edge"));
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            self.grabbed = true;
        }
    }
}

/// `Pyrite 0.6.1 (3f2a9c1d4e)`, from an answer's `version` and `build` (none: the version alone).
fn shown_version(answer: &Value) -> String {
    let version = at(answer, "version").as_str().unwrap_or("");
    match at(answer, "build").as_str() {
        Some(build) => format!("Pyrite {version} ({build})"),
        None => format!("Pyrite {version}"),
    }
}
