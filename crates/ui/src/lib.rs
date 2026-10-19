//! L6: the user interface. Thin by rule: it reads [`Session`] state and runs commands by id; it
//! holds no document logic. Colours come from [`theme::Tokens`], icons are drawn in code.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod icons;
pub mod theme;

use std::sync::mpsc::{Receiver, Sender};

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, Vec2};
use pyrite_engine::Session;
use pyrite_engine::model::BlockKind;
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::theme::Tokens;

/// A control-channel request the window must answer on its own thread.
pub struct ControlRequest {
    pub request: Value,
    pub reply: Sender<Value>,
}

/// How a request is answered (the desktop app passes the agent crate's `protocol::handle`).
pub type Handler = fn(&mut Session, &Value) -> Value;

/// The toolbar: command ids, never closures. Everything it does, an agent can do.
pub const TOOLBAR: &[(&str, Icon)] =
    &[("file.new", Icon::New), ("edit.undo", Icon::Undo), ("edit.redo", Icon::Redo), ("format.bold", Icon::Bold)];

pub struct App {
    pub session: Session,
    pub dark: bool,
    palette: Option<String>,
    palette_selected: usize,
    control: Option<(Receiver<ControlRequest>, Handler)>,
}

impl App {
    pub fn new(session: Session) -> Self {
        App { session, dark: false, palette: None, palette_selected: 0, control: None }
    }

    pub fn with_control(mut self, rx: Receiver<ControlRequest>, handler: Handler) -> Self {
        self.control = Some((rx, handler));
        self
    }

    /// Run a command; errors land in the status bar (`Session::run` already put them there).
    pub fn run(&mut self, id: &str, params: Value) {
        let _ = self.session.run(id, &params);
    }

    /// Once per frame before `ui`: answer control requests on the UI thread.
    pub fn logic(&mut self, _ctx: &egui::Context) {
        let Some((rx, handler)) = &self.control else { return };
        let handler = *handler;
        let pending: Vec<ControlRequest> = rx.try_iter().collect();
        for req in pending {
            let reply = handler(&mut self.session, &req.request);
            let _ = req.reply.send(reply);
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let t = Tokens::get(self.dark);
        ui.ctx().set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        if self.palette.is_none() {
            self.keyboard(ui.ctx());
        }
        egui::Panel::top("toolbar")
            .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(8, 4)))
            .show(ui, |ui| self.toolbar(ui, &t));
        egui::Panel::bottom("status")
            .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(8, 3)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let words = self.session.doc.word_count();
                    ui.label(RichText::new(format!("{words} words")).color(t.muted));
                    ui.separator();
                    ui.label(RichText::new(&self.session.status).color(t.muted));
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.canvas)).show(ui, |ui| self.document(ui, &t));
        self.palette(ui.ctx());
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        ui.horizontal(|ui| {
            for (id, icon) in TOOLBAR {
                let Some(spec) = self.session.registry().get(id) else { continue };
                let why = (spec.enabled)(&self.session);
                let (label, shortcut) = (spec.label, spec.shortcut);
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, why.is_none(), label));
                if resp.hovered() && why.is_none() {
                    ui.painter().rect_filled(rect, 4.0, t.hover);
                }
                let color = if why.is_none() { t.text } else { t.muted };
                icons::paint(*icon, ui.painter(), rect.shrink(6.0), color);
                let tip = match why {
                    Some(reason) => format!("{label} — {reason}"),
                    None if shortcut.is_empty() => label.to_string(),
                    None => format!("{label} ({shortcut})"),
                };
                let clicked = resp.clicked();
                resp.on_hover_text(tip);
                if clicked && why.is_none() {
                    self.run(id, json!({}));
                }
            }
            ui.separator();
            if ui.button("Commands…").on_hover_text("Search every command (Mod+Shift+P)").clicked() {
                self.palette = Some(String::new());
                self.palette_selected = 0;
            }
            if ui.button(if self.dark { "Light" } else { "Dark" }).clicked() {
                self.dark = !self.dark;
            }
        });
    }

    fn document(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(24.0);
            let focus = self.session.sel.focus;
            let mut clicked_block = None;
            for (i, b) in self.session.doc.blocks.iter().enumerate() {
                let size = match b.kind {
                    BlockKind::Heading1 => 26.0,
                    BlockKind::Heading2 => 20.0,
                    _ => 15.0,
                };
                // The caret is drawn as a thin bar inside the text of its block.
                let mut text = b.text.clone();
                if i == focus.block && text.is_char_boundary(focus.off) {
                    text.insert(focus.off, '│');
                }
                let mut rich = RichText::new(if text.is_empty() { " ".into() } else { text }).size(size).color(t.text);
                if b.bold || matches!(b.kind, BlockKind::Heading1 | BlockKind::Heading2) {
                    rich = rich.strong();
                }
                if b.kind == BlockKind::Quote {
                    rich = rich.italics().color(t.muted);
                }
                let resp = ui.add(egui::Label::new(rich).sense(Sense::click()));
                if resp.clicked() {
                    clicked_block = Some(i);
                }
            }
            if let Some(i) = clicked_block {
                let off = self.session.doc.block(i).map_or(0, |b| b.text.len());
                self.run("select.set", json!({"anchor": {"block": i, "off": off}}));
            }
        });
    }

    /// Keys become commands through the registry; typed text becomes `text.insert`.
    fn keyboard(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Text(text) => self.run("text.insert", json!({"text": text})),
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    let name = shortcut_name(key, modifiers.command, modifiers.shift, modifiers.alt);
                    if name == "Mod+Shift+P" {
                        self.palette = Some(String::new());
                        self.palette_selected = 0;
                        continue;
                    }
                    let reg = self.session.registry();
                    if let Some(spec) = reg.by_shortcut(&name) {
                        let id = spec.id;
                        self.run(id, json!({}));
                    } else if modifiers.shift {
                        // Shift + a caret key extends the selection.
                        let plain = shortcut_name(key, modifiers.command, false, modifiers.alt);
                        if let Some(spec) = reg.by_shortcut(&plain).filter(|s| s.id.starts_with("caret.")) {
                            let id = spec.id;
                            self.run(id, json!({"extend": true}));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn palette(&mut self, ctx: &egui::Context) {
        let Some(mut query) = self.palette.take() else { return };
        let mut open = true;
        let mut chosen = None;

        let q = query.to_lowercase();
        struct PaletteItem {
            id: &'static str,
            label: &'static str,
            location: &'static str,
            shortcut: &'static str,
            enabled: bool,
        }

        let mut matching: Vec<PaletteItem> = Vec::new();
        for spec in self.session.registry().all() {
            if !q.is_empty() && !spec.label.to_lowercase().contains(&q) && !spec.id.contains(&q) {
                continue;
            }
            let enabled = (spec.enabled)(&self.session).is_none();
            matching.push(PaletteItem {
                id: spec.id,
                label: spec.label,
                location: spec.location,
                shortcut: spec.shortcut,
                enabled,
            });
        }

        if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !matching.is_empty() {
            self.palette_selected = (self.palette_selected + 1).min(matching.len().saturating_sub(1));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            self.palette_selected = self.palette_selected.saturating_sub(1);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some(item) = matching.get(self.palette_selected)
            && item.enabled
        {
            chosen = Some(item.id);
            open = false;
        }

        egui::Window::new("Commands").collapsible(false).anchor(Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
            let edit = ui.text_edit_singleline(&mut query);
            edit.request_focus();
            if edit.changed() {
                self.palette_selected = 0;
            }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (idx, item) in matching.iter().enumerate() {
                    let is_sel = idx == self.palette_selected;
                    let text = format!("{}   {}   {}", item.label, item.location, item.shortcut);
                    let mut btn = egui::Button::new(text).frame(is_sel);
                    if is_sel {
                        btn = btn.fill(ui.visuals().selection.bg_fill);
                    }
                    let resp = ui.add_enabled(item.enabled, btn);
                    if resp.clicked() {
                        chosen = Some(item.id);
                    }
                }
            });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                open = false;
            }
        });
        match chosen {
            Some(id) => self.run(id, json!({})),
            None if open => self.palette = Some(query),
            None => {}
        }
    }
}

