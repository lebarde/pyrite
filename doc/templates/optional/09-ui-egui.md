# 09 · L6 `ui` et l'application de bureau (optionnel)

Une interface **mince** en [egui](https://github.com/emilk/egui) : elle lit l'état de la
`Session` et n'agit **que** par des commandes. Elle ne contient aucune logique métier : on
pourrait la remplacer par une autre boîte à outils sans toucher au moteur. Voir
[`../../doc/11-ui-mince.md`](../../doc/11-ui-mince.md).

Ce template est dans `optional/` parce qu'egui et sa pile graphique sont longs à compiler ;
générez-le avec `scaffold … --with-optional` quand le moteur tient debout (phase 2 du
[cycle de vie](../../process/00-cycle-de-vie.md)).

Ce qu'il montre :

| Principe | Où |
|---|---|
| Barre d'outils construite depuis des **ids de commande** ; bouton grisé avec la raison de `enabled` en infobulle | `toolbar` |
| Raccourcis : la touche devient `Mod+B`, le registre trouve la commande (`Registry::by_shortcut`) | `shortcut_name`, `keyboard` |
| Palette de commandes (`Mod+Shift+P`) : recherche dans tout le registre | `palette` |
| Couleurs **uniquement** par jetons de thème (`Tokens`) ; clair et sombre | `theme.rs` |
| Icônes **dessinées en code** (aucun fichier image, aucun actif propriétaire) | `icons.rs` |
| Le canal de contrôle de la fenêtre : requêtes reçues par un canal, traitées sur le fil de l'interface | `ControlRequest`, `logic` |
| Test d'interface sans écran : cliquer « Bold » via l'arbre d'accessibilité, vérifier la session | `tests` (egui_kittest) |

<!-- file: crates/ui/Cargo.toml -->
````toml
[package]
name = "{{app}}-ui"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} L6: the egui front end (thin: reads the Session, runs commands)"

[dependencies]
{{app}}-engine = { workspace = true }
egui = "0.36"
serde_json = { workspace = true }

[dev-dependencies]
egui_kittest = "0.36"

[lints]
workspace = true
````

<!-- file: crates/ui/src/lib.rs -->
````rust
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
use {{app}}_engine::Session;
use {{app}}_engine::model::BlockKind;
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
    control: Option<(Receiver<ControlRequest>, Handler)>,
}

impl App {
    pub fn new(session: Session) -> Self {
        App { session, dark: false, palette: None, control: None }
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
        egui::Window::new("Commands").collapsible(false).anchor(Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
            let edit = ui.text_edit_singleline(&mut query);
            edit.request_focus();
            let q = query.to_lowercase();
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for spec in self.session.registry().all() {
                    if !q.is_empty() && !spec.label.to_lowercase().contains(&q) && !spec.id.contains(&q) {
                        continue;
                    }
                    let why = (spec.enabled)(&self.session);
                    let text = format!("{}   {}   {}", spec.label, spec.location, spec.shortcut);
                    let resp = ui.add_enabled(why.is_none(), egui::Button::new(text).frame(false));
                    if resp.clicked() {
                        chosen = Some(spec.id);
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
    use {{app}}_engine::sample::sample_document;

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
        assert!(h.state().session.doc.block(1).is_some_and(|b| b.bold));
        assert!(h.state().session.can_undo());
    }
}
````

<!-- file: crates/ui/src/theme.rs -->
````rust
//! Theme tokens: the only place colours are defined. Widgets ask for `t.text`, never for a
//! literal colour, so light/dark (and future themes) are one table.

use egui::Color32;

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub canvas: Color32,
    pub chrome: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub hover: Color32,
    pub accent: Color32,
}

impl Tokens {
    pub const LIGHT: Tokens = Tokens {
        canvas: Color32::from_rgb(0xf4, 0xf3, 0xef),
        chrome: Color32::from_rgb(0xe6, 0xe4, 0xde),
        text: Color32::from_rgb(0x1f, 0x1e, 0x1c),
        muted: Color32::from_rgb(0x6b, 0x68, 0x62),
        hover: Color32::from_rgb(0xd6, 0xd3, 0xcb),
        accent: Color32::from_rgb(0x2f, 0x6f, 0x5e),
    };
    pub const DARK: Tokens = Tokens {
        canvas: Color32::from_rgb(0x1d, 0x1e, 0x20),
        chrome: Color32::from_rgb(0x2a, 0x2b, 0x2e),
        text: Color32::from_rgb(0xe8, 0xe6, 0xe1),
        muted: Color32::from_rgb(0x9a, 0x97, 0x90),
        hover: Color32::from_rgb(0x3a, 0x3b, 0x3f),
        accent: Color32::from_rgb(0x6f, 0xc2, 0xa8),
    };

    pub fn get(dark: bool) -> Tokens {
        if dark { Self::DARK } else { Self::LIGHT }
    }
}
````

<!-- file: crates/ui/src/icons.rs -->
````rust
//! Icons drawn in code: original shapes, no image files, nothing from another product.
//! Each icon is a few strokes in a unit square, scaled to the button.

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Undo,
    Redo,
    Bold,
}

/// A point of the unit square mapped into `r`.
fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + x * r.width(), r.top() + y * r.height())
}

