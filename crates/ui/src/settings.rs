//! The settings window, drawn from `workspace.openSettings`'s description: sections on the
//! left, their settings on the right. Each control runs the setting's own command, so the
//! window can show nothing an agent can't do.

use egui::{Align2, Key, Modifiers};
use pyrite_engine::style::value::parse_color;
use pyrite_i18n::{tr, trc};
use serde_json::{Value, json};

use crate::App;
use crate::at;

/// The settings window's state while it is open.
#[derive(Default)]
pub struct Dialog {
    /// The section shown, by its place in the list.
    pub section: usize,
    /// A number being dragged: its setting and value (the command runs when the drag ends).
    dragging: Option<(String, f64)>,
    /// A text being typed: its setting and text (the command runs on Enter or when the field
    /// loses focus).
    editing: Option<(String, String)>,
    /// The Hotkeys section.
    hotkeys: crate::hotkeys::Editor,
    /// What the search field holds: the settings of every section that match it show.
    query: String,
    /// The search field takes the keyboard on the next frame.
    focus_query: bool,
    /// A list of commands being added to: its setting and what the filter field holds.
    adding: Option<(String, String)>,
    /// An action that asks for a second click (Clear history): its command, clicked once.
    armed: Option<String>,
    /// Font names drawn in their font (the font lists).
    previews: crate::font_preview::Previews,
    /// The assistant's connectors and models.
    models: crate::models::Editor,
    /// The models that read the notes for the map.
    embeddings: crate::embedding_models::Editor,
    /// The download of one is to stop.
    stop_fetching: bool,
    /// On a phone, a section's page shows, not the list of them.
    page: bool,
    /// The settings as last described: computed again when a command ran (`Session::ran`),
    /// the language changed, or a second went by (what changes without a command: the
    /// system's fonts, a download).
    described: Option<Described>,
}

/// `workspace.openSettings`'s description (a millisecond to make), and when it was made.
struct Described {
    ran: u64,
    language: pyrite_i18n::Lang,
    at: f64,
    desc: Value,
}

impl Dialog {
    /// The settings opened on their search field, holding `query`.
    pub(crate) fn searching(query: &str) -> Dialog {
        Dialog { query: query.to_string(), focus_query: true, ..Dialog::default() }
    }

    /// The settings opened at the section holding the setting `id`.
    pub(crate) fn at(s: &pyrite_engine::Session, id: &str) -> Dialog {
        let desc = pyrite_engine::cmd::settings::describe(s);
        let holds =
            |sec: &Value| at(sec, "settings").as_array().is_some_and(|set| set.iter().any(|x| at(x, "id") == id));
        let section = at(&desc, "sections").as_array().and_then(|secs| secs.iter().position(holds)).unwrap_or(0);
        let mut dialog = Dialog { section, page: true, ..Dialog::default() };
        dialog.models.open_at(s, id);
        dialog
    }

    /// Back on a phone: from a section's page to the list of sections, `true`. Otherwise
    /// `false`, and the settings close: the list and its search are one layer (the search is not
    /// a page of its own, so Back doesn't spend a press on clearing the query).
    fn leave_page(&mut self) -> bool {
        let on_page = self.page && self.query.trim().is_empty();
        self.page = false;
        on_page
    }
}

/// The window's size when it first opens (smaller when the main window is), and the least it
/// can be resized to.
const DEFAULT_SIZE: egui::Vec2 = egui::vec2(860.0, 620.0);
const MIN_SIZE: egui::Vec2 = egui::vec2(560.0, 320.0);
/// Room left around it, and above it, when it first opens.
const MARGIN: f32 = 20.0;
const TOP: f32 = 60.0;
/// The window's id (its title changes with the language).
pub(crate) const WINDOW_ID: &str = "settings";
/// The indent of the settings of something listed above them (an extension's).
const WITHIN: f32 = 18.0;
/// The column of sections.
const SECTIONS_WIDTH: f32 = 160.0;
/// Room left around the window on a phone, which it fills.
const PHONE_MARGIN: f32 = 4.0;

/// `#rrggbb` as bytes.
fn rgb(hex: &str) -> Option<[u8; 3]> {
    parse_color(hex).map(|c| [c.r, c.g, c.b])
}