/// The portable shortcut name of a key press: `Mod+Shift+B`, `Enter`, `F4`.
pub fn shortcut_name(key: egui::Key, command: bool, shift: bool, alt: bool) -> String {
    let mut s = String::new();
    if command {
        s.push_str("Mod+");
    }
    if alt {
        s.push_str("Alt+");
    }
    if shift {
        s.push_str("Shift+");
    }
    s.push_str(key.name());
    s
}

/// A stroke in the theme's text colour (icons and separators).
pub fn stroke(c: Color32) -> Stroke {
    Stroke::new(1.6, c)
}

/// The font of icon glyphs.
pub fn icon_font(size: f32) -> FontId {
    FontId::proportional(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use pyrite_engine::sample::sample_document;

    #[test]
    fn shortcut_names_match_the_registry() {
        assert_eq!(shortcut_name(egui::Key::B, true, false, false), "Mod+B");
        assert_eq!(shortcut_name(egui::Key::S, true, true, false), "Mod+Shift+S");
        let s = Session::new(sample_document());
        assert_eq!(
            s.registry().by_shortcut(&shortcut_name(egui::Key::Z, true, false, false)).map(|c| c.id),
            Some("edit.undo")
        );
    }

    /// The toolbar runs commands: click Bold through the accessibility tree, check the session.
    #[test]
    fn clicking_bold_runs_format_bold() {
        let mut s = Session::new(sample_document());
        s.run("select.text", &json!({"text": "command"})).unwrap();
        let mut h = Harness::builder().with_size(egui::vec2(900.0, 600.0)).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            App::new(s),
        );
        h.run();
        h.get_by_label("Bold").click();
        h.run();
        // Inline formatting is Markdown text: the markers are in the block's text.
        assert!(h.state().session.doc.block(1).is_some_and(|b| b.text.contains("**command**")));
        assert!(h.state().session.can_undo());
    }
}
