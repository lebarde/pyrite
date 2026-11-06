//! L6: the user interface. Thin by rule: it reads [`Session`] state and runs commands by id; it
//! holds no document logic. Every colour, font and spacing comes from the session's CSS theme
//! through [`look::Look`]; icons are drawn in code.
//!
//! [`App`] is defined here with its frame loop (`ui`), `run` (a command, then what the window
//! opens for it) and autosave. The rest of `impl App` is spread by job: the window's frame
//! (`titlebar`), the ribbon and the formatting bar (`bars`), the panes and their tabs (`panes`,
//! `tabs`), the side panels (`shell`, `panels`), the keyboard (`keys`), the command palette and
//! Quick Switcher (`palette`), the dialogs (`dialogs`), the settings window (`settings`).

pub mod app_icon;
pub mod bars;
mod bookmarks;
pub mod canvas;
mod canvas_menu;
pub mod editor;
pub mod embeds;
pub mod film;
pub mod graph;
pub mod icons;
pub mod look;
pub mod menu;
pub mod mermaid;
pub mod panels;
pub mod params;
pub mod props;
pub mod query_block;
pub mod settings;
pub mod shell;
mod spelling;
pub mod suggest;
mod switch;
pub mod tabs;
pub mod titlebar;

mod dialogs;
mod hotkeys;
mod keys;
mod palette;
mod panes;
mod preview;
pub mod table_picker;

use dialogs::{History, Rename};
pub use keys::shortcut_name;
use palette::{Choices, Palette, media_list};
use panes::PaneAsks;
use pyrite_i18n::{fill, tr, trn};

use std::sync::mpsc::{Receiver, Sender};

use egui::{Color32, Stroke};
use pyrite_engine::Session;
use pyrite_engine::appearance::FontRole;
use pyrite_engine::render::Mode;
use pyrite_engine::style::Node;
use serde_json::{Value, json};

use crate::editor::{Action, Editor};
use crate::look::{Look, color};
use crate::shell::{Ask, Backlinks, Explorer};
use crate::tabs::TabAsk;

/// Seconds without typing before a note with a file is saved (Obsidian saves as you type).
pub const AUTOSAVE_AFTER: f64 = 2.0;

/// A control-channel request the window must answer on its own thread.
pub struct ControlRequest {
    pub request: Value,
    pub reply: Sender<Value>,
}

/// How a request is answered (the desktop app passes the agent crate's `protocol::handle`).
pub type Handler = fn(&mut Session, &Value) -> Value;

pub struct App {
    pub session: Session,
    look: Look,
    editor: Editor,
    /// The editors of the panes without the focus, by pane id (they paint the tab each shows).
    pane_editors: std::collections::HashMap<u64, Editor>,
    palette: Option<Palette>,
    explorer: Explorer,
    backlinks: Backlinks,
    /// The search pane (left panel).
    pub search: panels::SearchPane,
    tags_pane: panels::TagsPane,
    bookmarks: bookmarks::BookmarksPane,
    /// The dictionary download's dialog, while it is open.
    download: Option<spelling::Download>,
    /// The page preview of a link.
    preview: preview::Preview,
    outgoing: shell::Outgoing,
    properties: panels::PropertiesPane,
    /// The graph view's picture and simulation (shown while `Session::graph_view` is set).
    pub graph: graph::GraphPane,
    /// The canvas board (shown while `Session::canvas` is set).
    /// The local graph of the right panel.
    side_graph: graph::GraphPane,
    pub board: canvas::CanvasPane,
    /// The settings window, while it is open.
    settings: Option<settings::Dialog>,
    /// A note waiting for the user to confirm its deletion.
    confirm_delete: Option<String>,
    /// A replace across the vault waiting for the user to confirm it.
    confirm_replace: Option<dialogs::ReplacePlan>,
    /// The Rename dialog, while it is open.
    rename: Option<Rename>,
    /// The vault picker, while it is open.
    picker: Option<dialogs::Picker>,
    /// The system's folder dialog, while it is open (it runs on its own thread: the window
    /// keeps answering the desktop meanwhile): the folder chosen comes back here.
    picking: Option<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>,
    /// The system's folder dialog, when the window has one (the desktop app sets it): the
    /// picker offers it first, its own folder browser stays for the rest (web, tests).
    pub pick_folder: Option<FolderDialog>,
    /// The link suggestions while a `[[` is being typed.
    suggest: suggest::Suggest,
    /// The vaults the picker offers first (`vault.recent`), read when it opens.
    recent: Vec<Value>,
    /// The Agent Control window, while it is open.
    agent_window: bool,
    /// The Local History window (File recovery), while it is open.
    history: Option<History>,
    /// Text a command copied, for the system clipboard at the next frame.
    copied: Option<String>,
    /// When the document was last changed from the window (for autosave), in egui time.
    last_edit: Option<f64>,
    now: f64,
    fonts_installed: bool,
    /// The full screen state last asked of the window.
    fullscreen: bool,
    /// Whether the window had the focus at the last frame (getting it back checks the vault
    /// for changes made by other programs).
    focused: bool,
    control: Option<(Receiver<ControlRequest>, Handler)>,
    /// The window has no system frame (the desktop app): the title bar draws the window's
    /// buttons, moves the window, and its edges resize it.
    pub frameless: bool,
    /// The window was handed to the window manager to move or resize it, with the button
    /// down: the release won't come (GNOME never sends it), so [`App::raw_input`] makes it.
    grabbed: bool,
    /// Which dialog's default button got the focus.
    dialog_focus: dialogs::DialogFocus,
    /// The title bar's buttons and tabs this frame (a press there doesn't move the window).
    title_taken: Vec<egui::Rect>,
    /// The title bar's place this frame, when it shows, and its room for tabs (left and right
    /// edges).
    title_rect: Option<egui::Rect>,
    title_room: Option<(f32, f32)>,
    /// The panes along the top whose tabs the title bar shows this frame: their id and their
    /// left and right edges.
    top_strips: Vec<(u64, f32, f32)>,
    /// What a dragged tab can land on in this frame.
    drops: tabs::Drops,
    /// Pyrite's icon for the title bar.
    icon: Option<egui::TextureHandle>,
    /// The vault switcher's list (`vault.recent`), read when the vault's files change.
    vault_list: Option<(u64, Vec<Value>)>,
    /// The help window (`workspace.openHelp`'s answer), while it is open.
    help: Option<Value>,
    /// The table picker (Insert Table…), while it is open.
    pub table_picker: Option<table_picker::TablePicker>,
}