impl App {
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.settings.take() else { return };
        let mut runs: Vec<(String, Value)> = Vec::new();
        dialog.hotkeys.listen(ctx, &self.session, &mut runs);
        let asked = dialog.embeddings.connector().or(dialog.models.connector()).map(String::from);
        dialog.models.offers.follow(ctx, &self.session, self.offered.as_ref(), asked.as_deref());
        if self.session.embeddings.doing.is_some() || self.session.embeddings.reading.is_some() {
            // How far they are shows.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        let phone = self.compact;
        let mut open = true;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            // On a phone, Back goes from a section to the list, then closes.
            open = phone && dialog.leave_page();
        }
        let now = ctx.input(|i| i.time);
        let (ran, language) = (self.session.ran, pyrite_i18n::language());
        let stale =
            dialog.described.as_ref().is_none_or(|d| d.ran != ran || d.language != language || now - d.at > 1.0);
        if stale {
            let desc = pyrite_engine::cmd::settings::describe(&self.session);
            dialog.described = Some(Described { ran, language, at: now, desc });
        }
        // Lent to the frame, not copied: it goes back once drawn.
        let described = dialog.described.take();
        let desc = described.as_ref().map_or(&Value::Null, |d| &d.desc);
        let sections: &[Value] = at(desc, "sections").as_array().map_or(&[], Vec::as_slice);
        dialog.section = dialog.section.min(sections.len().saturating_sub(1));
        // The theme's own accent, shown when no accent is set.
        let accent = self.look.style(&[]).var("--accent").and_then(|c| rgb(&c)).unwrap_or([128, 128, 128]);
        let screen = ctx.content_rect();
        let window = egui::Window::new(tr("Settings")).id(egui::Id::new(WINDOW_ID)).open(&mut open).collapsible(false);
        let window = if phone {
            // The whole screen, as Obsidian's on a phone.
            window.resizable(false).movable(false).fixed_rect(screen.shrink(PHONE_MARGIN))
        } else {
            // Large by default, within the window; moved by its title, resized by its edges
            // (egui keeps both while Pyrite runs).
            let size = egui::vec2(
                DEFAULT_SIZE.x.min(screen.width() - 2.0 * MARGIN).max(MIN_SIZE.x),
                DEFAULT_SIZE.y.min(screen.height() - 2.0 * MARGIN - TOP).max(MIN_SIZE.y),
            );
            window
                .resizable(true)
                .movable(true)
                .min_size(MIN_SIZE)
                .default_size(size)
                .pivot(Align2::CENTER_TOP)
                .default_pos(egui::pos2(screen.center().x, screen.top() + TOP))
        };
        let mut page = Page { desc, sections, accent, runs: &mut runs };
        window.show(ctx, |ui| {
            crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                if phone {
                    self.settings_on_a_phone(ui, &mut dialog, &mut page);
                } else {
                    ui.horizontal_top(|ui| {
                        ui.with_layout(crate::mirror::column(), |ui| {
                            ui.set_width(SECTIONS_WIDTH);
                            sections_list(ui, &mut dialog, sections, SECTIONS_WIDTH, self.look.target(0.0));
                        });
                        ui.separator();
                        self.settings_page(ui, &mut dialog, &mut page);
                    });
                }
            })
        });
        dialog.described = described;
        for (id, params) in runs {
            self.run(&id, params);
        }
        if std::mem::take(&mut dialog.stop_fetching) {
            self.stop_fetching();
        }
        if open {
            self.settings = Some(dialog);
        }
    }

    /// On a phone, one page at a time: the sections, then the one touched, under a line that
    /// goes back to them; what the search finds, under the field.
    fn settings_on_a_phone(&mut self, ui: &mut egui::Ui, dialog: &mut Dialog, page: &mut Page<'_>) {
        let width = ui.available_width();
        if dialog.page && dialog.query.trim().is_empty() {
            let title = page.sections.get(dialog.section).and_then(|s| at(s, "label").as_str()).unwrap_or("");
            let title = tr(title);
            let icon = if crate::mirror::window() { "chevron-right" } else { "chevron-left" };
            ui.horizontal(|ui| {
                let back =
                    crate::panels::icon_button(ui, &mut self.look, crate::shell::BACKLINKS, icon, title, "", None);
                if back.clicked() {
                    dialog.leave_page();
                }
                ui.heading(title);
            });
            ui.separator();
            self.settings_page(ui, dialog, page);
            return;
        }
        // The search field stays where it is as the query changes: it keeps the keyboard and
        // its focus. Under it, what the search finds, or the sections.
        search_field(ui, dialog, width);
        if !dialog.query.trim().is_empty() {
            self.settings_page(ui, dialog, page);
        } else if section_rows(ui, dialog, page.sections, width, self.look.target(0.0)) {
            dialog.page = true;
        }
    }

    /// The settings of the section chosen, or those the search finds, taking the width left and
    /// scrolling when they don't fit.
    fn settings_page(&mut self, ui: &mut egui::Ui, dialog: &mut Dialog, page: &mut Page<'_>) {
        // One under the other: the scroll area alone would lay them out in a row, as its parent
        // does.
        let rest = ui.available_width().max(0.0);
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            ui.with_layout(crate::mirror::column(), |ui| {
                ui.set_width(rest);
                if !dialog.query.trim().is_empty() {
                    let query = dialog.query.clone();
                    let found = pyrite_engine::cmd::settings::matching(page.desc, &query, |t| tr(t).to_string());
                    if found.is_empty() {
                        ui.label(tr("No setting matches."));
                    }
                    let mut shown_section = None;
                    for (i, set) in found {
                        if shown_section != Some(i) {
                            shown_section = Some(i);
                            let label = page.sections.get(i).and_then(|s| at(s, "label").as_str()).unwrap_or("");
                            ui.label(egui::RichText::new(tr(label)).weak());
                        }
                        setting(ui, &mut self.look, set, page.accent, dialog, page.runs);
                        ui.separator();
                    }
                    return;
                }
                let settings = page.sections.get(dialog.section).and_then(|s| at(s, "settings").as_array());
                for set in settings.into_iter().flatten() {
                    setting(ui, &mut self.look, set, page.accent, dialog, page.runs);
                    ui.separator();
                    if at(set, "kind").as_str() == Some("hotkeys") {
                        dialog.hotkeys.show(ui, &self.session, page.runs);
                    }
                }
            });
        });
    }
}