pub fn paint(icon: Icon, p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.6, c);
    match icon {
        Icon::New => {
            // A sheet with a folded corner.
            let pts = [at(r, 0.2, 0.05), at(r, 0.62, 0.05), at(r, 0.85, 0.3), at(r, 0.85, 0.95), at(r, 0.2, 0.95)];
            for w in pts.windows(2) {
                if let [a, b] = w {
                    p.line_segment([*a, *b], s);
                }
            }
            p.line_segment([at(r, 0.2, 0.95), at(r, 0.2, 0.05)], s);
            p.line_segment([at(r, 0.62, 0.05), at(r, 0.62, 0.3)], s);
            p.line_segment([at(r, 0.62, 0.3), at(r, 0.85, 0.3)], s);
        }
        Icon::Undo | Icon::Redo => {
            // A hooked arrow; Redo is the mirror image.
            let m = |x: f32| if icon == Icon::Undo { x } else { 1.0 - x };
            p.line_segment([at(r, m(0.15), 0.4), at(r, m(0.65), 0.4)], s);
            let center = at(r, m(0.65), 0.6);
            let radius = 0.2 * r.height();
            let steps = 12;
            let mut prev = at(r, m(0.65), 0.4);
            for i in 1..=steps {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / steps as f32;
                let dx = if icon == Icon::Undo { a.cos() } else { -a.cos() };
                let next = center + vec2(dx * radius, a.sin() * radius);
                p.line_segment([prev, next], s);
                prev = next;
            }
            p.line_segment([at(r, m(0.15), 0.4), at(r, m(0.32), 0.25)], s);
            p.line_segment([at(r, m(0.15), 0.4), at(r, m(0.32), 0.55)], s);
        }
        Icon::Bold => {
            // A heavy letter: the glyph drawn twice, one pixel apart.
            let font = crate::icon_font(r.height() * 1.1);
            p.text(r.center(), Align2::CENTER_CENTER, "B", font.clone(), c);
            p.text(r.center() + vec2(0.8, 0.0), Align2::CENTER_CENTER, "B", font, c);
        }
    }
}
````

<!-- file: apps/{{app}}/Cargo.toml -->
````toml
[package]
name = "{{app}}"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} desktop application"

[dependencies]
{{app}}-engine = { workspace = true }
{{app}}-agent = { workspace = true }
{{app}}-ui = { path = "../../crates/ui" }
eframe = { version = "0.36", default-features = false, features = ["default_fonts", "glow", "accesskit", "wayland", "x11"] }
egui = "0.36"
serde_json = { workspace = true }

[lints]
workspace = true
````

<!-- file: apps/{{app}}/src/main.rs -->
````rust
//! The desktop app: the UI crate in an eframe window, plus the optional control channel
//! (`--control PORT`) whose requests the window answers on its own thread.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use {{app}}_engine::Session;
use {{app}}_engine::model::Document;
use {{app}}_ui::{App, ControlRequest};
use serde_json::{Value, json};

struct Desktop(App);

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.logic(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut session = Session::new(Document::new());
    let mut control = None;
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match a.as_str() {
            "--sample" => session = Session::new({{app}}_engine::sample::sample_document()),
            "--control" => {
                i += 1;
                match args.get(i).and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0) {
                    Some(p) => control = Some(p),
                    None => {
                        eprintln!("error: --control needs a port (1-65535)");
                        return ExitCode::from(2);
                    }
                }
            }
            "--version" => {
                println!("{{app}} {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            path => {
                if let Err(e) = session.run("file.open", &json!({"path": path})) {
                    eprintln!("error: {e}");
                }
            }
        }
        i += 1;
    }
    let options = eframe::NativeOptions::default();
    let result = eframe::run_native(
        "{{App}}",
        options,
        Box::new(move |cc| {
            let mut app = App::new(session);
            if let Some(port) = control {
                let (tx, rx) = mpsc::channel::<ControlRequest>();
                app = app.with_control(rx, {{app}}_agent::protocol::handle);
                let handler = window_handler(tx, cc.egui_ctx.clone());
                std::thread::spawn(move || {
                    if let Err(e) = {{app}}_agent::control::serve(handler, port) {
                        eprintln!("control: {e}");
                    }
                });
            }
            Ok(Box::new(Desktop(app)))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Forward each request to the UI thread and wait for its answer (the window may be busy).
fn window_handler(tx: Sender<ControlRequest>, ctx: egui::Context) -> {{app}}_agent::control::Handler {
    Arc::new(move |req: &Value| {
        let (reply, answer) = mpsc::channel();
        if tx.send(ControlRequest { request: req.clone(), reply }).is_err() {
            return json!({"ok": false, "error": "the window is closed"});
        }
        ctx.request_repaint();
        answer
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| json!({"ok": false, "error": "the window didn't answer"}))
    })
}
````