/// Asks the system to choose a folder, starting at the given one; `None` when cancelled.
pub type FolderDialog = fn(Option<&std::path::Path>) -> Option<std::path::PathBuf>;

impl App {
    /// Tell the session the system's light or dark, which the "Adapt to system" scheme
    /// follows (the system says it at start and whenever it changes).
    fn follow_system_scheme(&mut self, ctx: &egui::Context) {
        let Some(theme) = ctx.input(|i| i.raw.system_theme) else { return };
        let system = match theme {
            egui::Theme::Dark => pyrite_engine::style::Scheme::Dark,
            egui::Theme::Light => pyrite_engine::style::Scheme::Light,
        };
        if system != self.session.appearance.system_scheme {
            self.run("appearance.setSystemScheme", json!({"scheme": system.name()}));
        }
    }

    pub fn new(session: Session) -> Self {
        let look = Look::new(std::sync::Arc::clone(session.appearance.theme()));
        let mut app = App {
            session,
            look,
            editor: Editor::default(),
            pane_editors: std::collections::HashMap::new(),
            palette: None,
            explorer: Explorer::default(),
            backlinks: Backlinks::default(),
            side_graph: graph::GraphPane::default(),
            search: panels::SearchPane::default(),
            tags_pane: panels::TagsPane::default(),
            bookmarks: bookmarks::BookmarksPane::default(),
            preview: preview::Preview::default(),
            download: None,
            outgoing: shell::Outgoing::default(),
            properties: panels::PropertiesPane::default(),
            graph: graph::GraphPane::default(),
            board: canvas::CanvasPane::default(),
            settings: None,
            pick_folder: None,
            confirm_delete: None,
            confirm_replace: None,
            rename: None,
            picker: None,
            picking: None,
            recent: Vec::new(),
            copied: None,
            agent_window: false,
            history: None,
            suggest: suggest::Suggest::default(),
            last_edit: None,
            now: 0.0,
            fonts_installed: false,
            fullscreen: false,
            focused: true,
            control: None,
            frameless: false,
            grabbed: false,
            dialog_focus: dialogs::DialogFocus::default(),
            title_taken: Vec::new(),
            title_rect: None,
            title_room: None,
            top_strips: Vec::new(),
            drops: tabs::Drops::default(),
            icon: None,
            vault_list: None,
            help: None,
            table_picker: None,
        };
        // The caret of a reopened note is brought into view.
        app.editor.reveal = true;
        app
    }

    /// The bundled fonts were installed before the first frame (the desktop app does this
    /// from eframe's creation context).
    pub fn fonts_installed(mut self) -> Self {
        self.fonts_installed = true;
        self.look.fonts_ready = true;
        self
    }