/// What a page of settings is drawn from, and the commands it asks for.
struct Page<'a> {
    desc: &'a Value,
    sections: &'a [Value],
    accent: [u8; 3],
    runs: &'a mut Vec<(String, Value)>,
}

/// The search field, `width` wide.
fn search_field(ui: &mut egui::Ui, dialog: &mut Dialog, width: f32) {
    let field =
        ui.add(egui::TextEdit::singleline(&mut dialog.query).hint_text(tr("Search settings…")).desired_width(width));
    if std::mem::take(&mut dialog.focus_query) {
        field.request_focus();
    }
}

/// The search field, then the sections, `width` wide (the desktop's column).
fn sections_list(ui: &mut egui::Ui, dialog: &mut Dialog, sections: &[Value], width: f32, height: f32) -> bool {
    search_field(ui, dialog, width);
    section_rows(ui, dialog, sections, width, height)
}

/// The sections, each row `width` wide and at least `height` tall (a finger's, on a touch
/// screen): `true` when one was chosen.
fn section_rows(ui: &mut egui::Ui, dialog: &mut Dialog, sections: &[Value], width: f32, height: f32) -> bool {
    let searching = !dialog.query.trim().is_empty();
    let mut chosen = false;
    // They scroll when the window is shorter than their list: they don't hold its height.
    let list = egui::ScrollArea::vertical().id_salt("settings-sections").auto_shrink([false, false]);
    crate::kinetic::show(ui, list, |ui| {
        for (i, sec) in sections.iter().enumerate() {
            let label = tr(at(sec, "label").as_str().unwrap_or(""));
            // The whole row is touched, not only its words.
            let row = egui::Button::selectable(!searching && i == dialog.section, (label, egui::Atom::grow()))
                .min_size(egui::vec2(width, height));
            if ui.add(row).clicked() {
                dialog.section = i;
                dialog.query.clear();
                dialog.dragging = None;
                dialog.hotkeys.stop();
                chosen = true;
            }
        }
    });
    chosen
}

