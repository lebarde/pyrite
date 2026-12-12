//! The windows besides the main one (`workspace.moveToWindow`, `workspace.openInWindow`):
//! each is a window of the system of its own (an egui viewport, drawn at each frame of the
//! main one) holding its panes as the main window holds its own, with a tab bar on each pane
//! (the system's frame gives the title). The active tab's pane, whichever window holds it, has
//! the editor; the keyboard is read in the window the system gives it to. Closing such a window
//! brings its tabs back to the main one.

use pyrite_engine::Session;
use pyrite_engine::windows::MAIN;
use serde_json::json;

use crate::App;
use crate::look::color;
use crate::panes::PaneAsks;

/// A new window's size, in points.
const SIZE: [f32; 2] = [820.0, 620.0];

/// The title of window `window`: the tab its focused pane shows.
fn title(s: &Session, window: u64) -> String {
    let shown = s.window_panes(window).and_then(|l| l.focused()).map(|p| p.shown);
    let name =
        crate::tabs::shown_tabs(s).into_iter().find(|t| Some(t.id) == shown).map(|t| t.title).unwrap_or_default();
    if name.is_empty() { "Pyrite".to_string() } else { format!("{name} — Pyrite") }
}

impl App {
    /// Every window besides the main one, each with its panes.
    pub(crate) fn separate_windows(&mut self, ctx: &egui::Context) {
        for window in self.session.other_windows() {
            let builder = egui::ViewportBuilder::default()
                .with_title(title(&self.session, window))
                .with_inner_size(SIZE)
                .with_min_inner_size([pyrite_engine::window::MIN_SIZE; 2]);
            let id = egui::ViewportId::from_hash_of(("pyrite-window", window));
            ctx.show_viewport_immediate(id, builder, |ui, class| self.separate_window(ui, window, class));
        }
    }

    /// One window besides the main one, in its viewport's `ui`.
    fn separate_window(&mut self, ui: &mut egui::Ui, window: u64, class: egui::ViewportClass) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.run("workspace.closeWindow", json!({"window": window}));
            return;
        }
        let Some(layout) = self.session.window_panes(window).cloned() else { return };
        // The keyboard goes to the active tab when the system gives this window the keys (a
        // window drawn inside the main one shares its keyboard: read there already).
        let own = class != egui::ViewportClass::EmbeddedWindow;
        let focused = own && ctx.input(|i| i.viewport().focused == Some(true));
        if focused && self.session.active_window() == window && !ctx.egui_wants_keyboard_input() {
            if self.session.tab.terminal.is_some() {
                self.terminal_keyboard(&ctx);
            } else {
                self.keyboard(&ctx);
            }
        }
        // Each pane has its own tab bar here (the title bar is the main window's); dragging a
        // tab stays within its window.
        let main = (self.compact, self.title_room.take(), std::mem::take(&mut self.drops));
        self.compact = false;
        let background = color(self.look.style(&[]).background);
        let mut asks = PaneAsks::default();
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(background)).show(ui, |ui| {
            self.pane_node(ui, &ctx, &layout, &layout.root, &[], false, &mut asks);
        });
        (self.compact, self.title_room, self.drops) = main;
        if let Some(ask) = asks.tab {
            self.tab_ask(ask);
        }
        if let Some(id) = asks.empty {
            self.run(id, json!({}));
        }
        if let Some(ask) = asks.graph {
            self.graph_ask(ask);
        }
        if let Some(i) = asks.focus.and_then(|tab| self.session.tab_index(tab)) {
            self.run("workspace.goToTab", json!({"index": i}));
        }
        // A split resized here: the window's panes are the current ones once a tab of it is.
        if let Some((split, sizes)) = asks.resize
            && self.session.active_window() == window
        {
            self.run("workspace.resizeSplit", json!({"split": split, "sizes": sizes}));
        }
    }

    /// The main window's panes (those of the active tab's window when it is the main one).
    pub(crate) fn main_panes(&self) -> pyrite_engine::panes::Layout {
        self.session.window_panes(MAIN).cloned().unwrap_or_else(|| self.session.panes().clone())
    }
}