    pub fn with_control(mut self, rx: Receiver<ControlRequest>, handler: Handler) -> Self {
        self.control = Some((rx, handler));
        self
    }

    /// The status bar's parts, left to right, with a line between them: a note's word count
    /// and view (not for a graph, a canvas or an empty tab), then the last message, if any
    /// (the engine's fixed messages in the user's language, the others as they are).
    pub(crate) fn status_parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        let tab = &self.session.tab;
        if tab.graph_view.is_none() && tab.canvas.is_none() && !self.shows_empty_tab() {
            let words = tab.doc.word_count();
            parts.push(fill(trn("{n} word", "{n} words", words as u64), &[("n", &words)]));
            parts.push(
                match self.session.appearance.mode {
                    Mode::Source => tr("Source"),
                    Mode::LivePreview => tr("Live Preview"),
                    Mode::Reading => tr("Reading"),
                }
                .to_string(),
            );
        }
        if !self.session.status.trim().is_empty() {
            parts.push(tr(&self.session.status).to_string());
        }
        parts
    }

    /// Run a command; errors land in the status bar (`Session::run` already put them there).
    /// The commands that answer with a list to choose from open the window's view of it: the
    /// command palette, the Quick Switcher, the settings, the vault picker.
    pub fn run(&mut self, id: &str, params: Value) {
        // Rename without a new name (F2, the palette): ask for it, about the open note.
        if id == "file.rename" && params.get("to").is_none() {
            let from = params.get("from").and_then(Value::as_str).map(String::from).or_else(|| {
                let p = self.session.tab.path.as_deref()?;
                let root = self.session.vault_root.as_deref()?;
                Some(p.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
            });
            if let Some(from) = from {
                self.rename = Some(Rename::new(&from));
            }
            return;
        }
        // A dictionary to download: the dialog says what it means first. Agents give their own
        // consent (`acceptNetwork`) and don't come through here.
        if id == "spell.download" && params.get("acceptNetwork").is_none() {
            self.ask_download();
            return;
        }
        // Insert Table without a size (its shortcut, the palette, a menu): the picker asks for
        // it on a grid.
        if id == "table.insert" && params.get("rows").is_none() && params.get("columns").is_none() {
            if self.session.appearance.mode == Mode::Reading {
                self.session.status = tr("Reading view: switch to editing (Mod+E) to change the note.").into();
            } else if self.table_picker.is_none() {
                self.table_picker = Some(table_picker::TablePicker::new(None));
            }
            return;
        }
        // Reading view shows the note: the window doesn't change its text there (keys, menus,
        // the format bar), but a checkbox can still be ticked, as in Obsidian. Agents and the
        // command line run every command (they don't go through here).
        let edits = self.session.registry().get(id).is_some_and(|s| s.edits_note());
        if edits && self.session.appearance.mode == Mode::Reading && id != "format.toggleTask" {
            self.session.status = tr("Reading view: switch to editing (Mod+E) to change the note.").into();
            return;
        }
        let before = self.session.tab.dirty;
        let mutates = self.session.registry().get(id).is_some_and(|s| s.mutates);
        let result = self.session.run(id, &params);
        let ok = result.is_ok();
        if id == "link.preview"
            && let Ok(answer) = &result
        {
            let caret = self.editor.point_of(&self.session.tab.doc, self.session.tab.sel.focus);
            self.preview.show_at_caret(answer, caret);
        }
        // A new note: its name is selected in the inline title, typing replaces it.
        if ok && id == "file.new" && self.session.tab.path.is_some() {
            self.editor.edit_title = true;
        }
        // Each edit pushes the autosave back (it saves 2 s after the last one).
        if self.session.tab.dirty && (!before || mutates) {
            self.last_edit = Some(self.now);
        }
        // Opening a note from anywhere shows it: the global graph steps aside (a local graph
        // stays and moves to the note).
        let loads = self.session.registry().get(id).is_some_and(|s| s.loads);
        if ok && loads && self.session.tab.graph_view.as_ref().is_some_and(|v| !v.local) {
            let _ = self.session.run("graph.close", &json!({}));
        }
        if ok {
            match id {
                "file.copyUrl" | "file.copyPath" | "file.copySystemPath" => {
                    self.copied = result.as_ref().ok().and_then(|r| r.get("text")?.as_str().map(String::from));
                }
                "workspace.commandPalette" => self.palette = Some(Palette::default()),
                "workspace.showSearch" => self.search.focus(),
                "tools.agentControl" => self.agent_window = true,
                "recovery.list" => self.history = result.as_ref().ok().map(History::new),
                "nav.quickSwitcher" => self.open_switcher(),
                "workspace.openSettings" => self.settings = Some(settings::Dialog::default()),
                "workspace.openHelp" => self.help = result.as_ref().ok().cloned(),
                "appearance.snippetsFolder" => self.show_folder(result.as_ref().ok()),
                "canvas.addMedia" if params.get("file").is_none() => {
                    let items = result.as_ref().ok().map(media_list).unwrap_or_default();
                    self.choose_media(items, json!({}));
                }
                "vault.browse" | "vault.recent" => {
                    self.browse(params.get("path").and_then(Value::as_str).map(String::from))
                }
                "tools.insertTemplate" if params.get("name").is_none() => {
                    let items = result
                        .ok()
                        .and_then(|r| r.get("templates").and_then(Value::as_array).cloned())
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|t| t.as_str().map(String::from))
                        .collect();
                    let choices = Choices {
                        command: "tools.insertTemplate",
                        param: "name",
                        hint: "Type a template name…",
                        items,
                        base: json!({}),
                        folders: false,
                    };
                    self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
                }
                _ => {}
            }
        }
    }

    /// Save the open note if it has unsaved changes and a file (autosave, and on exit).
    pub fn save_now(&mut self) {
        if self.session.tab.dirty && self.session.tab.path.is_some() {
            self.run("file.save", json!({}));
        }
        self.last_edit = None;
    }

    /// Closing the window: save the open note. If it changed outside Pyrite meanwhile, both
    /// versions are kept (mine goes to a "conflict" copy next to it): closing never asks and
    /// never loses either.
    pub fn save_on_exit(&mut self) {
        self.save_now();
        if self.session.disk.conflict.is_some() {
            self.run("file.resolveConflict", json!({"keep": "both"}));
        }
        // The tabs come back with their carets.
        self.session.save_workspace();
    }

    /// Back in the window: catch up with what other programs did to the open notes and the
    /// vault (`vault.refresh`).
    fn check_outside_changes(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused && (self.session.vault_root.is_some() || self.session.tab.path.is_some()) {
            let _ = self.session.run("vault.refresh", &json!({}));
        }
        self.focused = focused;
    }

    /// Autosave once typing has paused for [`AUTOSAVE_AFTER`] seconds.
    fn autosave(&mut self, ctx: &egui::Context) {
        let Some(t) = self.last_edit else { return };
        // A conflict waits for the user's choice.
        if !self.session.tab.dirty || self.session.tab.path.is_none() || self.session.disk.conflict.is_some() {
            return;
        }
        let waited = self.now - t;
        if waited >= AUTOSAVE_AFTER {
            self.save_now();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(AUTOSAVE_AFTER - waited));
        }
    }

    fn panel_ask(&mut self, ask: Ask) {
        match ask {
            Ask::Open(path) => self.run("file.open", json!({"path": path})),
            Ask::OpenInNewTab(path) => self.run("file.open", json!({"path": path, "newTab": true})),
            Ask::OpenVault => self.browse(None),
            Ask::NewNote(folder) => self.run("file.new", json!({"folder": folder})),
            Ask::NewFolder(parent) => {
                let name = tr("New folder");
                let path = if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") };
                self.ask_params("vault.newFolder", &json!({"path": path}).to_string());
            }
            Ask::Rename(path) => self.rename = Some(Rename::new(&path)),
            Ask::Delete(path) => self.confirm_delete = Some(path),
            Ask::Replace(query, with) => self.ask_replace(query, with),
            Ask::Move(path) => self.ask_move(path),
            Ask::Run(id, params) => self.run(id, params),
            Ask::Form(id, params) => self.ask_params(id, &params),
            Ask::Caret(block) => {
                self.run(
                    "select.set",
                    json!({"anchor": {"block": block, "off": 0}, "focus": {"block": block, "off": 0}}),
                );
            }
            Ask::Find(path, block) => self.find(&path, block),
        }
        self.editor.reveal = true;
    }

    /// Open `path` (unless it is the open note) and select the search's first hit on line
    /// `block`, or put the caret at the line's start.
    fn find(&mut self, path: &str, block: usize) {
        let active = self
            .session
            .tab
            .path
            .as_ref()
            .and_then(|p| pyrite_engine::vault::note_path(&self.session, p))
            .is_some_and(|n| n.as_str() == path);
        if !active {
            self.run("file.open", json!({"path": path}));
        }
        let q = pyrite_engine::query::Query::parse(&self.session.search_query, false);
        let line = self.session.tab.doc.block(block).map(|b| b.text.clone()).unwrap_or_default();
        let (a, b) = q.hits(&line).first().copied().unwrap_or((0, 0));
        self.run("select.set", json!({"anchor": {"block": block, "off": a}, "focus": {"block": block, "off": b}}));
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

    /// The input of the next frame, before egui reads it (the desktop app's
    /// `raw_input_hook`): after the window manager took the pointer to move or resize the
    /// window, the button is released where the pointer is. Without it, egui believes the
    /// button still down and reads each click after as the end of the one before (owner's bug,
    /// 2026-11-03: a click on a tab acted on the tab clicked before).
    pub fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !std::mem::take(&mut self.grabbed) {
            return;
        }
        let (down, pos) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
        let released = raw.events.iter().any(|e| {
            matches!(e, egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: false, .. })
        });
        if let (true, false, Some(pos)) = (down, released, pos) {
            raw.events.insert(
                0,
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: ctx.input(|i| i.modifiers),
                },
            );
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Fonts installed now are usable from the next frame on.
        if self.fonts_installed {
            self.look.fonts_ready = true;
        } else {
            look::install_fonts(&ctx);
            self.fonts_installed = true;
            ctx.request_repaint();
        }
        if self.look.fonts_ready {
            let settings = &self.session.appearance.settings;
            let wanted: Vec<&str> = FontRole::ALL
                .iter()
                .filter_map(|r| settings.font(*r))
                .filter(|f| !pyrite_engine::system_fonts::BUNDLED.contains(f))
                .collect();
            self.look.sync_fonts(&ctx, &wanted);
        }
        self.look.watch_atlas(&ctx);
        self.now = ctx.input(|i| i.time);
        self.check_outside_changes(&ctx);
        self.autosave(&ctx);
        // Files dropped on the window become attachments, embedded at the caret.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
        });
        for path in dropped {
            if self.session.vault_root.is_some() && !self.shows_empty_tab() && self.session.tab.graph_view.is_none() {
                self.run("file.addAttachment", json!({"source": path}));
                self.editor.reveal = true;
            }
        }
        self.follow_system_scheme(&ctx);
        self.look.sync(self.session.appearance.theme());
        self.look.apply_visuals(&ctx);
        // Full screen follows the session (F11, `workspace.toggleFullscreen`); Focus Mode shows
        // only the note.
        if self.session.workspace.fullscreen != self.fullscreen {
            self.fullscreen = self.session.workspace.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        let focus = self.session.focus_mode();
        self.editor.dim = focus && self.session.options.focus_dim;
        self.editor.typewriter = focus && self.session.options.focus_typewriter;
        // A text field of a panel (search, properties) takes the keys it has focus for.
        let field = ctx.egui_wants_keyboard_input();
        if self.palette.is_none()
            && self.settings.is_none()
            && self.confirm_delete.is_none()
            && self.confirm_replace.is_none()
            && self.download.is_none()
            && self.rename.is_none()
            && self.session.disk.conflict.is_none()
            && self.picker.is_none()
            && self.help.is_none()
            && self.table_picker.is_none()
            && !field
        {
            self.keyboard(&ctx);
        }
        self.window_request(&ctx);
        self.resize_edges(&ctx);

        let titlebar = self.look.style(&[titlebar::TITLEBAR]);
        let toolbar = self.look.style(&[Node::new("toolbar")]);
        let status = self.look.style(&[Node::new("statusbar")]);
        let app = self.look.style(&[]);
        // Panels: background, padding and radius from their node; their borders are painted
        // over the panel once it is placed. `display: none` removes the panel.
        let borders = |ctx: &egui::Context, r: &egui::Response, s: &pyrite_engine::style::ComputedStyle| {
            look::paint_borders(&ctx.layer_painter(r.layer_id), r.rect, s);
        };
        // The title bar's place, across the window; it is drawn once the panes are, so that
        // the tabs of those along the top go in it, over them.
        self.top_strips.clear();
        self.drops = tabs::Drops::default();
        self.title_room = None;
        self.title_rect = None;
        if !titlebar.hidden && !focus {
            let h = self.titlebar_height();
            let r = egui::Panel::top("titlebar")
                .show_separator_line(false)
                .resizable(false)
                .exact_size(h)
                .frame(egui::Frame::NONE.fill(color(titlebar.background)))
                .show(ui, |ui| ui.max_rect());
            borders(&ctx, &r.response, &titlebar);
            self.title_room = Some(self.title_room(r.inner));
            self.title_rect = Some(r.inner);
        }
        if !status.hidden && !focus {
            let r =
                egui::Panel::bottom("status").show_separator_line(false).frame(look::frame(&status)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (c, f) = (color(status.color), self.look.font(&status));
                        for (i, part) in self.status_parts().into_iter().enumerate() {
                            if i > 0 {
                                ui.separator();
                            }
                            ui.label(egui::RichText::new(part).color(c).font(f.clone()));
                        }
                        if self.session.appearance.hints {
                            self.hints(ui);
                        }
                    });
                });
            borders(&ctx, &r.response, &status);
        }
        let explorer = self.look.style(&[shell::EXPLORER]);
        let backlinks = self.look.style(&[shell::BACKLINKS]);
        let layout = self.session.workspace;
        let mut ask = None;
        // The ribbon, under the left panel's toggle; it stays when the panel is collapsed.
        if !toolbar.hidden && !focus {
            let w = self.ribbon_width();
            let r = egui::Panel::left("toolbar")
                .show_separator_line(false)
                .resizable(false)
                .exact_size(w)
                .frame(look::frame(&toolbar))
                .show(ui, |ui| self.toolbar(ui));
            borders(&ctx, &r.response, &toolbar);
        }
        if layout.left_sidebar && !explorer.hidden && !focus {
            let r = egui::Panel::left("files")
                .show_separator_line(false)
                .resizable(true)
                .default_size(230.0)
                .min_size(140.0)
                .frame(look::frame(&explorer))
                .show(ui, |ui| {
                    // At the bottom: the vault switcher, Help, Settings.
                    egui::Panel::bottom("files-footer")
                        .show_separator_line(false)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin { top: 6, ..Default::default() }))
                        .show(ui, |ui| self.left_footer(ui));
                    let switch = panels::left_switcher(ui, &mut self.look, &self.session);
                    let view = match self.session.workspace.left_view {
                        pyrite_engine::LeftView::Files => self.explorer.show(ui, &mut self.look, &mut self.session),
                        pyrite_engine::LeftView::Search => self.search.show(ui, &mut self.look, &mut self.session),
                        pyrite_engine::LeftView::Tags => self.tags_pane.show(ui, &mut self.look, &mut self.session),
                        pyrite_engine::LeftView::Bookmarks => {
                            self.bookmarks.show(ui, &mut self.look, &mut self.session)
                        }
                    };
                    switch.or(view)
                });
            borders(&ctx, &r.response, &explorer);
            ask = r.inner;
        }
        let mut side_ask = None;
        let current = self.explorer.current().map(str::to_string);
        if layout.right_sidebar && !backlinks.hidden && !focus {
            let r = egui::Panel::right("backlinks")
                .show_separator_line(false)
                .resizable(true)
                .default_size(220.0)
                .min_size(140.0)
                .frame(look::frame(&backlinks))
                .show(ui, |ui| {
                    let switch = panels::right_switcher(ui, &mut self.look, &self.session);
                    let view = match self.session.workspace.right_view {
                        pyrite_engine::RightView::Backlinks => {
                            self.backlinks.show(ui, &mut self.look, &mut self.session, current.as_deref())
                        }
                        pyrite_engine::RightView::Outline => panels::outline(ui, &mut self.look, &self.session),
                        pyrite_engine::RightView::Properties => self.properties.show(ui, &mut self.look, &self.session),
                        pyrite_engine::RightView::Outgoing => {
                            self.outgoing.show(ui, &mut self.look, &mut self.session, current.as_deref())
                        }
                        pyrite_engine::RightView::LocalGraph => {
                            side_ask = self.side_graph.show_side(ui, &mut self.look, &self.session);
                            None
                        }
                    };
                    switch.or(view)
                });
            borders(&ctx, &r.response, &backlinks);
            ask = ask.or(r.inner);
        }
        if let Some(ask) = ask {
            self.panel_ask(ask);
        }
        if let Some(ask) = side_ask {
            self.graph_ask(ask);
        }
        let mut tab_ask = None;
        let mut empty_ask = None;
        let mut graph_ask = None;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(color(app.background))).show(ui, |ui| {
            if focus {
                // Focus Mode: only the note, no tab bar.
                (graph_ask, empty_ask) = self.active_pane(ui, &ctx);
            } else {
                let layout = self.session.panes().clone();
                let mut asks = PaneAsks::default();
                self.pane_node(ui, &ctx, &layout, &layout.root, &[], true, &mut asks);
                self.pane_editors.retain(|id, _| layout.panes().iter().any(|p| p.id == *id && p.id != layout.focus));
                (tab_ask, graph_ask, empty_ask) = (asks.tab, asks.graph, asks.empty);
                if let Some((split, sizes)) = asks.resize {
                    self.run("workspace.resizeSplit", json!({"split": split, "sizes": sizes}));
                }
                if let Some(i) = asks.focus.and_then(|tab| self.session.tab_index(tab)) {
                    self.run("workspace.goToTab", json!({"index": i}));
                }
            }
        });
        if let Some(rect) = self.title_rect {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt("titlebar"), |ui| self.titlebar(ui));
        }
        self.refresh_suggestions();
        self.suggestions(&ctx);
        if let Some(ask) = tab_ask {
            self.tab_ask(ask);
        }
        if let Some(id) = empty_ask {
            self.run(id, json!({}));
        }
        if let Some(ask) = graph_ask {
            self.graph_ask(ask);
        }
        self.tab_drop(&ctx);
        if let Some((target, new_tab)) = self.preview.frame(&ctx, &mut self.look, &mut self.session, self.now) {
            self.run("link.followLink", json!({"target": target, "newTab": new_tab}));
        }

        self.palette(&ctx);
        self.settings_window(&ctx);
        self.help_window(&ctx);
        self.confirm_delete(&ctx);
        self.confirm_replace(&ctx);
        self.download_dialog(&ctx);
        self.rename_dialog(&ctx);
        self.conflict(&ctx);
        self.picker(&ctx);
        self.agent_control(&ctx);
        self.local_history(&ctx);
        self.table_picker(&ctx);
        if let Some(text) = self.copied.take() {
            ctx.copy_text(text);
        }
        self.look.atlas_used(&ctx);
    }

    /// Open in the file manager the folder a command named (the engine only names it).
    fn show_folder(&mut self, result: Option<&Value>) {
        let Some(path) = result.and_then(|r| r.get("path")?.as_str()) else { return };
        if let Err(e) = pyrite_engine::desktop::open_folder(std::path::Path::new(path)) {
            self.session.status = e.to_string();
        }
    }

    /// Run what the canvas board asked for.
    fn canvas_ask(&mut self, ctx: &egui::Context, ask: canvas::CanvasAsk) {
        match ask {
            canvas::CanvasAsk::Run(id, params) => self.run(id, params),
            canvas::CanvasAsk::AddAndEdit(x, y) => {
                let r = self.session.run("canvas.addCard", &json!({"x": x, "y": y}));
                if let Some(id) = r.ok().and_then(|r| r.get("id").and_then(Value::as_str).map(String::from)) {
                    self.board.start_edit(id, String::new());
                }
            }
            canvas::CanvasAsk::Open(file) => self.run("file.open", json!({"path": file, "newTab": true})),
            canvas::CanvasAsk::Url(url) => {
                let url = if url.contains("://") { url } else { format!("https://{url}") };
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            canvas::CanvasAsk::PickMedia(x, y) => {
                let items = self.session.run("canvas.addMedia", &json!({})).ok().as_ref().map(media_list);
                self.choose_media(items.unwrap_or_default(), json!({"x": x, "y": y}));
            }
            canvas::CanvasAsk::PickNote(x, y) => {
                let items = self
                    .session
                    .run("nav.quickSwitcher", &json!({}))
                    .ok()
                    .and_then(|r| r.get("notes").and_then(Value::as_array).cloned())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|n| n.as_str().map(String::from))
                    .collect();
                let choices = Choices {
                    command: "canvas.addNote",
                    param: "file",
                    hint: "Choose a note to add…",
                    items,
                    base: json!({"x": x, "y": y}),
                    folders: false,
                };
                self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
            }
        }
    }

    /// Run what the graph view asked for.
    fn graph_ask(&mut self, ask: graph::GraphAsk) {
        match ask {
            graph::GraphAsk::Open(path, new_tab) => self.run("file.open", json!({"path": path, "newTab": new_tab})),
            graph::GraphAsk::Follow(target) => self.run("link.followLink", json!({"target": target})),
            graph::GraphAsk::Run(id, params) => self.run(id, params),
            graph::GraphAsk::Note(ask, path) => self.panel_ask(Ask::from_note(ask, path)),
            graph::GraphAsk::OpenVault => self.browse(None),
        }
    }

    /// A tab being dragged: what it would land on lights up, its name follows the pointer, and
    /// letting go moves it.
    fn tab_drop(&mut self, ctx: &egui::Context) {
        let Some((id, title)) = self.drops.dragging.clone() else { return };
        let Some(pos) = ctx.pointer_latest_pos() else { return };
        let from = self.session.panes().pane_of(id).cloned();
        let alone = |pane: u64| from.as_ref().is_some_and(|p| p.id == pane && p.tabs.len() == 1);
        // Beside itself, a pane's only tab has nowhere to go.
        let target = self.drops.target(pos).filter(|(at, _)| !matches!(at, tabs::DropAt::Beside(p, _) if alone(*p)));
        if self.drops.released {
            let Some(index) = self.session.tab_index(id) else { return };
            match target {
                Some((tabs::DropAt::Into(pane, at), _)) => {
                    self.run("workspace.moveTab", json!({"index": index, "pane": pane, "at": at}));
                }
                Some((tabs::DropAt::Beside(pane, side), _)) => {
                    self.run("workspace.moveTab", json!({"index": index, "pane": pane, "side": side}));
                }
                None => {}
            }
            self.editor.reset_goal();
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("tab-drag")));
        let visuals = ctx.global_style().visuals.clone();
        if let Some((_, r)) = target {
            painter.rect_filled(r, 2.0, visuals.selection.bg_fill.gamma_multiply(0.45));
        }
        let style = self.look.style(&[tabs::TABBAR, Node::with("tab", &["is-active"])]);
        let galley = painter.layout_no_wrap(title, self.look.font(&style), color(style.color));
        let at = pos + egui::vec2(12.0, 8.0);
        let back = egui::Rect::from_min_size(at, galley.size()).expand(5.0);
        painter.rect_filled(back, 4.0, visuals.window_fill);
        painter.galley(at, galley, color(style.color));
    }

    /// Run what the tab bar asked for.
    fn tab_ask(&mut self, ask: TabAsk) {
        match ask {
            TabAsk::Activate(i) => self.run("workspace.goToTab", json!({"index": i})),
            TabAsk::Close(i) => self.run("workspace.closeTab", json!({"index": i})),
            TabAsk::CloseOthers(i) => self.run("workspace.closeOtherTabs", json!({"index": i})),
            TabAsk::New => self.run("workspace.newTab", json!({})),
            TabAsk::Then(i, id) => {
                self.run("workspace.goToTab", json!({"index": i}));
                self.run(id, json!({}));
            }
        }
        self.editor.reset_goal();
    }

    /// Run what the mouse asked for in the editor.
    fn act(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            // The clipboard rows of the context menu use the system clipboard, like the keys.
            Action::Run("edit.paste", _) => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            Action::Run(id @ ("edit.copy" | "edit.cut"), _) => {
                if let Ok(r) = self.session.run(id, &json!({}))
                    && let Some(text) = r.get("text").and_then(Value::as_str)
                {
                    self.copied = Some(text.to_string());
                }
                if id == "edit.cut" {
                    self.last_edit = Some(self.now);
                }
            }
            Action::Run(id, params) => self.run(id, params),
            Action::Rename(name) => {
                if let Some(c) = pyrite_engine::model::forbidden_name_char(&name) {
                    self.session.status = fill(tr("A note's name can't contain {c}."), &[("c", &c)]);
                } else if let Some(path) = self.session.tab.path.clone() {
                    let to = path.with_file_name(format!("{name}.md"));
                    self.run("file.rename", json!({"to": to}));
                }
            }
            // Only a pane without the focus asks for it (see `pane`).
            Action::ReplaceWord(word, with) => {
                self.run("select.set", json!({"anchor": word.anchor, "focus": word.focus}));
                self.run("text.insert", json!({"text": with}));
            }
            Action::Focus => {}
            Action::Select(sel) => {
                // A click on the syntax between a table's cells lands in a cell.
                let snapped = (sel.is_collapsed() && self.session.appearance.mode == Mode::LivePreview)
                    .then(|| pyrite_engine::cmd::table::snap(&self.session, sel.focus))
                    .flatten();
                let (anchor, focus) = snapped.map_or((sel.anchor, sel.focus), |p| (p, p));
                self.run("select.set", json!({"anchor": anchor, "focus": focus}));
            }
            Action::ToggleTask(block) => self.run("format.toggleTask", json!({"block": block})),
            Action::OpenNote(path, new_tab) => self.run("file.open", json!({"path": path, "newTab": new_tab})),
            Action::FollowLink(at, new_tab) => {
                if let Ok(r) = self.session.run("link.followLink", &json!({"at": at, "newTab": new_tab}))
                    && let Some(url) = r.get("external").and_then(Value::as_str)
                {
                    // Opening a browser is the window's job; the engine only names the URL.
                    let url = if url.starts_with("www.") { format!("https://{url}") } else { url.to_string() };
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
            }
        }
    }
}

/// A stroke in the theme's text colour (icons and separators).
pub fn stroke(c: Color32) -> Stroke {
    Stroke::new(1.6, c)
}

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