/// The room a setting's control takes at the right: a list or a text field (180), a slider
/// with its value and Reset, a colour with Reset, a switch.
fn control_width(kind: Option<&str>, ui: &egui::Ui) -> f32 {
    let sp = &ui.style().spacing;
    match kind {
        Some("choice" | "text") => 180.0 + 2.0 * sp.button_padding.x,
        Some("lines") => 240.0 + 2.0 * sp.button_padding.x,
        Some("number") => sp.slider_width + 3.0 * sp.interact_size.x + 2.0 * sp.item_spacing.x,
        Some("color") => 2.0 * sp.interact_size.x + 2.0 * sp.item_spacing.x,
        Some("toggle") => 2.0 * sp.interact_size.y,
        Some("actions") => 400.0,
        _ => 0.0,
    }
}

/// The gap between a setting's description and its control.
const CONTROL_GAP: f32 = 24.0;
/// A setting's description is never narrower than this.
const MIN_TEXT_WIDTH: f32 = 200.0;

/// One setting: its name and description, then its control.
fn setting(
    ui: &mut egui::Ui,
    look: &mut crate::look::Look,
    set: &Value,
    accent: [u8; 3],
    dialog: &mut Dialog,
    runs: &mut Vec<(String, Value)>,
) {
    let it = Setting::read(set);
    ui.horizontal(|ui| {
        if at(set, "within").as_bool() == Some(true) {
            ui.add_space(WITHIN);
        }
        ui.with_layout(crate::mirror::column(), |ui| it.name(ui, runs));
        ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| match it.kind() {
            Some("toggle") => it.toggle(ui, look, runs),
            Some("actions") => it.actions(ui, dialog, runs),
            Some("choice") => it.choice(ui, runs),
            Some("color") => it.color(ui, look, accent, runs),
            Some("text") => it.text(ui, dialog, runs),
            Some("lines") => it.lines(ui, dialog, runs),
            Some("number") => it.number(ui, dialog, runs),
            _ => {}
        });
    });
    // The lists that take the width under their name.
    match it.kind() {
        Some("commands") => commands(ui, look, set, dialog, runs),
        Some("fonts") => fonts(ui, look, set, dialog, runs),
        Some("connectors") => dialog.models.connectors(ui, look, set, runs),
        Some("models") => dialog.models.models(ui, look, set, runs),
        Some("embeddings") => match dialog.embeddings.show(ui, set, &dialog.models.offers) {
            Some(crate::embedding_models::Act::Run(id, params)) => runs.push((id.to_string(), params)),
            Some(crate::embedding_models::Act::Stop) => dialog.stop_fetching = true,
            None => {}
        },
        _ => {}
    }
}

/// One setting as `workspace.openSettings` describes it: its name, its value, and the command
/// (with its parameter) that changes it.
struct Setting<'a> {
    set: &'a Value,
    id: &'a str,
    command: &'a str,
    param: &'a str,
    value: &'a Value,
    label: &'a str,
}

impl<'a> Setting<'a> {
    fn read(set: &'a Value) -> Setting<'a> {
        let label = at(set, "label").as_str().unwrap_or("");
        Setting {
            set,
            id: at(set, "id").as_str().unwrap_or(""),
            command: at(set, "command").as_str().unwrap_or(""),
            param: at(set, "param").as_str().unwrap_or(""),
            value: at(set, "value"),
            label: if at(set, "literal").as_bool() == Some(true) { label } else { tr(label) },
        }
    }

    fn kind(&self) -> Option<&'a str> {
        at(self.set, "kind").as_str()
    }

    /// Run the setting's command with `params`.
    fn run(&self, runs: &mut Vec<(String, Value)>, params: Value) {
        runs.push((self.command.to_string(), params));
    }

    /// The parameters that set it to `v`.
    fn set_to(&self, v: Value) -> Value {
        let mut params = at(self.set, "params").as_object().cloned().unwrap_or_default();
        params.insert(self.param.to_string(), v);
        Value::Object(params)
    }

    /// Its name and its description, in what the control leaves of the width (its width and a
    /// gap). A switch's name toggles it too.
    fn name(&self, ui: &mut egui::Ui, runs: &mut Vec<(String, Value)>) {
        let control = control_width(self.kind(), ui);
        ui.set_width((ui.available_width() - control - CONTROL_GAP).max(MIN_TEXT_WIDTH));
        let mut name = egui::RichText::new(self.label).strong();
        if matches!(self.kind(), Some("connectors" | "models" | "embeddings")) {
            name = name.heading();
        }
        let name = ui.add(egui::Label::new(name).sense(egui::Sense::click()));
        if self.kind() == Some("toggle") && name.clicked() {
            self.run(runs, self.set_to(json!(!self.value.as_bool().unwrap_or(false))));
        }
        if let Some(doc) = at(self.set, "doc").as_str().filter(|d| !d.is_empty()) {
            let named = at(self.set, "fills").as_object().into_iter().flatten();
            let fills: Vec<(&str, &str)> = named.map(|(k, v)| (k.as_str(), v.as_str().unwrap_or(""))).collect();
            let fills: Vec<(&str, &dyn std::fmt::Display)> = fills.iter().map(|(k, v)| (*k, v as _)).collect();
            ui.weak(pyrite_i18n::fill(tr(doc), &fills));
        }
    }

    fn toggle(&self, ui: &mut egui::Ui, look: &mut crate::look::Look, runs: &mut Vec<(String, Value)>) {
        let mut on = self.value.as_bool().unwrap_or(false);
        if crate::switch::switch(ui, look, &mut on, self.label).changed() {
            self.run(runs, self.set_to(json!(on)));
        }
    }

    /// A button per action, the first at the left as read (laid out from the right). One that
    /// can't be undone asks for a second click, its button saying so.
    fn actions(&self, ui: &mut egui::Ui, dialog: &mut Dialog, runs: &mut Vec<(String, Value)>) {
        for action in at(self.set, "actions").as_array().into_iter().flatten().rev() {
            let enabled = at(action, "enabled").as_bool() == Some(true);
            let command = at(action, "command").as_str().unwrap_or("").to_string();
            let confirm = at(action, "confirm").as_str();
            let armed = confirm.is_some() && dialog.armed.as_deref() == Some(command.as_str());
            let label = match confirm {
                Some(text) if armed => text,
                _ => at(action, "label").as_str().unwrap_or(""),
            };
            let button = egui::Button::new(tr(label)).stroke(ui.visuals().widgets.noninteractive.bg_stroke);
            if ui.add_enabled(enabled, button).clicked() {
                if confirm.is_some() && !armed {
                    dialog.armed = Some(command);
                    continue;
                }
                dialog.armed = None;
                let params = at(action, "params").as_object().map_or_else(|| json!({}), |p| json!(p));
                runs.push((command, params));
            }
        }
    }

    /// A list of options; one without parameters can't be chosen again (a custom theme).
    fn choice(&self, ui: &mut egui::Ui, runs: &mut Vec<(String, Value)>) {
        let options = at(self.set, "options").as_array().cloned().unwrap_or_default();
        let current = self.value.as_str().unwrap_or("");
        let shown = options
            .iter()
            .find(|o| at(o, "value").as_str() == Some(current))
            .and_then(|o| at(o, "label").as_str())
            .map(tr)
            .unwrap_or(current)
            .to_string();
        egui::ComboBox::from_id_salt(("setting", self.id)).selected_text(shown).width(180.0).show_ui(ui, |ui| {
            for o in &options {
                let selected = at(o, "value").as_str() == Some(current);
                let label = tr(at(o, "label").as_str().unwrap_or(""));
                if ui.selectable_label(selected, label).clicked() && !selected && at(o, "params").is_object() {
                    self.run(runs, at(o, "params").clone());
                }
            }
        });
    }

    /// A colour; none set, the theme's: its variable `var` when the setting names one, else
    /// `accent`. Reset goes back to the theme's.
    fn color(&self, ui: &mut egui::Ui, look: &mut crate::look::Look, accent: [u8; 3], runs: &mut Vec<(String, Value)>) {
        if !self.value.is_null() && ui.small_button(tr("Reset")).on_hover_text(tr("The theme's own")).clicked() {
            self.run(runs, self.own_params());
        }
        let themes = || at(self.set, "var").as_str().and_then(|v| look.style(&[]).var(v)).and_then(|c| rgb(&c));
        let mut c = self.value.as_str().and_then(rgb).or_else(themes).unwrap_or(accent);
        if ui.color_edit_button_srgb(&mut c).changed() {
            let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
            self.run(runs, self.set_to(json!(hex)));
        }
    }

    /// The setting's own parameters alone (which colour, which role): what resets it.
    fn own_params(&self) -> Value {
        Value::Object(at(self.set, "params").as_object().cloned().unwrap_or_default())
    }

    /// The text being typed in this setting's field, or `shown` when another has the keyboard.
    fn typed(&self, dialog: &Dialog, shown: impl FnOnce() -> String) -> String {
        match &dialog.editing {
            Some((d, t)) if d == self.id => t.clone(),
            _ => shown(),
        }
    }

    /// Keep what is typed while the field has the keyboard; once it lost it, the text, to be
    /// saved.
    fn keep_typing(&self, dialog: &mut Dialog, resp: &egui::Response, text: String) -> Option<String> {
        if resp.lost_focus() {
            dialog.editing = None;
            return Some(text);
        }
        if resp.has_focus() {
            dialog.editing = Some((self.id.to_string(), text));
        }
        None
    }

    /// A text, saved when its field loses the keyboard. A placeholder may be a default value (a
    /// folder's name): only those meant as words are translated.
    fn text(&self, ui: &mut egui::Ui, dialog: &mut Dialog, runs: &mut Vec<(String, Value)>) {
        let mut text = self.typed(dialog, || self.value.as_str().unwrap_or("").to_string());
        let hint = trc("placeholder", at(self.set, "placeholder").as_str().unwrap_or(""));
        let field = crate::mirror::field(egui::TextEdit::singleline(&mut text)).hint_text(hint).desired_width(180.0);
        let resp = ui.add(field);
        if let Some(text) = self.keep_typing(dialog, &resp, text)
            && Some(text.as_str()) != self.value.as_str()
        {
            self.run(runs, self.set_to(json!(text)));
        }
    }

    /// One entry a line, saved when the field loses the keyboard.
    fn lines(&self, ui: &mut egui::Ui, dialog: &mut Dialog, runs: &mut Vec<(String, Value)>) {
        let shown =
            || self.value.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
        let mut text = self.typed(dialog, shown);
        let field = crate::mirror::field(egui::TextEdit::multiline(&mut text)).desired_rows(3).desired_width(240.0);
        let resp = ui.add(field);
        if let Some(text) = self.keep_typing(dialog, &resp, text)
            && text != shown()
        {
            let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            self.run(runs, json!({ self.param: lines }));
        }
    }

    /// A slider, its command run when the drag ends; Reset when the theme has its own.
    fn number(&self, ui: &mut egui::Ui, dialog: &mut Dialog, runs: &mut Vec<(String, Value)>) {
        let resets = at(self.set, "reset").as_bool() == Some(true);
        if resets
            && !self.value.is_null()
            && ui.small_button(tr("Reset")).on_hover_text(tr("The theme's own")).clicked()
        {
            self.run(runs, self.own_params());
            dialog.dragging = None;
        }
        let unit = at(self.set, "unit").as_str().map(|u| format!(" {}", tr(u))).unwrap_or_default();
        let (min, max) = (at(self.set, "min").as_f64().unwrap_or(0.0), at(self.set, "max").as_f64().unwrap_or(100.0));
        let mut v = match &dialog.dragging {
            Some((d, v)) if d == self.id => *v,
            _ => self.value.as_f64().unwrap_or(16.0),
        };
        let step = at(self.set, "step").as_f64().unwrap_or(1.0);
        let resp = ui.add(egui::Slider::new(&mut v, min..=max).step_by(step).suffix(unit));
        if resp.dragged() {
            dialog.dragging = Some((self.id.to_string(), v));
        } else if resp.changed() || resp.drag_stopped() {
            dialog.dragging = None;
            self.run(runs, self.set_to(json!(v)));
        }
    }
}

/// A role's fonts, in the order tried (`kind: "fonts"`, #35, M29, as Obsidian's): a row each,
/// its name in its font, moved up or down or removed; under it, a family to add, found by its
/// name. None: the theme's own, said. Each change runs the setting's command with the list.
fn fonts(
    ui: &mut egui::Ui,
    look: &mut crate::look::Look,
    set: &Value,
    dialog: &mut Dialog,
    runs: &mut Vec<(String, Value)>,
) {
    let id = at(set, "id").as_str().unwrap_or("").to_string();
    let names = |key| -> Vec<String> {
        at(set, key).as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    };
    let list = names("value");
    let mut changed: Option<Vec<String>> = None;
    let side = look.target(22.0);
    let context = pyrite_engine::style::Node::new("toolbar");
    if list.is_empty()
        && let Some(none) = at(set, "none").as_str()
    {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.weak(tr(none));
        });
    }
    for (i, family) in list.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            dialog.previews.name(ui, family);
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                let button = |icon, tip| crate::button::IconButton::new(context, icon, tip, side);
                if button("x", tr("Remove")).show(ui, look).clicked() {
                    changed = Some(list.iter().filter(|l| *l != family).cloned().collect());
                }
                if button("arrow-down", tr("Move down")).enabled(i + 1 < list.len()).show(ui, look).clicked() {
                    let mut l = list.clone();
                    l.swap(i, i + 1);
                    changed = Some(l);
                }
                if button("arrow-up", tr("Move up")).enabled(i > 0).show(ui, look).clicked() {
                    let mut l = list.clone();
                    l.swap(i - 1, i);
                    changed = Some(l);
                }
            });
        });
    }
    match &mut dialog.adding {
        Some((adding, filter)) if *adding == id => {
            let field = ui.add(
                crate::mirror::field(egui::TextEdit::singleline(filter))
                    .hint_text(tr("Find a font…"))
                    .desired_width(240.0),
            );
            // Only when lost: asking at every frame interrupts a phone's keyboard every frame.
            if !field.has_focus() {
                field.request_focus();
            }
            let wanted = pyrite_engine::query::loose(filter.trim());
            let choices = names("choices");
            let found = choices.iter().filter(|f| pyrite_engine::query::loose(f).contains(&wanted)).take(CHOICES_SHOWN);
            let mut picked = None;
            for family in found {
                // The name in its font, the whole row a button.
                let row = ui.horizontal(|ui| dialog.previews.name(ui, family)).response;
                let row = ui.interact(row.rect, ui.id().with(("font-choice", family)), egui::Sense::click());
                if row.hovered() {
                    ui.painter().rect_filled(row.rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                if row.clicked() {
                    picked = Some(family.clone());
                }
            }
            if let Some(family) = picked {
                let mut l = list.clone();
                l.push(family);
                changed = Some(l);
                dialog.adding = None;
            } else if ui.button(tr("Cancel")).clicked() {
                dialog.adding = None;
            }
        }
        _ => {
            if ui.button(tr("+ Add font…")).clicked() {
                dialog.adding = Some((id, String::new()));
            }
        }
    }
    if let Some(list) = changed {
        let mut params = at(set, "params").as_object().cloned().unwrap_or_default();
        params.insert(at(set, "param").as_str().unwrap_or("families").to_string(), json!(list));
        runs.push((at(set, "command").as_str().unwrap_or("").to_string(), Value::Object(params)));
    }
}

/// The most choices listed under a list's filter field.
const CHOICES_SHOWN: usize = 12;

/// An ordered list of commands (`kind: "commands"`), as its setting describes it.
struct CommandList {
    /// The commands' ids, those this window doesn't know included (kept as they are).
    ids: Vec<String>,
    /// Those it shows: the id and the label of each.
    shown: Vec<(String, String)>,
    /// One command, chosen again (the quick action): no arrows; no × unless it may be none.
    single: bool,
    /// What having none does, said in its place (the quick access item).
    none: Option<String>,
}

impl CommandList {
    fn of(set: &Value) -> CommandList {
        let ids = at(set, "value").as_array().into_iter().flatten();
        CommandList {
            ids: ids.filter_map(Value::as_str).map(str::to_string).collect(),
            shown: labelled(at(set, "items")).collect(),
            single: at(set, "single").as_bool() == Some(true),
            none: at(set, "none").as_str().map(|t| tr(t).to_string()),
        }
    }

    /// The rows, each with its buttons; the list as a click on one leaves it.
    fn rows(&self, ui: &mut egui::Ui, look: &mut crate::look::Look) -> Option<Vec<String>> {
        if let (Some(none), true) = (&self.none, self.shown.is_empty()) {
            icon_row(ui, "menu", none, |_| ());
        }
        let mut changed = None;
        for (i, (id, label)) in self.shown.iter().enumerate() {
            icon_row(ui, pyrite_engine::icons::for_command(id), label, |ui| {
                if !self.single || self.none.is_some() {
                    ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                        changed = self.buttons(ui, look, i, id).or(changed.take());
                    });
                }
            });
        }
        changed
    }

    /// The buttons at the end of the `i`-th row, `id`'s: ×, then the arrows.
    fn buttons(&self, ui: &mut egui::Ui, look: &mut crate::look::Look, i: usize, id: &str) -> Option<Vec<String>> {
        let side = look.target(22.0);
        let context = pyrite_engine::style::Node::new("toolbar");
        let button = |icon, tip| crate::button::IconButton::new(context, icon, tip, side);
        let mut changed = None;
        if button("x", tr("Remove")).show(ui, look).clicked() {
            changed = Some(self.ids.iter().filter(|other| *other != id).cloned().collect());
        }
        if self.single {
            return changed;
        }
        let at = self.ids.iter().position(|other| other == id);
        let last = i + 1 == self.shown.len();
        if button("arrow-down", tr("Move down")).enabled(!last).show(ui, look).clicked() {
            changed = at.and_then(|at| self.swapped(at, at + 1)).or(changed);
        }
        if button("arrow-up", tr("Move up")).enabled(i > 0).show(ui, look).clicked() {
            changed = at.and_then(|at| self.swapped(at.checked_sub(1)?, at)).or(changed);
        }
        changed
    }

    /// The list, two of its commands in each other's place.
    fn swapped(&self, a: usize, b: usize) -> Option<Vec<String>> {
        let mut ids = self.ids.clone();
        (a.max(b) < ids.len()).then(|| ids.swap(a, b))?;
        Some(ids)
    }
}

/// The ids and labels of a setting's commands.
fn labelled(entries: &Value) -> impl Iterator<Item = (String, String)> + '_ {
    let text = |entry: &Value, key| at(entry, key).as_str().unwrap_or("").to_string();
    entries.as_array().into_iter().flatten().map(move |e| (text(e, "id"), tr(&text(e, "label")).to_string()))
}

/// A row of a setting's list: an icon, its name, what is at its end.
fn icon_row(ui: &mut egui::Ui, icon: &str, label: &str, end: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
        crate::icons::paint(icon, ui.painter(), rect, ui.visuals().text_color());
        ui.label(label);
        end(ui);
    });
}

/// The setting of a list of commands: a row each, moved up or down or removed; under it, a
/// command to add, found by its name. Each change runs the setting's command with the whole
/// list.
fn commands(
    ui: &mut egui::Ui,
    look: &mut crate::look::Look,
    set: &Value,
    dialog: &mut Dialog,
    runs: &mut Vec<(String, Value)>,
) {
    let id = at(set, "id").as_str().unwrap_or("").to_string();
    let list = CommandList::of(set);
    let mut changed = list.rows(ui, look);
    match &mut dialog.adding {
        Some((adding, filter)) if *adding == id => {
            if let Some(picked) = command_found(ui, at(set, "choices"), filter) {
                let kept = if list.single { Vec::new() } else { list.ids.clone() };
                changed = Some(kept.into_iter().chain([picked]).collect());
                dialog.adding = None;
            } else if ui.button(tr("Cancel")).clicked() {
                dialog.adding = None;
            }
        }
        // Nothing left to add (the ribbon, all its buttons shown): no button.
        _ if at(set, "choices").as_array().is_none_or(Vec::is_empty) => {}
        _ => {
            let add = if list.single { tr("Choose another command…") } else { tr("+ Add command…") };
            if ui.button(add).clicked() {
                dialog.adding = Some((id, String::new()));
            }
        }
    }
    let Some(ids) = changed else { return };
    // None chosen: `""` (only where it may be none).
    let value = if list.single { json!(ids.first().cloned().unwrap_or_default()) } else { json!(ids) };
    let param = at(set, "param").as_str().unwrap_or("items");
    runs.push((at(set, "command").as_str().unwrap_or("").to_string(), json!({ param: value })));
}

/// A field to find a command of `choices` by its name, and those found: the one clicked.
fn command_found(ui: &mut egui::Ui, choices: &Value, filter: &mut String) -> Option<String> {
    let edit = egui::TextEdit::singleline(filter).hint_text(tr("Find a command…")).desired_width(240.0);
    let field = ui.add(crate::mirror::field(edit));
    // Only when lost: asking at every frame interrupts a phone's keyboard every frame.
    if !field.has_focus() {
        field.request_focus();
    }
    let wanted = pyrite_engine::query::loose(filter.trim());
    let found = labelled(choices).filter(|(_, label)| pyrite_engine::query::loose(label).contains(&wanted));
    let mut picked = None;
    for (id, label) in found.take(CHOICES_SHOWN) {
        if ui.selectable_label(false, label).clicked() {
            picked = Some(id);
        }
    }
    picked
}
