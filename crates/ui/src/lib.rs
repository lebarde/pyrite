//! L6: the user interface. Thin by rule: it reads [`Session`] state and runs commands by id; it
//! holds no document logic. Every colour, font and spacing comes from the session's CSS theme
//! through [`look::Look`]; icons are drawn in code.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod app_icon;
pub mod bars;
pub mod canvas;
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
pub mod settings;
pub mod shell;
pub mod suggest;
pub mod tabs;
pub mod titlebar;

use std::sync::mpsc::{Receiver, Sender};

use egui::{Align2, Color32, FontId, Key, Modifiers, Sense, Stroke, vec2};
use pyrite_engine::Session;
use pyrite_engine::render::Mode;
use pyrite_engine::style::{Node, State};
use serde_json::{Value, json};

use crate::editor::{Action, Editor};
use crate::look::{Look, color};
use crate::shell::{Ask, Backlinks, Explorer};
use crate::tabs::TabAsk;

/// Seconds without typing before a note with a file is saved (Obsidian saves as you type).
pub const AUTOSAVE_AFTER: f64 = 2.0;

/// The files of `canvas.addMedia`'s answer.
fn media_list(r: &Value) -> Vec<String> {
    r.get("media")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(String::from))
        .collect()
}

/// A control-channel request the window must answer on its own thread.
pub struct ControlRequest {
    pub request: Value,
    pub reply: Sender<Value>,
}

/// How a request is answered (the desktop app passes the agent crate's `protocol::handle`).
pub type Handler = fn(&mut Session, &Value) -> Value;

/// Rows Page Up / Page Down move in the command palette.
const PALETTE_PAGE: usize = 8;

/// The command palette's state while it is open.
#[derive(Default)]
struct Palette {
    /// The Quick Switcher (notes) instead of the commands.
    notes: bool,
    /// The notes matching `query`, read once per query.
    found: Option<(String, Vec<String>)>,
    query: String,
    selected: usize,
    /// Scroll the selected row into view at the next frame.
    reveal: bool,
    /// A command that needs parameters: its id and the form being filled.
    params: Option<(&'static str, Vec<params::Field>)>,
    /// The form's first field took the keyboard.
    form_focused: bool,
    error: Option<String>,
    /// A list to choose from instead of the commands (the templates of Insert Template).
    choices: Option<Choices>,
}

/// What a command answered with a list: choosing an item runs `command` with `{param: item}`
/// added to `base`.
struct Choices {
    command: &'static str,
    param: &'static str,
    hint: &'static str,
    items: Vec<String>,
    base: Value,
    /// Items are folders: show each whole (`""` is the vault's root), not as a name in a folder.
    folders: bool,
}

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
    outgoing: shell::Outgoing,
    properties: panels::PropertiesPane,
    /// The graph view's picture and simulation (shown while `Session::graph_view` is set).
    pub graph: graph::GraphPane,
    /// The canvas board (shown while `Session::canvas` is set).
    pub board: canvas::CanvasPane,
    /// The settings window, while it is open.
    settings: Option<settings::Dialog>,
    /// A note waiting for the user to confirm its deletion.
    confirm_delete: Option<String>,
    /// The Rename dialog, while it is open.
    rename: Option<Rename>,
    /// The vault picker: the last `vault.browse` answer, or its error.
    picker: Option<Result<Value, String>>,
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
    /// The title bar's place this frame, when it shows, and its room for tabs (left and right
    /// edges).
    title_rect: Option<egui::Rect>,
    title_room: Option<(f32, f32)>,
    /// The panes along the top whose tabs the title bar shows this frame: their id and their
    /// left and right edges.
    top_strips: Vec<(u64, f32, f32)>,
    /// Pyrite's icon for the title bar.
    icon: Option<egui::TextureHandle>,
    /// The vault switcher's list (`vault.recent`), read when the vault's files change.
    vault_list: Option<(u64, Vec<Value>)>,
    /// The help window (`workspace.openHelp`'s answer), while it is open.
    help: Option<Value>,
}

/// What the panes asked for while they were drawn.
#[derive(Default)]
struct PaneAsks {
    tab: Option<TabAsk>,
    graph: Option<graph::GraphAsk>,
    empty: Option<&'static str>,
    /// A pane without the focus was clicked: the tab it shows.
    focus: Option<u64>,
    /// The line between two panes was dragged: the split (its path) and its new sizes.
    resize: Option<(Vec<usize>, Vec<f64>)>,
}

/// The Rename dialog: what is renamed (vault path), its folder (`dir/`), its name without
/// its extension, the extension kept (`.md`), and the name being typed.
struct Rename {
    from: String,
    folder: String,
    name: String,
    ext: String,
    new_name: String,
    focused: bool,
    error: Option<String>,
}

impl Rename {
    fn new(from: &str) -> Rename {
        let (folder, file) = match from.rsplit_once('/') {
            Some((dir, file)) => (format!("{dir}/"), file),
            None => (String::new(), from),
        };
        let (name, ext) = match file.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && matches!(ext, "md" | "canvas") => (stem, format!(".{ext}")),
            _ => (file, String::new()),
        };
        Rename {
            from: from.to_string(),
            folder,
            name: name.to_string(),
            ext,
            new_name: name.to_string(),
            focused: false,
            error: None,
        }
    }
}

/// The Local History window's state: the note, its snapshots (id, time, size), the one
/// chosen and its text.
struct History {
    path: String,
    snapshots: Vec<(u64, String, u64)>,
    selected: Option<u64>,
    preview: Option<(u64, String)>,
}

impl History {
    fn new(r: &Value) -> History {
        let snapshots: Vec<(u64, String, u64)> = r
            .get("snapshots")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some((s.get("id")?.as_u64()?, s.get("time")?.as_str()?.to_string(), s.get("size")?.as_u64()?))
            })
            .collect();
        History {
            path: r.get("path").and_then(Value::as_str).unwrap_or_default().to_string(),
            selected: snapshots.first().map(|s| s.0),
            snapshots,
            preview: None,
        }
    }
}

/// Asks the system to choose a folder, starting at the given one; `None` when cancelled.
pub type FolderDialog = fn(Option<&std::path::Path>) -> Option<std::path::PathBuf>;

impl App {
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
            search: panels::SearchPane::default(),
            tags_pane: panels::TagsPane::default(),
            outgoing: shell::Outgoing::default(),
            properties: panels::PropertiesPane::default(),
            graph: graph::GraphPane::default(),
            board: canvas::CanvasPane::default(),
            settings: None,
            pick_folder: None,
            confirm_delete: None,
            rename: None,
            picker: None,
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
            title_rect: None,
            title_room: None,
            top_strips: Vec::new(),
            icon: None,
            vault_list: None,
            help: None,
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
        let before = self.session.tab.dirty;
        let mutates = self.session.registry().get(id).is_some_and(|s| s.mutates);
        let result = self.session.run(id, &params);
        let ok = result.is_ok();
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

    /// The open note changed on disk while it had unsaved edits: which version to keep.
    fn conflict(&mut self, ctx: &egui::Context) {
        let Some(path) = self.session.disk.conflict.clone() else { return };
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("This note").to_string();
        let mut keep = None;
        egui::Window::new("Note changed outside Pyrite")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                ui.label(format!("“{name}” was changed by another program while you were editing it here."));
                ui.label("Which version do you want to keep?");
                ui.horizontal(|ui| {
                    if ui.button("Keep both").on_hover_text("Yours goes to a new note named “(conflict …)”").clicked()
                    {
                        keep = Some("both");
                    }
                    if ui.button("Keep mine").on_hover_text("Write your version over the other one").clicked() {
                        keep = Some("mine");
                    }
                    if ui.button("Keep the other").on_hover_text("Your unsaved edits are dropped").clicked() {
                        keep = Some("disk");
                    }
                });
            });
        if let Some(keep) = keep {
            self.run("file.resolveConflict", json!({"keep": keep}));
            self.last_edit = None;
        }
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

    /// Open the palette as the Quick Switcher, or asking for a command's parameters.
    fn open_switcher(&mut self) {
        self.palette = Some(Palette { notes: true, ..Palette::default() });
    }

    fn ask_params(&mut self, id: &'static str, json: &str) {
        let form = self.form(id, json);
        self.palette = Some(Palette { params: Some((id, form)), ..Palette::default() });
    }

    /// The parameter form of a command, filled from `json`.
    fn form(&self, id: &str, json: &str) -> Vec<params::Field> {
        let shape = self.session.registry().get(id).and_then(|s| s.shape.clone()).unwrap_or_default();
        params::form(&shape, &serde_json::from_str(json).unwrap_or(Value::Null))
    }

    fn panel_ask(&mut self, ask: Ask) {
        match ask {
            Ask::Open(path) => self.run("file.open", json!({"path": path})),
            Ask::OpenInNewTab(path) => self.run("file.open", json!({"path": path, "newTab": true})),
            Ask::OpenVault => self.browse(None),
            Ask::NewNote(folder) => self.run("file.new", json!({"folder": folder})),
            Ask::NewFolder(parent) => {
                let path = if parent.is_empty() { "New folder".to_string() } else { format!("{parent}/New folder") };
                self.ask_params("vault.newFolder", &json!({"path": path}).to_string());
            }
            Ask::Rename(path) => self.rename = Some(Rename::new(&path)),
            Ask::Delete(path) => self.confirm_delete = Some(path),
            Ask::Move(path) => self.ask_move(path),
            Ask::Run(id, params) => self.run(id, params),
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

    /// The Agent Control window: the channel agents reach this window on, and their last
    /// requests (`tools.agentControl`, read again each frame while it shows).
    /// Rename a note or folder: its name now (greyed), and the new name, selected whole so
    /// typing replaces it.
    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.rename.take() else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut go = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        egui::Window::new("Rename").collapsible(false).resizable(false).anchor(Align2::CENTER_TOP, [0.0, 80.0]).show(
            ctx,
            |ui| {
                egui::Grid::new("rename").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Current name");
                    let mut current = r.name.clone();
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut current).desired_width(300.0));
                    ui.end_row();
                    ui.label("New name");
                    let out = egui::TextEdit::singleline(&mut r.new_name).desired_width(300.0).show(ui);
                    // A character a name can't hold never enters the field.
                    if out.response.changed()
                        && let Some(c) = pyrite_engine::model::forbidden_name_char(&r.new_name)
                    {
                        r.new_name
                            .retain(|c| !pyrite_engine::model::FORBIDDEN_NAME_CHARS.contains(&c) && !c.is_control());
                        r.error = Some(format!("A name can't contain {c} (nor / \\ : * ? \" < > |)."));
                    }
                    if !r.focused {
                        r.focused = true;
                        out.response.request_focus();
                        let mut state = out.state;
                        let end = egui::text::CCursor::new(r.new_name.chars().count());
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                        state.store(ui.ctx(), out.response.id);
                    }
                    ui.end_row();
                });
                if let Some(e) = &r.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            },
        );
        if go {
            let name = r.new_name.trim();
            if name.is_empty() {
                r.error = Some("A name can't be empty.".into());
            } else if name == r.name {
                close = true;
            } else {
                let to = format!("{}{name}{}", r.folder, r.ext);
                match self.session.run("file.rename", &json!({"from": r.from, "to": to})) {
                    Ok(_) => close = true,
                    Err(e) => r.error = Some(e.to_string()),
                }
            }
        }
        if !close {
            self.rename = Some(r);
        }
    }

    /// A note's snapshots: pick one on the left, read it on the right, put it back.
    fn local_history(&mut self, ctx: &egui::Context) {
        let Some(mut h) = self.history.take() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if h.preview.as_ref().map(|(id, _)| *id) != h.selected {
            h.preview = h.selected.map(|id| {
                let text = self
                    .session
                    .run("recovery.show", &json!({"id": id, "path": h.path}))
                    .ok()
                    .and_then(|r| r.get("text").and_then(Value::as_str).map(String::from))
                    .unwrap_or_default();
                (id, text)
            });
        }
        let mut restore = None;
        let name = std::path::Path::new(&h.path).file_stem().and_then(|n| n.to_str()).unwrap_or("").to_string();
        egui::Window::new(format!("Local history · {name}"))
            .open(&mut open)
            .collapsible(false)
            .default_size([680.0, 420.0])
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                if h.snapshots.is_empty() {
                    ui.label("No snapshot of this note yet: one is taken when it is saved.");
                    return;
                }
                ui.horizontal_top(|ui| {
                    egui::ScrollArea::vertical().id_salt("snapshots").max_width(190.0).show(ui, |ui| {
                        for (id, time, size) in &h.snapshots {
                            let label = format!("{time}  ·  {size} B");
                            if ui.selectable_label(h.selected == Some(*id), label).clicked() {
                                h.selected = Some(*id);
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical().id_salt("snapshot-text").max_height(340.0).show(ui, |ui| {
                            let text = h.preview.as_ref().map_or("", |(_, t)| t.as_str());
                            ui.add(egui::Label::new(egui::RichText::new(text).monospace()).wrap());
                        });
                        ui.separator();
                        if ui.button("Restore this version").on_hover_text("Undo takes it back").clicked() {
                            restore = h.selected;
                        }
                    });
                });
            });
        if let Some(id) = restore {
            let path = h.path.clone();
            let here = self.session.tab.path.as_ref().is_some_and(|p| p.to_string_lossy() == path);
            if !here {
                self.run("file.open", json!({"path": path}));
            }
            self.run("recovery.restore", json!({"id": id}));
            self.editor.reveal = true;
            open = false;
        }
        if open {
            self.history = Some(h);
        }
    }

    fn agent_control(&mut self, ctx: &egui::Context) {
        if !self.agent_window {
            return;
        }
        let info = self.session.run("tools.agentControl", &json!({})).unwrap_or_default();
        let at = |k: &str| info.get(k).cloned().unwrap_or(Value::Null);
        let mut open = !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut clear = false;
        egui::Window::new("Agent control")
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                match at("channel").as_object() {
                    Some(c) => {
                        let kind = c.get("kind").and_then(Value::as_str).unwrap_or("");
                        let port = c
                            .get("port")
                            .and_then(Value::as_u64)
                            .map(|p| format!(" on 127.0.0.1:{p}"))
                            .unwrap_or_default();
                        ui.label(format!("Listening: {kind}{port}"));
                        if let Some(k) = c.get("keyFile").and_then(Value::as_str) {
                            ui.label(egui::RichText::new(format!("Key file: {k}")).small().weak());
                        }
                    }
                    None => {
                        ui.label("No agent channel is open in this window.");
                        ui.label(
                            egui::RichText::new(
                                "Start the app with --control PORT, or use `pyrite-cli mcp` / `serve`.",
                            )
                            .small()
                            .weak(),
                        );
                    }
                }
                ui.label(format!(
                    "{} requests, {} failed · {} commands available · edits signed “{}”",
                    at("count"),
                    at("failed"),
                    at("commands"),
                    at("author").as_str().unwrap_or("")
                ));
                ui.separator();
                let recent = at("recent").as_array().cloned().unwrap_or_default();
                if recent.is_empty() {
                    ui.label(egui::RichText::new("No request yet").weak());
                }
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    for r in recent.iter().rev() {
                        let ok = r.get("ok").and_then(Value::as_bool) == Some(true);
                        let when = r
                            .get("at")
                            .and_then(Value::as_i64)
                            .map(|t| {
                                pyrite_engine::clock::format("HH:mm:ss", &pyrite_engine::clock::DateTime::from_unix(t))
                            })
                            .unwrap_or_default();
                        let cmd = r.get("command").and_then(Value::as_str).unwrap_or("");
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(when).monospace().weak());
                            ui.label(if ok { "✓" } else { "✗" });
                            ui.label(egui::RichText::new(cmd).monospace());
                            if let Some(e) = r.get("error").and_then(Value::as_str) {
                                ui.label(egui::RichText::new(e).small().color(ui.visuals().error_fg_color));
                            }
                        });
                    }
                });
                if ui.button("Clear").clicked() {
                    clear = true;
                }
            });
        if clear {
            let _ = self.session.run("tools.agentControl", &json!({"clear": true}));
        }
        if !open {
            self.agent_window = false;
        }
    }

    /// Choose a folder of the vault to move a note into (`vault.moveFile`).
    fn ask_move(&mut self, path: String) {
        let items = self
            .session
            .run("vault.folders", &json!({}))
            .ok()
            .and_then(|r| r.get("folders").and_then(Value::as_array).cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|f| f.as_str().map(String::from))
            .collect();
        let choices = Choices {
            command: "vault.moveFile",
            param: "folder",
            hint: "Move to a folder…",
            items,
            base: json!({"from": path}),
            folders: true,
        };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
    }

    /// Show the vault picker at `path` (default: the vault, else the home folder).
    fn browse(&mut self, path: Option<String>) {
        let params = path.map_or_else(|| json!({}), |p| json!({"path": p}));
        self.picker = Some(self.session.run("vault.browse", &params).map_err(|e| e.to_string()));
        self.recent = self
            .session
            .run("vault.recent", &json!({}))
            .ok()
            .and_then(|r| r.get("vaults").and_then(Value::as_array).cloned())
            .unwrap_or_default();
    }

    /// Confirm before a note goes to the vault's trash.
    fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(path) = self.confirm_delete.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        egui::Window::new("Delete note")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                // A note's name, without `.md` (implicit everywhere).
                ui.label(format!("Delete “{}”?", path.strip_suffix(".md").unwrap_or(&path)));
                ui.label("It goes to the vault's .trash folder, where it can be recovered.");
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        let _ = self.session.run("file.delete", &json!({"path": path}));
                        done = true;
                    }
                    if ui.button("Cancel").clicked() {
                        done = true;
                    }
                });
            });
        if done {
            self.confirm_delete = None;
        }
    }

    /// Choose a folder and open it as the vault.
    fn picker(&mut self, ctx: &egui::Context) {
        let Some(state) = self.picker.clone() else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut go: Option<String> = None;
        let mut open: Option<String> = None;
        let mut forget: Option<String> = None;
        let mut system = false;
        let recent = self.recent.clone();
        egui::Window::new("Open a vault")
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                if !recent.is_empty() {
                    ui.strong("Recent vaults");
                    for v in &recent {
                        let (Some(path), name) = (v["path"].as_str(), v["name"].as_str().unwrap_or("")) else {
                            continue;
                        };
                        ui.horizontal(|ui| {
                            let exists = v["exists"].as_bool() == Some(true);
                            let label = if v["open"].as_bool() == Some(true) {
                                format!("{name}   (open)")
                            } else {
                                name.to_string()
                            };
                            if ui.add_enabled(exists, egui::Button::new(label)).on_hover_text(path).clicked() {
                                open = Some(path.to_string());
                            }
                            ui.label(egui::RichText::new(path).small().weak());
                            if ui.small_button("Remove from list").clicked() {
                                forget = Some(path.to_string());
                            }
                        });
                    }
                    ui.separator();
                }
                if self.pick_folder.is_some() {
                    if ui
                        .button("Open folder as vault…")
                        .on_hover_text("Choose the folder in the system's dialog")
                        .clicked()
                    {
                        system = true;
                    }
                    ui.separator();
                }
                match &state {
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                        if ui.button("Home folder").clicked() {
                            go = Some(String::new());
                        }
                    }
                    Ok(v) => {
                        let here = v["path"].as_str().unwrap_or("").to_string();
                        ui.label(egui::RichText::new(&here).monospace());
                        ui.horizontal(|ui| {
                            if let Some(parent) = v["parent"].as_str()
                                && ui.button("Up").clicked()
                            {
                                go = Some(parent.to_string());
                            }
                            if ui.button("Open this folder").clicked() {
                                open = Some(here.clone());
                            }
                        });
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for f in v["folders"].as_array().into_iter().flatten() {
                                let name = f["name"].as_str().unwrap_or("");
                                let label = if f["isVault"].as_bool() == Some(true) {
                                    format!("{name}   (vault)")
                                } else {
                                    name.to_string()
                                };
                                if ui.button(label).clicked()
                                    && let Some(p) = f["path"].as_str()
                                {
                                    go = Some(p.to_string());
                                }
                            }
                        });
                    }
                }
            });
        if system && let Some(dialog) = self.pick_folder {
            let start = state.as_ref().ok().and_then(|v| v["path"].as_str()).map(std::path::PathBuf::from);
            // Cancelled: the picker stays.
            open = dialog(start.as_deref()).map(|p| p.display().to_string()).or(open);
        }
        if let Some(p) = forget {
            let _ = self.session.run("vault.forget", &json!({"path": p}));
            let here =
                self.picker.as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v["path"].as_str().map(String::from));
            self.browse(here);
            return;
        }
        if let Some(p) = go {
            self.browse(if p.is_empty() { None } else { Some(p) });
            return;
        }
        if let Some(p) = open {
            let _ = self.session.run("vault.open", &json!({"path": p}));
            close = true;
        }
        if close {
            self.picker = None;
        }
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
        let ctx = ui.ctx().clone();
        // Fonts installed now are usable from the next frame on.
        if self.fonts_installed {
            self.look.fonts_ready = true;
        } else {
            look::install_fonts(&ctx);
            self.fonts_installed = true;
            ctx.request_repaint();
        }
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
            && self.rename.is_none()
            && self.session.disk.conflict.is_none()
            && self.picker.is_none()
            && self.help.is_none()
            && !field
        {
            self.keyboard(&ctx);
        }
        self.window_request(&ctx);
        self.resize_edges(&ctx);

        let titlebar = self.look.style(&[titlebar::TITLEBAR]);
        let toolbar = self.look.style(&[Node::new("toolbar")]);
        let status = self.look.style(&[Node::new("statusbar")]);
        let formatbar = self.look.style(&[Node::new("formatbar")]);
        let app = self.look.style(&[]);
        // Panels: background, padding and radius from their node; their borders are painted
        // over the panel once it is placed. `display: none` removes the panel.
        let borders = |ctx: &egui::Context, r: &egui::Response, s: &pyrite_engine::style::ComputedStyle| {
            look::paint_borders(&ctx.layer_painter(r.layer_id), r.rect, s);
        };
        // The title bar's place, across the window; it is drawn once the panes are, so that
        // the tabs of those along the top go in it, over them.
        self.top_strips.clear();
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
                        let words = self.session.tab.doc.word_count();
                        let mode = match self.session.appearance.mode {
                            Mode::Source => "Source",
                            Mode::LivePreview => "Live Preview",
                            Mode::Reading => "Reading",
                        };
                        let c = color(status.color);
                        let f = self.look.font(&status);
                        ui.label(egui::RichText::new(format!("{words} words")).color(c).font(f.clone()));
                        ui.separator();
                        ui.label(egui::RichText::new(mode).color(c).font(f.clone()));
                        ui.separator();
                        ui.label(egui::RichText::new(&self.session.status).color(c).font(f));
                    });
                });
            borders(&ctx, &r.response, &status);
        }
        // Above the status bar, under the note and its side panels.
        if self.session.appearance.format_bar && !formatbar.hidden && !focus {
            let r = egui::Panel::bottom("formatbar")
                .show_separator_line(false)
                .frame(look::frame(&formatbar))
                .show(ui, |ui| self.formatbar(ui));
            borders(&ctx, &r.response, &formatbar);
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
                        pyrite_engine::LeftView::Bookmarks => panels::bookmarks(ui, &mut self.look, &mut self.session),
                    };
                    switch.or(view)
                });
            borders(&ctx, &r.response, &explorer);
            ask = r.inner;
        }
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
                    };
                    switch.or(view)
                });
            borders(&ctx, &r.response, &backlinks);
            ask = ask.or(r.inner);
        }
        if let Some(ask) = ask {
            self.panel_ask(ask);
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
        self.palette(&ctx);
        self.settings_window(&ctx);
        self.help_window(&ctx);
        self.confirm_delete(&ctx);
        self.rename_dialog(&ctx);
        self.conflict(&ctx);
        self.picker(&ctx);
        self.agent_control(&ctx);
        self.local_history(&ctx);
        if let Some(text) = self.copied.take() {
            ctx.copy_text(text);
        }
    }

    /// An empty tab (a new tab, nothing opened in it yet) in a vault: it shows what to do
    /// instead of an editor.
    fn shows_empty_tab(&self) -> bool {
        self.session.vault_root.is_some() && self.session.tab_is_empty()
    }

    /// What an empty tab offers; the command asked for, if any.
    fn empty_tab(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let hint = self.look.style(&[editor::EDITOR, Node::with("span", &["hint"])]);
        let r = ui.available_rect_before_wrap();
        let w = 300.0f32.min(r.width());
        let col = egui::Rect::from_min_size(
            egui::pos2(r.center().x - w / 2.0, r.top() + r.height() * 0.25),
            vec2(w, r.height() * 0.6),
        );
        let mut asked = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(col), |ui| {
            ui.add_space(hint.margin.top);
            ui.label(egui::RichText::new("No file is open").font(self.look.font(&hint)).color(color(hint.color)));
            ui.add_space(hint.margin.bottom);
            for (label, key, id) in [
                ("Create new note", "Mod+N", "file.new"),
                ("Go to file", "Mod+O", "nav.quickSwitcher"),
                ("Close", "Mod+W", "workspace.closeTab"),
            ] {
                if shell::row(ui, &mut self.look, editor::EDITOR, &["action"], 0.0, label, key, None).clicked() {
                    asked = Some(id);
                }
            }
        });
        asked
    }

    /// The active tab's content: its graph, its empty page, or its note in the editor.
    fn active_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
    ) -> (Option<graph::GraphAsk>, Option<&'static str>) {
        if self.session.tab.graph_view.is_some() {
            return (self.graph.show(ui, &mut self.look, &self.session), None);
        }
        if self.session.tab.canvas.is_some() {
            if let Some(ask) = self.board.show(ui, &mut self.look, &self.session) {
                self.canvas_ask(ctx, ask);
            }
            return (None, None);
        }
        if self.shows_empty_tab() {
            return (None, self.empty_tab(ui));
        }
        if let Some(action) = self.editor.show(ui, &mut self.look, &self.session) {
            self.act(ctx, action);
        }
        (None, None)
    }

    /// A part of the pane tree in `ui`'s room: a pane, or panes side by side (or one over the
    /// other) with a line between them. `top`: it touches the top of the panes' room.
    #[allow(clippy::too_many_arguments)]
    fn pane_node(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layout: &pyrite_engine::panes::Layout,
        node: &pyrite_engine::panes::PaneNode,
        path: &[usize],
        top: bool,
        asks: &mut PaneAsks,
    ) {
        use pyrite_engine::panes::PaneNode;
        match node {
            PaneNode::Pane(pane) => {
                let rect = ui.available_rect_before_wrap();
                // Along the top, with room enough in the title bar: its tabs go there.
                let merged = top
                    && self
                        .title_room
                        .is_some_and(|(lo, hi)| rect.right().min(hi) - rect.left().max(lo) >= titlebar::MIN_STRIP);
                if merged {
                    self.top_strips.push((pane.id, rect.left(), rect.right()));
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("pane", pane.id)), |ui| {
                    self.pane(ui, ctx, layout, pane, merged, asks);
                });
            }
            PaneNode::Split { vertical, children, .. } => {
                let r = ui.available_rect_before_wrap();
                let shares = node.shares();
                let line = self.look.style(&[tabs::TABBAR]);
                let stroke = Stroke::new(1.0, look::tint(line.border_color.bottom, &line));
                let span = if *vertical { r.width() } else { r.height() }.max(1.0);
                let mut at = 0.0f32;
                for (i, child) in children.iter().enumerate() {
                    let share = shares.get(i).copied().unwrap_or(0.0);
                    let (a, b) = (at, at + share);
                    at = b;
                    let part = if *vertical {
                        let (x0, x1) = (r.left() + r.width() * a, r.left() + r.width() * b);
                        egui::Rect::from_x_y_ranges((x0 + 1.0)..=(x1 - 1.0), r.y_range())
                    } else {
                        let (y0, y1) = (r.top() + r.height() * a, r.top() + r.height() * b);
                        egui::Rect::from_x_y_ranges(r.x_range(), (y0 + 1.0)..=(y1 - 1.0))
                    };
                    if i > 0 {
                        let edge = if *vertical {
                            [egui::pos2(part.left() - 1.0, part.top()), egui::pos2(part.left() - 1.0, part.bottom())]
                        } else {
                            [egui::pos2(part.left(), part.top() - 1.0), egui::pos2(part.right(), part.top() - 1.0)]
                        };
                        ui.painter().line_segment(edge, stroke);
                        // Dragging the line between two panes moves it.
                        let grip = egui::Rect::from_two_pos(edge[0], edge[1]).expand2(if *vertical {
                            egui::vec2(3.0, 0.0)
                        } else {
                            egui::vec2(0.0, 3.0)
                        });
                        let resp = ui.interact(grip, ui.id().with(("grip", path, i)), Sense::drag());
                        if resp.hovered() || resp.dragged() {
                            ui.ctx().set_cursor_icon(if *vertical {
                                egui::CursorIcon::ResizeHorizontal
                            } else {
                                egui::CursorIcon::ResizeVertical
                            });
                        }
                        let delta = if *vertical { resp.drag_delta().x } else { resp.drag_delta().y } / span;
                        if delta != 0.0 {
                            let mut sizes: Vec<f64> = shares.iter().map(|x| f64::from(*x)).collect();
                            let min = f64::from(pyrite_engine::panes::MIN_SHARE) / 1000.0;
                            if let (Some(&before), Some(&after)) = (sizes.get(i - 1), sizes.get(i)) {
                                let d = f64::from(delta).clamp(min - before, after - min);
                                if let Some(x) = sizes.get_mut(i - 1) {
                                    *x = before + d;
                                }
                                if let Some(x) = sizes.get_mut(i) {
                                    *x = after - d;
                                }
                                asks.resize = Some((path.to_vec(), sizes));
                            }
                        }
                    }
                    let mut inner = path.to_vec();
                    inner.push(i);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(part).id_salt(("part", i)), |ui| {
                        // Side by side, every part touches the top; one over the other, the first.
                        self.pane_node(ui, ctx, layout, child, &inner, top && (*vertical || i == 0), asks);
                    });
                }
            }
        }
    }

    /// One pane: its tab bar (unless the title bar has it: `merged`), then the tab it shows (the focused pane's in the editor, the
    /// others painted from their parked tab; a click there gives the pane the focus).
    fn pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layout: &pyrite_engine::panes::Layout,
        pane: &pyrite_engine::panes::Pane,
        merged: bool,
        asks: &mut PaneAsks,
    ) {
        if !merged && let Some(a) = tabs::bar(ui, &mut self.look, &self.session, pane) {
            asks.tab = Some(a);
        }
        if pane.id == layout.focus {
            let (g, e) = self.active_pane(ui, ctx);
            if g.is_some() {
                asks.graph = g;
            }
            asks.empty = asks.empty.or(e);
        } else if self.other_pane(ui, pane.id, pane.shown) {
            asks.focus = Some(pane.shown);
        }
    }

    /// A pane without the focus: tab `id`'s note, read only (a graph, a canvas or an empty
    /// tab is named). Whether it was clicked.
    fn other_pane(&mut self, ui: &mut egui::Ui, pane: u64, id: u64) -> bool {
        let Some((doc, sel, other)) = self.session.parked_view(id) else { return false };
        if let Some(kind) = other {
            let r = ui.available_rect_before_wrap();
            let resp = ui.allocate_rect(r, Sense::click());
            let hint = self.look.style(&[editor::EDITOR, Node::with("span", &["hint"])]);
            let text = match kind {
                "graph" => "Graph view — click to show it here",
                "canvas" => "Canvas — click to show it here",
                _ => "New tab — click to use it",
            };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, self.look.font(&hint), color(hint.color));
            return resp.clicked();
        }
        let view = editor::View { doc, sel, tab: id, active: false, title: None };
        let ed = self.pane_editors.entry(pane).or_default();
        matches!(ed.show_view(ui, &mut self.look, &self.session, view), Some(Action::Focus))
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

    /// Choose a medium of the vault to put on the canvas (`canvas.addMedia`), at `base`'s place.
    fn choose_media(&mut self, items: Vec<String>, base: Value) {
        let choices = Choices {
            command: "canvas.addMedia",
            param: "file",
            hint: "Choose a picture, PDF, sound or video of the vault…",
            items,
            base,
            folders: false,
        };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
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
                    self.session.status = format!("A note's name can't contain {c}.");
                } else if let Some(path) = self.session.tab.path.clone() {
                    let to = path.with_file_name(format!("{name}.md"));
                    self.run("file.rename", json!({"to": to}));
                }
            }
            // Only a pane without the focus asks for it (see `pane`).
            Action::Focus => {}
            Action::Select(sel) => self.run("select.set", json!({"anchor": sel.anchor, "focus": sel.focus})),
            Action::ToggleTask(block) => self.run("format.toggleTask", json!({"block": block})),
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

    /// Keys become commands through the registry; typed text becomes `text.insert`. Up, Down,
    /// Page Up and Page Down move by the editor's visual rows (`select.set`).
    fn keyboard(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => {
                    self.typed("text.insert", json!({"text": text}));
                }
                // The clipboard commands, with the system clipboard on both ends.
                egui::Event::Paste(text) => self.typed("edit.paste", json!({"text": text})),
                egui::Event::Copy | egui::Event::Cut => {
                    let id = if matches!(e, egui::Event::Cut) { "edit.cut" } else { "edit.copy" };
                    if self.session.selected_text().is_empty() {
                        continue;
                    }
                    if id == "edit.cut" && self.session.appearance.mode == Mode::Reading {
                        continue;
                    }
                    if let Ok(r) = self.session.run(id, &json!({}))
                        && let Some(text) = r.get("text").and_then(Value::as_str)
                    {
                        ctx.copy_text(text.to_string());
                    }
                    self.last_edit = Some(self.now);
                }
                // The link suggestions take their keys first while they show.
                egui::Event::Key { key, pressed: true, modifiers, .. } if !self.suggestion_key(key, modifiers) => {
                    self.key(ctx, key, modifiers)
                }
                _ => {}
            }
        }
    }

    fn typed(&mut self, id: &str, params: Value) {
        // Reading view shows the note; it doesn't take typing (switch back with Mod+E). An
        // empty tab has no note to type in.
        if self.session.appearance.mode == Mode::Reading
            || self.shows_empty_tab()
            || self.session.tab.graph_view.is_some()
            || self.session.tab.canvas.is_some()
        {
            return;
        }
        self.editor.reset_goal();
        self.editor.reveal = true;
        self.run(id, params);
    }

    fn key(&mut self, ctx: &egui::Context, key: Key, modifiers: Modifiers) {
        let (key, modifiers) = mac_keys(key, modifiers);
        // On a canvas: Delete removes what is selected, Mod+Z and Mod+Y undo and redo its
        // changes; other keys without Mod do nothing (there is no note to type in).
        if self.session.tab.canvas.is_some() && self.session.tab.graph_view.is_none() {
            let name = shortcut_name(key, modifiers.command, modifiers.shift, modifiers.alt);
            match name.as_str() {
                "Delete" | "Backspace" => {
                    if let Some(canvas::CanvasAsk::Run(id, p)) = self.board.delete_selected() {
                        self.run(id, p);
                    }
                    return;
                }
                "Escape" => {
                    self.board.selected = None;
                    return;
                }
                "Mod+Z" => return self.run("canvas.undo", json!({})),
                "Mod+Y" | "Mod+Shift+Z" => return self.run("canvas.redo", json!({})),
                _ if !modifiers.command && key != Key::F11 => return,
                _ => {}
            }
        }
        // Escape leaves Focus Mode.
        if key == Key::Escape && self.session.focus_mode() {
            self.run("workspace.toggleFullscreen", json!({"value": false}));
            return;
        }
        // Over the graph, Escape closes it (or stops its time-lapse), Space plays or pauses the
        // time-lapse, + - 0 zoom, and the note's editing keys do nothing.
        if self.session.tab.graph_view.is_some() && !modifiers.command && !modifiers.alt {
            if key == Key::Space && self.graph.toggle_film() {
                return;
            }
            if key == Key::Escape && self.graph.film.take().is_some() {
                return;
            }
            let id = match key {
                Key::F11 => Some("workspace.toggleFullscreen"),
                Key::Escape => Some("graph.close"),
                Key::Plus | Key::Equals => Some("graph.zoomIn"),
                Key::Minus => Some("graph.zoomOut"),
                Key::Num0 => Some("graph.zoomToFit"),
                _ => None,
            };
            if let Some(id) = id {
                self.run(id, json!({}));
            }
            return;
        }
        let vertical = matches!(key, Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown);
        if vertical && !modifiers.command && !modifiers.alt {
            let down = matches!(key, Key::ArrowDown | Key::PageDown);
            let page = matches!(key, Key::PageUp | Key::PageDown);
            let to = self.editor.vertical(&self.session.tab.doc, self.session.tab.sel.focus, down, page);
            if let Some(to) = to {
                let anchor = if modifiers.shift { self.session.tab.sel.anchor } else { to };
                self.run("select.set", json!({"anchor": anchor, "focus": to}));
            } else {
                // No layout yet: the engine's paragraph-wise move.
                self.run(if down { "caret.down" } else { "caret.up" }, json!({"extend": modifiers.shift}));
            }
            self.editor.reveal = true;
            return;
        }
        // Ctrl+Tab and Ctrl+Shift+Tab (Control on macOS too) cycle tabs, besides their
        // registry shortcuts; Mod+1…8 go to a tab, Mod+9 to the last.
        if modifiers.ctrl && !modifiers.alt && key == Key::Tab {
            self.run(if modifiers.shift { "workspace.prevTab" } else { "workspace.nextTab" }, json!({}));
            return;
        }
        if modifiers.command && !modifiers.alt && !modifiers.shift {
            let digit =
                [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9]
                    .iter()
                    .position(|k| *k == key);
            match digit {
                Some(8) => return self.run("workspace.goToTab", json!({"last": true})),
                Some(i) => return self.run("workspace.goToTab", json!({"index": i})),
                None => {}
            }
        }
        let name = shortcut_name(key, modifiers.command, modifiers.shift, modifiers.alt);
        // The clipboard keys arrive as Copy, Cut and Paste events too: handled there, once.
        if matches!(name.as_str(), "Mod+C" | "Mod+X" | "Mod+V") {
            return;
        }
        self.editor.reset_goal();
        let reg = self.session.registry();
        if let Some(spec) = reg.by_shortcut(&name) {
            let id = spec.id;
            self.run(id, json!({}));
            self.editor.reveal = true;
        } else if modifiers.shift {
            // Shift + a caret key extends the selection.
            let plain = shortcut_name(key, modifiers.command, false, modifiers.alt);
            if let Some(spec) = reg.by_shortcut(&plain).filter(|s| s.moves_caret) {
                let id = spec.id;
                let extends = spec.shape.as_ref().is_some_and(|s| s.names().contains(&"extend"));
                self.run(id, if extends { json!({"extend": true}) } else { json!({}) });
                self.editor.reveal = true;
            }
        }
        ctx.request_repaint();
    }

    fn palette(&mut self, ctx: &egui::Context) {
        let Some(mut pal) = self.palette.take() else { return };
        let mut open = true;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if pal.params.take().is_none() {
                open = false;
            }
            pal.error = None;
        }
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

        if let Some((id, mut form)) = pal.params.take() {
            open = self.palette_params(ctx, &mut pal, id, &mut form, enter);
            if open && pal.params.is_none() {
                pal.params = Some((id, form));
            }
        } else {
            open &= self.palette_list(ctx, &mut pal, enter);
        }
        if open {
            self.palette = Some(pal);
        }
    }

    /// The command list. Returns `false` when a command ran (the palette closes).
    fn palette_list(&mut self, ctx: &egui::Context, pal: &mut Palette, enter: bool) -> bool {
        enum Pick {
            Command(&'static str),
            Note(String),
            Choice(String),
        }
        struct Item {
            pick: Pick,
            icon: &'static str,
            label: String,
            location: String,
            shortcut: &'static str,
            example: &'static str,
            params: bool,
            enabled: bool,
        }
        let q = pal.query.to_lowercase();
        let items: Vec<Item> = if let Some(c) = &pal.choices {
            let icon = if c.folders { "folder" } else { "template" };
            let mut ranked: Vec<(i32, &String)> =
                c.items.iter().filter_map(|t| pyrite_engine::fuzzy::score(&q, t).map(|m| (m.score, t))).collect();
            if !q.is_empty() {
                ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
            }
            ranked
                .into_iter()
                .map(|(_, t)| {
                    let (folder, name) = if c.folders {
                        ("", if t.is_empty() { "/" } else { t.as_str() })
                    } else {
                        t.rsplit_once('/').unwrap_or(("", t))
                    };
                    Item {
                        icon,
                        label: name.to_string(),
                        location: folder.to_string(),
                        pick: Pick::Choice(t.clone()),
                        shortcut: "",
                        example: "",
                        params: false,
                        enabled: true,
                    }
                })
                .collect()
        } else if pal.notes {
            // The Quick Switcher: the vault's notes, asked once per query.
            if pal.found.as_ref().is_none_or(|(fq, _)| *fq != q) {
                let found = if self.session.vault_root.is_some() {
                    self.session
                        .run("nav.quickSwitcher", &json!({"query": q}))
                        .ok()
                        .and_then(|v| v.get("notes").and_then(|n| n.as_array()).cloned())
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                } else {
                    Vec::new()
                };
                pal.found = Some((q.clone(), found));
            }
            pal.found
                .as_ref()
                .map(|(_, f)| f.clone())
                .unwrap_or_default()
                .into_iter()
                .map(|path| {
                    let (folder, name) = match path.rsplit_once('/') {
                        Some((f, n)) => (f.to_string(), n.to_string()),
                        None => (String::new(), path.clone()),
                    };
                    Item {
                        icon: "file-text",
                        label: name.strip_suffix(".md").unwrap_or(&name).to_string(),
                        location: folder,
                        pick: Pick::Note(path),
                        shortcut: "",
                        example: "",
                        params: false,
                        enabled: true,
                    }
                })
                .collect()
        } else {
            // Best fuzzy match of the label (or the id) first.
            let mut ranked: Vec<(i32, &pyrite_engine::CommandSpec)> = self
                .session
                .registry()
                .all()
                .iter()
                .filter_map(|spec| {
                    let label = pyrite_engine::fuzzy::score(&q, spec.label).map(|m| m.score.saturating_add(10));
                    label.max(pyrite_engine::fuzzy::score(&q, spec.id).map(|m| m.score)).map(|sc| (sc, spec))
                })
                .collect();
            if !q.is_empty() {
                ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
            }
            ranked
                .into_iter()
                .map(|(_, spec)| Item {
                    icon: spec.icon,
                    pick: Pick::Command(spec.id),
                    label: spec.label.to_string(),
                    location: spec.location.to_string(),
                    shortcut: spec.shortcut,
                    example: spec.example,
                    params: params::needs_params(spec.shape.as_ref()),
                    enabled: (spec.enabled)(&self.session).is_none(),
                })
                .collect()
        };
        let last = items.len().saturating_sub(1);
        let moves = ctx.input_mut(|i| {
            [
                (i.consume_key(Modifiers::NONE, Key::ArrowDown), 1isize),
                (i.consume_key(Modifiers::NONE, Key::ArrowUp), -1),
                (i.consume_key(Modifiers::NONE, Key::PageDown), PALETTE_PAGE as isize),
                (i.consume_key(Modifiers::NONE, Key::PageUp), -(PALETTE_PAGE as isize)),
            ]
        });
        for (pressed, by) in moves {
            if pressed {
                pal.selected = pal.selected.saturating_add_signed(by).min(last);
                pal.reveal = true;
            }
        }
        pal.selected = pal.selected.min(last);

        let mut chosen: Option<usize> = if enter { Some(pal.selected) } else { None };
        let item_style = |look: &mut Look, selected: bool, hovered: bool, enabled: bool| {
            let classes: &[&str] = if selected { &["is-selected"] } else { &[] };
            let state = if !enabled {
                State::DISABLED
            } else if hovered {
                State::HOVER
            } else {
                0
            };
            look.style(&[Node::new("palette"), Node::with("item", classes).state(state)])
        };
        let kbd = self.look.style(&[Node::new("palette"), Node::new("item"), Node::new("kbd")]);
        let loc = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);

        egui::Window::new("Commands")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .min_width(560.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut pal.query)
                        .hint_text(match &pal.choices {
                            Some(c) => c.hint,
                            None if pal.notes => "Type a note name…",
                            None => "Type a command…",
                        })
                        .desired_width(f32::INFINITY),
                );
                edit.request_focus();
                if edit.changed() {
                    pal.selected = 0;
                    pal.reveal = true;
                }
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (idx, item) in items.iter().enumerate() {
                        let w = ui.available_width();
                        let base = item_style(&mut self.look, idx == pal.selected, false, item.enabled);
                        if base.hidden {
                            continue;
                        }
                        let (pad, border) = (base.padding, base.border_width);
                        let h = base.font_size * base.line_height + pad.top + pad.bottom + border.top + border.bottom;
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                        let style = item_style(&mut self.look, idx == pal.selected, resp.hovered(), item.enabled);
                        look::paint_box(ui.painter(), rect, &style);
                        let mut inner = egui::Rect::from_min_max(
                            rect.min + vec2(style.padding.left + style.border_width.left, 0.0),
                            rect.max - vec2(style.padding.right + style.border_width.right, 0.0),
                        );
                        let side = style.font_size * 1.1;
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(inner.left() + side / 2.0, inner.center().y),
                            vec2(side, side),
                        );
                        icons::paint(item.icon, ui.painter(), icon_rect, look::tint(style.color, &style));
                        inner.min.x += side + 8.0;
                        let galley = ui.painter().layout_no_wrap(
                            item.label.to_string(),
                            self.look.font(&style),
                            color(style.color),
                        );
                        let label_w = galley.size().x;
                        ui.painter().galley(
                            inner.left_center() - vec2(0.0, galley.size().y / 2.0),
                            galley,
                            Color32::PLACEHOLDER,
                        );
                        ui.painter().text(
                            inner.left_center() + vec2(label_w + 12.0, 0.0),
                            Align2::LEFT_CENTER,
                            &item.location,
                            self.look.font(&loc),
                            color(loc.color),
                        );
                        if !item.shortcut.is_empty() {
                            ui.painter().text(
                                inner.right_center(),
                                Align2::RIGHT_CENTER,
                                item.shortcut,
                                self.look.font(&kbd),
                                color(kbd.color),
                            );
                        }
                        if idx == pal.selected && pal.reveal {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            chosen = Some(idx);
                        }
                    }
                });
            });
        pal.reveal = false;

        let Some(item) = chosen.and_then(|i| items.get(i)) else { return true };
        if !item.enabled {
            return true;
        }
        let id = match &item.pick {
            Pick::Note(path) => {
                let path = path.clone();
                self.run("file.open", json!({"path": path}));
                self.editor.reveal = true;
                return false;
            }
            Pick::Choice(value) => {
                if let Some(c) = &pal.choices {
                    let mut params = c.base.clone();
                    if let Some(o) = params.as_object_mut() {
                        o.insert(c.param.to_string(), json!(value));
                    }
                    self.run(c.command, params);
                }
                self.editor.reveal = true;
                return false;
            }
            Pick::Command(id) => *id,
        };
        // Rename has its own dialog (App::run opens it).
        if item.params && id != "file.rename" {
            // Ask for the parameters, starting from the command's example.
            pal.params = Some((id, self.form(id, item.example)));
            pal.error = None;
            return true;
        }
        self.run(id, json!({}));
        self.editor.reveal = true;
        false
    }

    /// The parameters of a command, as a form. Returns `false` once it ran.
    fn palette_params(
        &mut self,
        ctx: &egui::Context,
        pal: &mut Palette,
        id: &'static str,
        form: &mut [params::Field],
        enter: bool,
    ) -> bool {
        let (label, doc) = self.session.registry().get(id).map_or(("", ""), |s| (s.label, s.params.as_str()));
        let faint = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);
        let mut run = enter;
        egui::Window::new("Command parameters")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .min_width(480.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(label).strong());
                let faint_text =
                    |t: &str| egui::RichText::new(t.to_string()).font(self.look.font(&faint)).color(color(faint.color));
                if form.is_empty() {
                    ui.label(faint_text(doc));
                }
                egui::Grid::new("params").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    for (i, f) in form.iter_mut().enumerate() {
                        let name = params::label(&f.name);
                        ui.label(if f.required { name } else { format!("{name} (optional)") });
                        ui.vertical(|ui| {
                            let resp = match &f.kind {
                                params::Kind::Bool => {
                                    let mut on = f.value == "true";
                                    let r = ui.checkbox(&mut on, "");
                                    if r.changed() {
                                        f.value = on.to_string();
                                    }
                                    r
                                }
                                params::Kind::Choice(options) => {
                                    let shown =
                                        if f.value.is_empty() { "(default)".to_string() } else { f.value.clone() };
                                    egui::ComboBox::from_id_salt(("param", i))
                                        .selected_text(shown)
                                        .show_ui(ui, |ui| {
                                            if !f.required {
                                                ui.selectable_value(&mut f.value, String::new(), "(default)");
                                            }
                                            for o in options {
                                                ui.selectable_value(&mut f.value, o.clone(), o.as_str());
                                            }
                                        })
                                        .response
                                }
                                params::Kind::Text
                                | params::Kind::Path
                                | params::Kind::Integer
                                | params::Kind::Number
                                | params::Kind::Json => {
                                    let mono = matches!(f.kind, params::Kind::Json | params::Kind::Path);
                                    let mut edit = egui::TextEdit::singleline(&mut f.value)
                                        .desired_width(320.0)
                                        .hint_text(f.default.as_str());
                                    if mono {
                                        edit = edit.font(FontId::monospace(13.0));
                                    }
                                    ui.add(edit)
                                }
                            };
                            // The first field takes the keyboard when the form opens.
                            if i == 0 && !pal.form_focused {
                                resp.request_focus();
                                pal.form_focused = true;
                            }
                            if !f.note.is_empty() {
                                ui.label(faint_text(&f.note));
                            }
                        });
                        ui.end_row();
                    }
                });
                if let Some(err) = &pal.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                ui.horizontal(|ui| {
                    if ui.button(label).clicked() {
                        run = true;
                    }
                    ui.label(faint_text("Enter runs it · Escape goes back"));
                });
            });
        if !run {
            return true;
        }
        let params = match params::params(form) {
            Ok(v) => v,
            Err(e) => {
                pal.error = Some(e);
                return true;
            }
        };
        match self.session.run(id, &params) {
            Ok(_) => {
                self.editor.reveal = true;
                false
            }
            Err(e) => {
                pal.error = Some(e.to_string());
                true
            }
        }
    }
}

/// On macOS, words are moved over and deleted with Option (`Alt`) and Cmd+Left/Right go to
/// the paragraph's ends: map them to the portable shortcuts (`Mod+Left`, `Home`).
fn mac_keys(key: Key, modifiers: Modifiers) -> (Key, Modifiers) {
    if !cfg!(target_os = "macos") {
        return (key, modifiers);
    }
    let wordy = matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Backspace | Key::Delete);
    if wordy && modifiers.alt && !modifiers.command {
        return (key, Modifiers { alt: false, command: true, mac_cmd: true, ..modifiers });
    }
    if modifiers.command && !modifiers.alt && matches!(key, Key::ArrowLeft | Key::ArrowRight) {
        let to = if key == Key::ArrowLeft { Key::Home } else { Key::End };
        return (to, Modifiers { command: false, mac_cmd: false, ..modifiers });
    }
    (key, modifiers)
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
    // Punctuation by its character, as the registry writes it (`Mod+,`, `Mod+Shift+'`).
    let symbol = if key == egui::Key::Quote { "'" } else { key.symbol_or_name() };
    let punct = symbol.len() == 1 && symbol.bytes().all(|b| b.is_ascii_punctuation());
    s.push_str(if punct { symbol } else { key.name() });
    s
}

/// A stroke in the theme's text colour (icons and separators).
pub fn stroke(c: Color32) -> Stroke {
    Stroke::new(1.6, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use pyrite_engine::sample::sample_document;

    fn harness(s: Session) -> Harness<'static, App> {
        Harness::builder().with_size(egui::vec2(900.0, 600.0)).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            App::new(s),
        )
    }

    #[test]
    fn shortcut_names_match_the_registry() {
        assert_eq!(shortcut_name(egui::Key::B, true, false, false), "Mod+B");
        assert_eq!(shortcut_name(egui::Key::S, true, true, false), "Mod+Shift+S");
        assert_eq!(shortcut_name(egui::Key::ArrowUp, false, false, false), "Up");
        assert_eq!(shortcut_name(egui::Key::Comma, true, false, false), "Mod+,");
        assert_eq!(shortcut_name(egui::Key::Backtick, true, true, false), "Mod+Shift+`");
        assert_eq!(shortcut_name(egui::Key::Quote, true, true, false), "Mod+Shift+'");
        let s = Session::new(sample_document());
        assert_eq!(
            s.registry().by_shortcut(&shortcut_name(egui::Key::Z, true, false, false)).map(|c| c.id),
            Some("edit.undo")
        );
    }

    /// Every node the UI asks the theme for is in the style tree's vocabulary: the editor in
    /// each view, the panels, the palette.
    #[test]
    fn the_ui_only_paints_nodes_of_the_vocabulary() {
        let dir = std::env::temp_dir().join(format!("pyrite-ui-vocab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("Note.md"), "# Title\n[[Other]] #tag\n- [x] done\n| a | b |\n|---|---|\n| 1 | 2 |")
            .unwrap();
        std::fs::write(dir.join("Other.md"), "back to [[Note]]").unwrap();
        let mut s = Session::new(sample_document());
        s.access = pyrite_engine::FileAccess::Unrestricted;
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": dir.join("Note.md").to_str().unwrap()})).unwrap();
        let mut h = harness(s);
        h.run();
        for mode in ["source", "reading", "livePreview"] {
            h.state_mut().session.run("workspace.setViewMode", &json!({"mode": mode})).unwrap();
            h.run();
        }
        h.state_mut().session.run("select.all", &json!({})).unwrap();
        h.state_mut().session.run("workspace.newTab", &json!({})).unwrap();
        h.run();
        h.state_mut().session.run("workspace.prevTab", &json!({})).unwrap();
        h.state_mut().palette = Some(Palette::default());
        h.run();
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The toolbar runs commands: click Bold through the accessibility tree, check the session.
    #[test]
    fn clicking_bold_runs_format_bold() {
        let mut s = Session::new(sample_document());
        s.run("select.text", &json!({"text": "command"})).unwrap();
        let mut h = harness(s);
        h.run();
        h.get_all_by_label("Bold").last().expect("the menu row").click();
        h.run();
        // Inline formatting is Markdown text: the markers are in the block's text.
        assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("**command**")));
        assert!(h.state().session.can_undo());
    }

    fn click(h: &mut Harness<'static, App>, p: egui::Pos2) {
        h.hover_at(p);
        h.run();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        // One frame: its output holds what the click asked the window to do.
        h.step();
    }

    /// Live Preview: a click on a checkbox toggles that item, the caret stays where it was.
    #[test]
    fn clicking_a_checkbox_toggles_the_task() {
        let mut s = Session::new(pyrite_engine::model::Document::from_text("intro\n- [ ] buy milk").unwrap());
        s.run("caret.docStart", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        let p = h.state().editor.checkbox_center(1).expect("the box is drawn");
        click(&mut h, p);
        assert_eq!(h.state().session.tab.doc.plain_text(), "intro\n- [x] buy milk");
        assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, 0));
    }

    /// A click on a rendered link follows it (here a web link: the window is asked to open it).
    #[test]
    fn clicking_a_rendered_link_follows_it() {
        let mut s = Session::new(
            pyrite_engine::model::Document::from_text("intro\nsee [site](https://example.org) now").unwrap(),
        );
        s.run("caret.docStart", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        let at = pyrite_engine::model::Pos::new(1, 7);
        let p = h.state().editor.point_of(&h.state().session.tab.doc, at).expect("the link is shown");
        click(&mut h, p + egui::vec2(4.0, 0.0));
        let opened = h
            .output()
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url == "https://example.org"));
        assert!(opened, "{:?}", h.output().platform_output.commands);
        // Following a link doesn't move the caret.
        assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(0, 0));
    }

    /// Unchanged blocks are not laid out again: a frame with nothing new lays out nothing.
    #[test]
    fn unchanged_lines_come_from_the_layout_cache() {
        let mut h = harness(Session::new(sample_document()));
        h.run();
        h.step();
        assert_eq!(h.state().editor.laid_out, 0);
        // The caret moves: the line it leaves and the line it reaches change view.
        h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
        h.step();
        assert_eq!(h.state().editor.laid_out, 2);
        // Typing: the edited line only.
        h.state_mut().session.run("text.insert", &json!({"text": "!"})).unwrap();
        h.step();
        assert_eq!(h.state().editor.laid_out, 1);
    }

    /// A vault on disk for the shell tests: `A.md`, and `sub/B.md` linking to it.
    fn vault(name: &str) -> (std::path::PathBuf, Session) {
        let dir = std::env::temp_dir().join(format!("pyrite-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
        std::fs::write(dir.join("sub/B.md"), "see [[A]]\n").unwrap();
        let mut s = Session::new(pyrite_engine::model::Document::new());
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        (dir, s)
    }

    /// The graph view: the toolbar opens it, it unfolds and settles, typing doesn't reach the
    /// hidden note, a click on a dot opens that note and the graph steps aside.
    #[test]
    fn the_graph_view_shows_the_vault_and_opens_a_note() {
        let (dir, s) = vault("graph");
        let mut h = harness(s);
        h.run();
        h.get_by_label("Open Graph").click();
        h.run_steps(3);
        assert!(h.state().session.tab.graph_view.is_some());
        assert_eq!(h.state().graph.data().nodes.len(), 2);
        assert_eq!(h.state().graph.data().links, vec![(0, 1)]);
        h.run_steps(400);
        assert!(!h.state().graph.moving(), "the layout settles");
        h.event(egui::Event::Text("x".into()));
        h.run_steps(2);
        assert!(!h.state().session.tab.dirty, "typing doesn't edit the hidden note");
        let p = h.state().graph.screen_pos("A.md").expect("A is drawn");
        click(&mut h, p);
        h.run_steps(2);
        assert!(h.state().session.tab.graph_view.is_none(), "the graph steps aside");
        assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BUGS.md: the graph button opens the open note's local graph; Mod+click opens the whole
    /// vault's in a new tab; zoom keys zoom; a right click on a dot opens its menu (its name,
    /// then its commands with their icons), whose Copy path puts the path on the clipboard.
    #[test]
    fn the_graph_button_menu_and_zoom() {
        let (dir, mut s) = vault("graphmenu");
        s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        h.get_by_label("Open Graph").click();
        h.run_steps(3);
        assert!(h.state().session.tab.graph_view.as_ref().is_some_and(|g| g.local));
        // Mod+click: the whole vault, in a new tab.
        h.get_by_label("Close Graph View").click_modifiers(Modifiers::COMMAND);
        h.run_steps(3);
        assert_eq!(h.state().session.tab_count(), 2);
        assert!(h.state().session.tab.graph_view.as_ref().is_some_and(|g| !g.local));
        h.run_steps(400);
        // `+` zooms in, eased.
        let before = h.state().graph.zoom();
        h.key_press(Key::Plus);
        h.run_steps(30);
        let after = h.state().graph.zoom();
        assert!((after / before - pyrite_engine::cmd::graph::ZOOM_STEP).abs() < 0.01, "{before} {after}");
        // Right click on A: its menu.
        let p = h.state().graph.screen_pos("A.md").expect("A is drawn");
        h.hover_at(p);
        h.run();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.run();
        // The note's name heads the menu (the explorer shows it too).
        assert_eq!(h.get_all_by_label("A").count(), 2);
        for label in ["Open in new tab", "Rename…", "Move file to…", "Copy path", "Delete file"] {
            h.get_by_label(label);
        }
        h.get_by_label("Copy path").hover();
        h.run();
        h.get_by_label("From vault folder").click();
        h.step();
        let copied = h
            .output()
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "A.md"));
        assert!(copied, "{:?}", h.output().platform_output.commands);
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The time-lapse: the button starts it, Space pauses and resumes it, it ends by itself.
    #[test]
    fn the_time_lapse_plays_pauses_and_ends() {
        let (dir, s) = vault("film");
        let mut h = harness(s);
        h.run();
        h.get_by_label("Open Graph").click();
        h.run_steps(3);
        h.get_by_label("Play Time-lapse").click();
        h.run_steps(10);
        let progress = |h: &Harness<'static, App>| h.state().graph.film.as_ref().map(|f| f.progress());
        let p = progress(&h).expect("the film plays");
        assert!(p > 0.0 && p < 1.0, "{p}");
        h.key_press(Key::Space);
        h.run_steps(10);
        let paused = progress(&h);
        h.run_steps(10);
        assert_eq!(progress(&h), paused, "paused");
        h.get_by_label("Time-lapse position");
        h.key_press(Key::Space);
        h.run_steps(1200);
        assert!(h.state().graph.film.is_none(), "the film ends by itself");
        assert!(h.state().session.tab.graph_view.is_some(), "the graph stays");
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BUGS.md: without a vault the graph view shows what it will be, and offers to open one.
    #[test]
    fn the_graph_view_without_a_vault_explains_itself() {
        let mut h = harness(Session::new(sample_document()));
        h.run();
        h.get_by_label("Open Graph").click();
        h.run();
        // The explorer offers it too: the graph's button is the last one.
        let buttons: Vec<_> = h.get_all_by_label("Open a vault…").collect();
        assert_eq!(buttons.len(), 2);
        buttons.last().unwrap().click();
        h.run();
        assert!(h.state().picker.is_some(), "the vault picker opens");
    }

    /// BUGS.md: F11 asks the window for full screen; in Focus Mode only the note shows, its
    /// other paragraphs dimmed when asked; Escape leaves it.
    #[test]
    fn focus_mode_shows_only_the_note() {
        let (dir, mut s) = vault("focusmode");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("workspace.setFullscreenMode", &json!({"mode": "focus"})).unwrap();
        s.run("focus.setDimParagraphs", &json!({"value": true})).unwrap();
        let mut h = harness(s);
        h.run();
        h.get_by_label("New Note");
        h.key_press(Key::F11);
        h.run();
        assert!(h.state().session.focus_mode());
        let asked =
            h.output().viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Fullscreen(true)));
        assert!(asked || h.state().fullscreen, "the window is asked for full screen");
        assert!(h.query_by_label("New Note").is_none(), "no toolbar");
        assert!(h.query_by_label("Backlinks").is_none(), "no panels");
        assert!(h.state().editor.dim);
        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().session.workspace.fullscreen);
        h.get_by_label("New Note");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The side panels' views: search (a click on a line opens the note on the hit), tags (a
    /// click searches for the tag), outline (a click goes to the heading), properties (edit,
    /// add).
    #[test]
    fn search_tags_outline_and_properties_panels() {
        let (dir, mut s) = vault("panels");
        std::fs::write(dir.join("Plan.md"), "---\nstatus: draft\n---\n# Goals\nship the #release soon\n## Risks\nnone")
            .unwrap();
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        let mut h = harness(s);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
        h.run();
        assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
        h.get_by_role(egui::accesskit::Role::TextInput).click();
        h.run();
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("ship");
        h.run();
        assert_eq!(h.state().search.results().len(), 1);
        h.get_by_label("ship the #release soon").click();
        h.run();
        assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Plan.md")));
        assert_eq!(h.state().session.selected_text(), "ship");
        // Tags: a click searches for the tag.
        h.get_by_label("Show Tags").click();
        h.run();
        h.get_by_label("#release").click();
        h.run();
        assert_eq!(h.state().session.search_query, "tag:#release");
        assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
        // Outline: a click goes to the heading.
        h.get_by_label("Show Outline").click();
        h.run();
        h.get_by_label("Risks").click();
        h.run();
        assert_eq!(h.state().session.tab.sel.focus, pyrite_engine::model::Pos::new(2, 0));
        // Properties: edit a value.
        h.get_by_label("Show File Properties").click();
        h.run();
        let field = h
            .get_all_by_role(egui::accesskit::Role::TextInput)
            .find(|n| n.value().as_deref() == Some("draft"))
            .unwrap();
        field.click();
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.get_all_by_role(egui::accesskit::Role::TextInput)
            .find(|n| n.value().as_deref() == Some("draft"))
            .unwrap()
            .type_text("done");
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().session.tab.doc.frontmatter.get("status").map(String::as_str), Some("done"));
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Embeds: a picture shows (at its `|width`), a note's section shows in a frame, a missing
    /// name says so; a line of only embeds shows them in its place until the caret comes.
    #[test]
    fn pictures_and_notes_are_embedded() {
        let (dir, mut s) = vault("embeds");
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
        img.save(dir.join("red.png")).unwrap();
        std::fs::write(dir.join("Part.md"), "# One\nfirst\n# Two\nsecond").unwrap();
        std::fs::write(
            dir.join("Host.md"),
            "top\n![[red.png]]\n![[red.png|20]] and text\n![[Part#Two]]\n![[nowhere.png]]",
        )
        .unwrap();
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": "Host.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
        assert_eq!(e(&h, 1), (vec![("image", egui::vec2(40.0, 20.0))], true));
        let (third, hidden) = e(&h, 2);
        assert_eq!(third, vec![("image", egui::vec2(20.0, 10.0))]);
        assert!(!hidden, "text beside an embed stays");
        assert_eq!(e(&h, 3).0.first().map(|x| x.0), Some("note"));
        assert_eq!(e(&h, 4).0.first().map(|x| x.0), Some("missing"));
        // The caret on the line: its source shows, the picture under it.
        h.state_mut().run("select.set", json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}}));
        h.run();
        assert!(!e(&h, 1).1);
        // Source mode shows no embeds.
        h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
        h.run();
        assert!(e(&h, 2).0.is_empty());
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Mermaid (#18): a fence shows its diagram in place of its code while the caret is
    /// outside it (always in Reading view, never in Source mode); one that can't be drawn
    /// shows why; the theme knows every node painted.
    #[test]
    fn mermaid_fences_show_their_diagram() {
        let text = "top\n```mermaid\ngraph LR\nA-->|go|B((B))\nsubgraph s\nB\nend\n```\n```mermaid\ngraph LR\nA[oops\n```\nend";
        let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
        s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
        let mut h = harness(s);
        h.run();
        let blocks =
            |h: &Harness<'static, App>| -> Vec<usize> { h.state().editor.lines.iter().map(|l| l.block).collect() };
        let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
        let (shown, hidden) = e(&h, 1);
        assert_eq!(shown.first().map(|x| x.0), Some("diagram"));
        assert!(hidden, "the diagram stands for the fence's code");
        assert!(shown[0].1.y > 40.0, "{shown:?}");
        assert!(!blocks(&h).contains(&3), "the fence's other lines are hidden: {:?}", blocks(&h));
        assert_eq!(e(&h, 8).0.first().map(|x| x.0), Some("diagram-error"));
        // The caret in the fence: its source.
        h.state_mut().run("select.set", json!({"anchor": {"block": 3, "off": 1}, "focus": {"block": 3, "off": 1}}));
        h.run();
        assert!(e(&h, 1).0.is_empty());
        assert!(blocks(&h).contains(&3));
        // Reading view: always the diagram; Source mode: never.
        h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
        h.run();
        assert_eq!(e(&h, 1).0.first().map(|x| x.0), Some("diagram"));
        h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
        h.run();
        assert!(e(&h, 1).0.is_empty());
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    }

    /// Math (#18): inline math and a `$$` block are painted as formulas (the block's other
    /// lines hidden) until the caret enters them; the theme knows every node.
    #[test]
    fn math_is_painted_until_edited() {
        let (dir, mut s) = vault("math");
        std::fs::write(dir.join("M.md"), "intro\nArea $\\pi r^2$ and $\\foo$.\n$$\n\\frac{a}{b}\n$$\nend").unwrap();
        s.run("vault.refresh", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "M.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        let placed = |h: &Harness<'static, App>| -> Vec<(usize, usize)> {
            h.state().editor.lines.iter().map(|l| (l.block, l.formulas())).collect()
        };
        let lines = placed(&h);
        assert!(lines.contains(&(1, 2)), "{lines:?}");
        assert!(lines.contains(&(2, 1)), "{lines:?}");
        assert!(!lines.iter().any(|(b, _)| *b == 3 || *b == 4), "the block's other lines: {lines:?}");
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        // The caret in the block shows its source.
        h.state_mut().run("select.set", json!({"anchor": {"block": 3, "off": 0}, "focus": {"block": 3, "off": 0}}));
        h.run();
        let lines = placed(&h);
        assert!(lines.contains(&(2, 0)) && lines.contains(&(3, 0)) && lines.contains(&(4, 0)), "{lines:?}");
        assert!(lines.contains(&(1, 2)), "{lines:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reading view shows a code block's code without its ``` fences (Live Preview keeps them).
    #[test]
    fn reading_view_hides_code_fences() {
        let (dir, mut s) = vault("fences");
        std::fs::write(dir.join("F.md"), "a\n```rust\nfn x() {}\n```\n~~~\n```\n~~~\nb").unwrap();
        s.run("vault.refresh", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "F.md"})).unwrap();
        s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
        let mut h = harness(s);
        h.run();
        let blocks: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
        assert_eq!(blocks, vec![0, 2, 5, 7], "a ``` inside a ~~~ block is code");
        h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
        h.run();
        assert_eq!(h.state().editor.lines.len(), 8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Callouts (#18): the title line shows its title in the type's colour, the body its
    /// text; a folded callout shows only its title until the caret enters it; the theme knows
    /// every node.
    #[test]
    fn callouts_show_their_title_and_fold() {
        let (dir, mut s) = vault("callouts");
        std::fs::write(dir.join("C.md"), "intro\n> [!tip] Remember\n> the **body**\n\n> [!faq]-\n> hidden answer\nend")
            .unwrap();
        s.run("vault.refresh", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "C.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        let shown = |h: &Harness<'static, App>| -> Vec<(usize, String)> {
            h.state().editor.lines.iter().map(|l| (l.block, l.shown_text().to_string())).collect()
        };
        let lines = shown(&h);
        let (slot, after) = (pyrite_engine::render::ICON_SLOT, pyrite_engine::render::ICON_SLOT_AFTER);
        assert!(lines.contains(&(1, format!("{slot}Remember"))), "{lines:?}");
        assert!(lines.contains(&(2, "the body".into())), "{lines:?}");
        assert!(lines.contains(&(4, format!("{slot}Faq{after}"))), "{lines:?}");
        // Each title shows its type's icon; a foldable one its chevron (folded: right).
        let names = |h: &Harness<'static, App>, b| -> Vec<&str> {
            h.state().editor.icons_of(b).into_iter().map(|(n, _)| n).collect()
        };
        assert_eq!(names(&h, 1), vec!["callout-tip"]);
        assert_eq!(names(&h, 4), vec!["callout-question", "chevron-right"]);
        assert!(!lines.iter().any(|(b, _)| *b == 5), "folded: {lines:?}");
        let tip = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.style().color);
        let body = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.style().color);
        assert_ne!(tip, body, "the title takes the type's colour");
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        // A click on the chevron unfolds it in the view; the note's text doesn't change.
        let text = h.state().session.tab.doc.plain_text();
        let chevron = h.state().editor.icons_of(4).get(1).map(|(_, p)| *p).unwrap();
        click(&mut h, chevron);
        h.run();
        assert!(shown(&h).iter().any(|(b, t)| *b == 5 && t.contains("hidden answer")), "{:?}", shown(&h));
        assert_eq!(names(&h, 4), vec!["callout-question", "chevron-down"]);
        assert_eq!(h.state().session.tab.doc.plain_text(), text);
        assert!(!h.state().session.tab.dirty);
        // Reading view: a click anywhere on the title folds it again.
        h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
        h.run();
        let title = h.state().editor.lines.iter().find(|l| l.block == 4).map(|l| l.screen_rect().center()).unwrap();
        click(&mut h, title);
        h.run();
        assert!(!shown(&h).iter().any(|(b, _)| *b == 5), "{:?}", shown(&h));
        h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
        // The caret in the folded callout opens it.
        h.state_mut().run("select.set", json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}}));
        h.run();
        assert!(shown(&h).iter().any(|(b, t)| *b == 5 && t.contains("hidden answer")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Footnotes in Reading view (#18): numbered by first reference, their definitions gathered
    /// at the end under a rule, each with a way back; a click on a number goes to its note and
    /// back. Live Preview keeps labels and places.
    #[test]
    fn reading_view_gathers_footnotes() {
        let (dir, mut s) = vault("footnotes");
        std::fs::write(dir.join("F.md"), "[^b]: Bee.\nOne[^a] two[^b].\n[^a]: Ay.\n[^z]: Unused.\nend").unwrap();
        s.run("vault.refresh", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "F.md"})).unwrap();
        s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
        let mut h = harness(s);
        h.run();
        let shown = |h: &Harness<'static, App>| -> Vec<(usize, String)> {
            h.state().editor.lines.iter().map(|l| (l.block, l.shown_text().to_string())).collect()
        };
        let after = pyrite_engine::render::ICON_SLOT_AFTER;
        assert_eq!(
            shown(&h),
            vec![
                (1, "One1 two2.".into()),
                (4, "end".into()),
                (2, format!("1. Ay.{after}")),
                (0, format!("2. Bee.{after}")),
            ]
        );
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        // The way back goes to the reference's line.
        let back = h.state().editor.icons_of(0).first().map(|(n, p)| (*n, *p)).unwrap();
        assert_eq!(back.0, "footnote-back");
        click(&mut h, back.1);
        assert_eq!(h.state().editor.jumped_to(), Some(1));
        // Live Preview: labels, in place.
        h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
        h.run();
        assert_eq!(shown(&h).iter().map(|(b, _)| *b).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Panes: every pane is painted with its own tab bar; a click in a pane without the focus
    /// gives it the focus (three panes here: A | B over C).
    #[test]
    fn split_panes_show_their_notes() {
        let (dir, mut s) = vault("split");
        std::fs::write(dir.join("C.md"), "# C\ngamma").unwrap();
        s.run("vault.refresh", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("workspace.splitVertical", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
        s.run("workspace.splitHorizontal", &json!({})).unwrap();
        s.run("file.open", &json!({"path": "C.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        // A (left) and B (top right) are painted from their parked tabs, C in the editor.
        assert_eq!(h.state().pane_editors.len(), 2, "two panes without the focus");
        assert!(h.state().pane_editors.values().all(|e| !e.lines.is_empty()), "both painted");
        assert!(!h.state().editor.lines.is_empty());
        // One tab bar per pane: each pane's tab is a button.
        for name in ["A", "B", "C"] {
            let by = egui_kittest::kittest::by().label(name).role(egui::accesskit::Role::Button);
            assert!(h.query_all(by).next().is_some(), "{name}'s tab");
        }
        let first = h.state().session.panes().panes().first().map(|p| p.id).unwrap();
        let at = h.state().pane_editors.get(&first).and_then(|e| e.lines.first()).map(|l| l.rect().center()).unwrap();
        click(&mut h, at);
        h.run();
        assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")), "A's pane is active");
        assert_eq!(h.state().pane_editors.len(), 2);
        // Resized: the left pane takes three quarters, B's tab (right) moves right.
        let width = |h: &Harness<'static, App>| {
            let by = egui_kittest::kittest::by().label("B").role(egui::accesskit::Role::Button);
            // B's tab, not the format bar's Bold button.
            h.query_all(by).map(|n| n.rect()).filter(|r| r.top() < 100.0).map(|r| r.left()).fold(f32::MIN, f32::max)
        };
        let before = width(&h);
        h.state_mut().run("workspace.resizeSplit", json!({"split": [], "sizes": [3, 1]}));
        h.run();
        assert!(width(&h) > before + 50.0, "{before} → {}", width(&h));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BUGS.md « Menu déroulant bouton droit sur texte sélectionné » : a right click on the
    /// selection opens the editor's menu (links, Format, Paragraph, Insert, clipboard) and its
    /// rows run on the selection; a right click elsewhere moves the caret first.
    #[test]
    fn a_right_click_in_the_note_opens_the_editor_menu() {
        let (dir, mut s) = vault("editor-menu");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("select.text", &json!({"text": "alpha"})).unwrap();
        let mut h = harness(s);
        h.run();
        let secondary = |h: &mut Harness<'static, App>, p: egui::Pos2| {
            h.hover_at(p);
            h.run();
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            h.run();
        };
        let line = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.screen_rect()).expect("alpha");
        secondary(&mut h, egui::pos2(line.left() + 12.0, line.center().y));
        assert!(!h.state().session.tab.sel.is_collapsed(), "the selection stays");
        for label in ["Add link", "Add external link", "Format", "Paragraph", "Insert", "Cut", "Copy", "Paste"] {
            h.get_by_label(label);
        }
        h.get_by_label("Format").hover();
        h.run();
        h.get_all_by_label("Bold").last().expect("the menu row").click();
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\n**alpha**");
        // Outside the selection: the caret moves there, nothing is selected.
        let heading = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.screen_rect()).expect("A");
        secondary(&mut h, egui::pos2(heading.right() - 4.0, heading.center().y));
        assert!(h.state().session.tab.sel.is_collapsed());
        assert!(h.query_by_label("Add link").is_none());
        h.get_by_label("Format");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Closing and reopening the window: the active tab and each note's caret come back
    /// (owner's request, 2026-10-21).
    #[test]
    fn the_active_tab_and_carets_come_back_after_closing() {
        let (dir, mut s) = vault("reopen");
        s.remember_workspace();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("file.open", &json!({"path": "sub/B.md", "newTab": true})).unwrap();
        let mut h = harness(s);
        h.run();
        // Back to A from the tab bar, caret on "alpha"'s end.
        h.state_mut().tab_ask(tabs::TabAsk::Activate(0));
        h.run();
        h.state_mut().run("caret.docEnd", json!({}));
        h.run();
        h.state_mut().save_on_exit();
        drop(h);
        let mut t = Session::new(pyrite_engine::model::Document::new());
        t.remember_workspace();
        t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        let mut h = harness(t);
        h.run();
        let s = &h.state().session;
        assert_eq!(s.tabs().len(), 2);
        assert_eq!(s.active_tab(), 0, "{:?}", s.tabs());
        assert_eq!(s.tab.doc.plain_text(), "# A\nalpha");
        assert_eq!(s.tab.sel, pyrite_engine::Selection::caret(s.tab.doc.end()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// File recovery: Open Local History lists the note's snapshots and puts one back.
    #[test]
    fn local_history_restores_a_snapshot() {
        let (dir, mut s) = vault("history");
        s.snapshots = Some(dir.join(".cache-recovery"));
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": " beta"})).unwrap();
        s.run("file.save", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        h.state_mut().run("recovery.list", json!({}));
        h.run();
        // The note before Pyrite saved it (the save itself is within the 5-minute interval, and
        // is the file on disk anyway).
        let n = h.state().history.as_ref().map(|w| w.snapshots.len());
        assert_eq!(n, Some(1));
        let oldest = h.state().history.as_ref().and_then(|w| w.snapshots.last().map(|s| s.0));
        h.state_mut().history.as_mut().unwrap().selected = oldest;
        h.run();
        h.get_by_label("Restore this version").click();
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
        assert!(h.state().history.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// bugs/Renommage.md: renaming shows the current name (greyed) and the new name selected
    /// whole, so typing replaces it; no JSON. F2 asks the same about the open note.
    #[test]
    fn rename_asks_for_a_name_not_json() {
        let (dir, mut s) = vault("rename-dialog");
        s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        h.key_press(Key::F2);
        h.run();
        h.run();
        assert!(h.state().palette.is_none(), "no JSON form");
        let r = h.state().rename.as_ref().expect("the dialog");
        assert_eq!((r.from.as_str(), r.name.as_str()), ("sub/B.md", "B"));
        // The new name is selected: typing replaces it.
        h.event(egui::Event::Text("Bee".into()));
        h.run();
        assert_eq!(h.state().rename.as_ref().map(|r| r.new_name.as_str()), Some("Bee"));
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().rename.is_none());
        assert!(dir.join("sub/Bee.md").exists() && !dir.join("sub/B.md").exists());
        // From the explorer's menu, about another note.
        h.state_mut().panel_ask(Ask::Rename("A.md".into()));
        h.run();
        h.get_by_label("Cancel").click();
        h.run();
        assert!(h.state().rename.is_none() && dir.join("A.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// bugs/Renommage.md: the note's name shows on top as an H1 title, without `.md`; editing
    /// it renames the file (Escape gives up); the setting hides it.
    #[test]
    fn the_inline_title_renames_the_note() {
        let (dir, mut s) = vault("inline-title");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        let rect = h.state().editor.title_rect.expect("a title on top");
        click(&mut h, rect.center());
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(egui::Event::Text("Alpha".into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        h.run();
        assert!(dir.join("Alpha.md").exists() && !dir.join("A.md").exists());
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha", "the text is untouched");
        assert!(!h.state().session.tab.dirty);
        h.state_mut().run("appearance.toggleInlineTitle", json!({"value": false}));
        h.state_mut().editor.title_rect = None;
        h.run();
        assert!(h.state().editor.title_rect.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// bugs/Nom de fichier : un Slash ne doit pas pouvoir être entré — a `/` (or `:`…) typed
    /// in the title never entered it; before, the rename failed on Enter and the title went
    /// back to the old name, losing what was typed.
    #[test]
    fn the_inline_title_refuses_a_slash() {
        let (dir, mut s) = vault("title-slash");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        let rect = h.state().editor.title_rect.expect("a title on top");
        click(&mut h, rect.center());
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(egui::Event::Text("Plan/B".into()));
        h.run();
        h.event(egui::Event::Text(": v2".into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        h.run();
        assert!(dir.join("PlanB v2.md").exists(), "renamed without the refused characters");
        assert!(!dir.join("A.md").exists() && !dir.join("Plan").exists());
        // A name made elsewhere with a `:` stays as it is when the title is only visited.
        std::fs::write(dir.join("Q: old.md"), "text").unwrap();
        h.state_mut().run("vault.refresh", json!({}));
        h.state_mut().run("file.open", json!({"path": "Q: old.md"}));
        h.run();
        let rect = h.state().editor.title_rect.expect("a title on top");
        click(&mut h, rect.center());
        h.run();
        click(&mut h, rect.center() + egui::vec2(0.0, 120.0));
        h.run();
        h.run();
        assert!(dir.join("Q: old.md").exists(), "not renamed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
        h.hover_at(from);
        h.run();
        h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.run();
        for k in 1..=6 {
            let p = from + (to - from) * (k as f32 / 6.0);
            h.event(egui::Event::PointerMoved(p));
            h.run();
        }
        h.event(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.run();
        h.run();
    }

    /// Canvas: cards are moved by dragging, joined by dragging from a side dot, written in after
    /// a double-click on the board; Delete removes the selected card; Mod+Z undoes.
    #[test]
    fn the_canvas_board_moves_connects_and_writes() {
        let (dir, mut s) = vault("board");
        s.run("canvas.new", &json!({"name": "Board"})).unwrap();
        let a =
            s.run("canvas.addCard", &json!({"text": "A", "x": 0, "y": 0})).unwrap()["id"].as_str().unwrap().to_string();
        let b = s.run("canvas.addCard", &json!({"text": "B", "x": 400, "y": 0})).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let mut h = harness(s);
        h.run();
        h.run();
        let card = |h: &Harness<'static, App>, id: &str| {
            h.state().session.tab.canvas.as_ref().unwrap().canvas.card(id).cloned().unwrap()
        };
        // Move A down by dragging its middle.
        let ra = h.state().board.screen_rect(&h.state().session, &a).unwrap();
        drag(&mut h, ra.center(), ra.center() + egui::vec2(0.0, 40.0));
        assert!(card(&h, &a).y > 10, "A moved: {}", card(&h, &a).y);
        // Join A to B from A's right dot.
        let ra = h.state().board.screen_rect(&h.state().session, &a).unwrap();
        let rb = h.state().board.screen_rect(&h.state().session, &b).unwrap();
        h.hover_at(ra.center());
        h.run();
        drag(&mut h, ra.right_center(), rb.center());
        let edges = h.state().session.tab.canvas.as_ref().unwrap().canvas.edges.clone();
        assert_eq!(edges.len(), 1, "an arrow");
        assert_eq!((edges[0].from_node.as_str(), edges[0].to_node.as_str()), (a.as_str(), b.as_str()));
        // Delete B (its arrow goes), then undo.
        let rb = h.state().board.screen_rect(&h.state().session, &b).unwrap();
        click(&mut h, rb.center());
        h.run();
        h.key_press(Key::Delete);
        h.run();
        assert!(h.state().session.tab.canvas.as_ref().unwrap().canvas.card(&b).is_none());
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
        assert!(h.state().session.tab.canvas.as_ref().unwrap().canvas.card(&b).is_some());
        // The board's Add card button makes a card and writes in it.
        h.get_by_label("Add card (double-click the board)").click();
        h.run();
        h.run();
        assert_eq!(h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.len(), 3);
        assert!(h.state().board.is_editing());
        h.event(egui::Event::Text("Hello".into()));
        h.run();
        // The board's empty top left (right of the ribbon and the file explorer).
        click(&mut h, egui::pos2(300.0, 120.0));
        h.run();
        let texts: Vec<String> =
            h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.iter().filter_map(|n| n.text.clone()).collect();
        assert!(texts.contains(&"Hello".to_string()), "{texts:?}");
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file explorer lists the vault; a click opens the note; its backlinks show.
    #[test]
    fn the_explorer_opens_notes_and_the_backlinks_follow() {
        let (dir, s) = vault("explorer");
        let mut h = harness(s);
        h.run();
        h.get_by_label("A").click();
        h.run();
        assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
        // The backlinks panel names B (in the explorer too: two "B" rows).
        assert_eq!(h.get_all_by_label("B").count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tab_titles(h: &Harness<'static, App>) -> Vec<String> {
        h.state().session.tabs().into_iter().map(|t| t.title).collect()
    }

    /// Tabs from the window: a middle click in the explorer opens a new tab, `+` an empty one
    /// (which shows what to do and takes no typing), Mod+1 and Ctrl+Tab switch, Mod+W closes,
    /// a tab's close button too.
    #[test]
    fn tabs_open_switch_and_close_from_the_window() {
        let (dir, mut s) = vault("tabs");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        // The explorer's row comes first (the backlinks panel names B too).
        let p = h.get_all_by_label("B").next().unwrap().rect().center();
        h.hover_at(p);
        h.run();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.run();
        assert_eq!(tab_titles(&h), ["A", "B"]);
        h.get_by_label("New tab").click();
        h.run();
        assert_eq!(tab_titles(&h), ["A", "B", "New tab"]);
        h.get_by_label("No file is open");
        h.event(egui::Event::Text("typed".into()));
        h.run();
        assert!(h.state().session.tab_is_empty());
        h.key_press_modifiers(Modifiers::COMMAND, Key::Num1);
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
        h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
        h.run();
        assert_eq!(h.state().session.active_tab(), 1);
        h.key_press_modifiers(Modifiers::COMMAND, Key::W);
        h.run();
        assert_eq!(tab_titles(&h), ["A", "New tab"]);
        // The active tab's close button.
        h.get_by_label("Close New tab").click();
        h.run();
        assert_eq!(tab_titles(&h), ["A"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The toolbar: notes, history, the palette, the settings, the view; no theme button. The
    /// formatting bar holds the Markdown buttons; Settings › Editor hides it.
    #[test]
    fn the_formatting_bar_is_hidden_from_the_settings() {
        let mut s = Session::new(sample_document());
        s.run("select.text", &json!({"text": "command"})).unwrap();
        let mut h = harness(s);
        h.run();
        for label in ["New Note", "Undo", "Redo", "Open Command Palette", "Open Settings", "Toggle Reading View"] {
            h.get_by_label(label);
        }
        assert!(h.query_by_label("Toggle Light/Dark Mode").is_none());
        for label in ["Italic", "Heading", "Quote", "Bulleted List", "To-do List", "Code Block", "Insert Wikilink"] {
            h.get_by_label(label);
        }
        h.get_by_label("Italic").click();
        h.run();
        assert!(h.state().session.tab.doc.block(1).is_some_and(|b| b.text.contains("*command*")));
        // Mod+, opens the settings (a command); the Editor section's checkbox hides the bar.
        h.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
        h.run();
        assert!(h.state().settings.is_some());
        h.get_by_label("Editor").click();
        h.run();
        h.get_by_label("Show formatting bar").click();
        h.run();
        assert!(!h.state().session.appearance.format_bar);
        assert!(h.query_by_label("Italic").is_none());
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().settings.is_none());
    }

    /// Typing `[[` lists the notes; typing narrows them, Down and Enter write the link;
    /// Escape closes the list and Enter is a line break again.
    #[test]
    fn typing_a_link_offers_the_notes() {
        let (dir, mut s) = vault("suggest");
        std::fs::write(dir.join("Bravo.md"), "").unwrap();
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        h.event(egui::Event::Text(" [[".into()));
        h.run();
        assert!(h.state().suggest.is_open());
        h.event(egui::Event::Text("b".into()));
        h.run();
        let names: Vec<String> = h.state().suggest.items.iter().map(|i| i.name.clone()).collect();
        assert_eq!(names, ["B", "Bravo"]);
        h.key_press(Key::ArrowDown);
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha [[Bravo]]");
        assert!(!h.state().suggest.is_open());

        h.event(egui::Event::Text(" [[".into()));
        h.run();
        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().suggest.is_open());
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha [[Bravo]] [[\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Insert Template from the palette lists the templates; Enter on one inserts it.
    #[test]
    fn insert_template_offers_the_templates() {
        let (dir, mut s) = vault("templates");
        std::fs::create_dir_all(dir.join("Templates")).unwrap();
        std::fs::write(dir.join("Templates/Daily.md"), "## {{title}}\n").unwrap();
        std::fs::write(dir.join("Templates/Meeting.md"), "meeting\n").unwrap();
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("templates.setFolder", &json!({"folder": "Templates"})).unwrap();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        h.state_mut().run("tools.insertTemplate", json!({}));
        h.run();
        let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
        assert_eq!(items, Some(vec!["Daily".to_string(), "Meeting".to_string()]));
        // The palette's field (the note's title is a text field too).
        h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("ting");
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().palette.is_none());
        assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalphameeting");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A text setting runs its command when typing ends (Enter), not at each key.
    #[test]
    fn a_text_setting_runs_its_command_on_enter() {
        let mut h = harness(Session::new(sample_document()));
        h.run();
        h.state_mut().run("workspace.openSettings", json!({}));
        h.run();
        h.get_by_label("Files and links").click();
        h.run();
        // The first text field of the section: the folder for new notes.
        h.get_all_by_role(egui::accesskit::Role::TextInput).next().unwrap().click();
        h.run();
        h.get_all_by_role(egui::accesskit::Role::TextInput).next().unwrap().type_text("Inbox");
        h.run();
        assert_eq!(h.state().session.options.new_note_folder, "");
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().session.options.new_note_folder, "Inbox");
        assert_eq!(h.state().session.options.new_note_location, pyrite_engine::options::NewNoteLocation::Folder);
    }

    /// Mod+O: the Quick Switcher finds a note by name, Enter opens it.
    #[test]
    fn the_quick_switcher_opens_a_note() {
        let (dir, s) = vault("switcher");
        let mut h = harness(s);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::O);
        h.run();
        assert!(h.state().palette.as_ref().is_some_and(|p| p.notes));
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("b");
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("sub/B.md")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Typing in a note with a file saves it once typing pauses.
    #[test]
    fn notes_are_saved_after_a_pause_in_typing() {
        let (dir, mut s) = vault("autosave");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        let mut h = harness(s);
        h.input_mut().time = Some(10.0);
        h.run();
        h.event(egui::Event::Text("!".into()));
        h.step();
        assert!(h.state().session.tab.dirty);
        h.input_mut().time = Some(11.0);
        h.step();
        assert!(h.state().session.tab.dirty, "saved too early");
        h.input_mut().time = Some(12.5);
        h.step();
        assert!(!h.state().session.tab.dirty);
        assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha!\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BUGS.md « Une note modifiée hors de Pyrite » : autosave never writes over a change made
    /// by another program; the window asks, and "Keep both" keeps each version.
    #[test]
    fn autosave_asks_before_overwriting_an_outside_change() {
        let (dir, mut s) = vault("outside");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        let mut h = harness(s);
        h.input_mut().time = Some(10.0);
        h.run();
        h.event(egui::Event::Text("!".into()));
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("A.md"), "theirs\n").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
        std::fs::File::options().write(true).open(dir.join("A.md")).unwrap().set_modified(later).unwrap();
        h.input_mut().time = Some(12.5);
        h.step();
        h.step();
        assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "theirs\n");
        assert!(h.state().session.disk.conflict.is_some());
        h.get_by_label("Keep both").click();
        h.run();
        assert!(h.state().session.disk.conflict.is_none());
        assert_eq!(h.state().session.tab.doc.plain_text(), "theirs");
        let copies: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().to_str().map(String::from))
            .filter(|n| n.contains("(conflict"))
            .collect();
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert_eq!(std::fs::read_to_string(dir.join(&copies[0])).unwrap(), "# A\nalpha!\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The explorer's New note button creates `Untitled.md` and opens it; Delete asks first and
    /// sends the note to the vault's trash.
    #[test]
    fn notes_are_created_and_deleted_from_the_explorer() {
        let (dir, s) = vault("manage");
        let mut h = harness(s);
        h.run();
        h.get_by_label("New note").click();
        h.run();
        assert!(dir.join("Untitled.md").exists());
        assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Untitled.md")));
        h.state_mut().panel_ask(Ask::Delete("A.md".into()));
        h.run();
        assert!(dir.join("A.md").exists(), "deleted before confirming");
        h.get_by_label("Delete").click();
        h.run();
        assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without a vault, "Open a vault…" shows the folder picker; a folder opens as the vault.
    #[test]
    fn the_vault_picker_opens_a_folder() {
        let (dir, _) = vault("picker");
        let mut h = harness(Session::new(sample_document()));
        h.run();
        h.get_by_label("Open a vault…").click();
        h.run();
        assert!(h.state().picker.is_some());
        // Browse a folder of our own: the system's temporary folder may hold any number of
        // folders, and the one to click could be scrolled out of sight.
        h.state_mut().browse(Some(dir.to_str().unwrap().to_string()));
        h.run();
        h.get_by_label("sub").click();
        h.run();
        h.get_by_label("Open this folder").click();
        h.run();
        assert!(h.state().picker.is_none());
        assert_eq!(h.state().session.vault_root.as_deref(), Some(dir.join("sub").canonicalize().unwrap().as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With the system's folder dialog, the picker offers it first: the folder it gives opens as
    /// the vault; cancelling it leaves the picker open.
    #[test]
    fn the_vault_picker_offers_the_system_dialog() {
        let mut h = harness(Session::new(sample_document()));
        h.state_mut().pick_folder = Some(|_| None);
        h.state_mut().browse(None);
        h.run();
        h.get_by_label("Open folder as vault…").click();
        h.run();
        assert!(h.state().picker.is_some() && h.state().session.vault_root.is_none());
        h.state_mut().pick_folder = Some(|_| {
            let (dir, _) = vault("system-dialog");
            Some(dir)
        });
        h.get_by_label("Open folder as vault…").click();
        h.run();
        assert!(h.state().picker.is_none());
        let root = h.state().session.vault_root.clone().unwrap();
        assert!(root.to_string_lossy().contains("system-dialog"), "{root:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The picker lists the vaults opened lately first: a click reopens one; "Remove from list"
    /// forgets it (its folder stays).
    #[test]
    fn the_vault_picker_offers_the_recent_vaults() {
        let (dir, _) = vault("recent");
        let list = dir.with_extension("cache").join(pyrite_engine::recent::FILE);
        let _ = std::fs::remove_dir_all(list.parent().unwrap());
        let mut s = Session::new(sample_document());
        s.recent_vaults = Some(list.clone());
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.vault_root = None;
        let mut h = harness(s);
        h.run();
        h.get_by_label("Open a vault…").click();
        h.run();
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        assert!(h.query_by_label("Recent vaults").is_some());
        h.get_all_by_label(&name).next().unwrap().click();
        h.run();
        assert!(h.state().picker.is_none());
        assert_eq!(h.state().session.vault_root.as_deref(), Some(dir.canonicalize().unwrap().as_path()));
        // The left panel's vault switcher: Manage vaults… is the picker.
        h.get_by_label("Switch vault").click();
        h.run();
        h.get_by_label("Manage vaults…").click();
        h.run();
        assert!(h.query_by_label(&format!("{name}   (open)")).is_some());
        h.get_by_label("Remove from list").click();
        h.run();
        assert!(h.query_by_label("Recent vaults").is_none());
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(list.parent().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BUGS.md: Down moves to the next visual row, and Up comes back.
    #[test]
    fn up_and_down_move_the_caret_between_lines() {
        let mut s = Session::new(sample_document());
        s.run("select.set", &json!({"anchor": {"block": 1, "off": 3}})).unwrap();
        let mut h = harness(s);
        h.run();
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(h.state().session.tab.sel.focus.block, 2);
        h.key_press(Key::ArrowUp);
        h.run();
        assert_eq!(h.state().session.tab.sel.focus.block, 1);
        assert_eq!(h.state().session.tab.sel.focus.off, 3);
    }

    /// BUGS.md: Ctrl+arrows move by word and paragraph, Ctrl+Shift extends, Ctrl+Backspace
    /// and Ctrl+Delete delete a word.
    #[test]
    fn ctrl_keys_move_and_delete_by_word_and_paragraph() {
        let mut s = Session::new(pyrite_engine::model::Document::from_text("one two three\n\nnext para").unwrap());
        s.run("caret.docStart", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        let focus = |h: &egui_kittest::Harness<'_, App>| h.state().session.tab.sel.focus;
        h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowRight);
        h.run();
        assert_eq!((focus(&h).block, focus(&h).off), (0, 3));
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowRight);
        h.run();
        assert_eq!(h.state().session.selected_text(), " two");
        h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowLeft);
        h.run();
        assert_eq!((focus(&h).block, focus(&h).off), (0, 4));
        h.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
        h.run();
        assert_eq!((focus(&h).block, focus(&h).off), (2, 0));
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
        h.run();
        assert_eq!((focus(&h).block, focus(&h).off), (0, 0));
        assert_eq!(h.state().session.tab.sel.anchor.block, 2);
        h.key_press(Key::ArrowLeft);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::Delete);
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), " two three\n\nnext para");
        h.key_press_modifiers(Modifiers::COMMAND, Key::End);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::Backspace);
        h.run();
        assert_eq!(h.state().session.tab.doc.plain_text(), " two three\n\nnext ");
    }

    /// BUGS.md: the palette's arrows move the selection, Enter runs the command.
    #[test]
    fn the_palette_moves_with_arrows_and_runs_with_enter() {
        let mut h = harness(Session::new(sample_document()));
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        h.run();
        assert!(h.state().palette.is_some());
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("light/dark");
        h.run();
        h.key_press(Key::ArrowDown);
        h.key_press(Key::ArrowUp);
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().palette.is_none());
        assert_eq!(h.state().session.appearance.scheme, pyrite_engine::style::Scheme::Dark);
    }

    /// A command with required parameters asks for them instead of running with none.
    #[test]
    fn the_palette_asks_for_required_parameters() {
        let mut s = Session::new(sample_document());
        s.run("select.text", &json!({"text": "command"})).unwrap();
        let mut h = harness(s);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        h.run();
        h.get_by_role(egui::accesskit::Role::TextInput).type_text("Replace in File");
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().palette.as_ref().is_some_and(|p| p.params.is_some()));
        let before = h.state().session.tab.doc.plain_text();
        assert!(before.contains("command"));
    }

    /// Bug "Barre supérieure fusionnée": one bar at the top holds the left panel's toggle, the
    /// tabs and the right panel's toggle; the toggles collapse the panels (commands) and the
    /// ribbon stays, down the left side under the left toggle, with Settings and Help at its
    /// foot while the panel is collapsed.
    #[test]
    fn the_title_bar_holds_the_tabs_and_the_panel_toggles() {
        let (dir, mut s) = vault("titlebar");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        let bar = h.state().title_rect.unwrap().bottom();
        // The tab is in the title bar, right of the explorer (the explorer has an "A" too).
        let tab_of = |h: &Harness<'static, App>| {
            let top: Vec<egui::Rect> =
                h.get_all_by_label("A").map(|n| n.rect()).filter(|r| r.bottom() <= bar + 0.5).collect();
            assert_eq!(top.len(), 1, "{top:?}");
            top[0]
        };
        let tab = tab_of(&h);
        assert!(tab.bottom() <= bar + 0.5, "the tab {tab:?} is in the title bar ({bar})");
        assert!(tab.left() > 200.0, "{tab:?}");
        let new_tab = h.get_by_label("New tab").rect();
        assert!(new_tab.bottom() <= bar + 0.5);
        // The left toggle is above the ribbon, whose buttons run down.
        let toggle = h.get_by_label("Toggle Left Sidebar").rect();
        let ribbon: Vec<egui::Rect> = ["New Note", "Undo", "Redo", "Open Quick Switcher", "Open Today's Daily Note"]
            .iter()
            .map(|l| h.get_by_label(l).rect())
            .collect();
        assert!(toggle.bottom() <= bar + 0.5);
        for (above, below) in std::iter::once(&toggle).chain(&ribbon).zip(&ribbon) {
            assert!((above.center().x - below.center().x).abs() < 1.0, "{above:?} over {below:?}");
            assert!(above.bottom() <= below.top(), "{above:?} over {below:?}");
        }
        for label in ["New Canvas", "Open Command Palette", "Open Graph", "Toggle Right Sidebar", "Toggle Reading View"]
        {
            h.get_by_label(label);
        }
        // Settings and Help: once each, at the left panel's foot.
        assert_eq!(h.get_all_by_label("Open Settings").count(), 1);
        assert!(h.get_by_label("Open Help").rect().top() > 400.0);
        // Collapse the left panel: the ribbon stays, Settings and Help go to its foot.
        h.get_by_label("Toggle Left Sidebar").click();
        h.run();
        assert!(!h.state().session.workspace.left_sidebar);
        assert!(h.query_by_label("Manage vaults…").is_none());
        let foot = h.get_by_label("Open Settings").rect();
        assert!((foot.center().x - toggle.center().x).abs() < 1.0 && foot.top() > 400.0, "{foot:?}");
        assert!((h.get_by_label("New Note").rect().center().x - toggle.center().x).abs() < 1.0);
        // The tab follows its pane, now along the ribbon.
        assert!(tab_of(&h).left() < 100.0);
        h.get_by_label("Toggle Left Sidebar").click();
        h.run();
        assert!(h.state().session.workspace.left_sidebar);
        h.get_by_label("Toggle Right Sidebar").click();
        h.run();
        assert!(!h.state().session.workspace.right_sidebar);
        assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Panes side by side both have their tabs in the title bar; a pane under another keeps
    /// its own tab bar.
    #[test]
    fn panes_along_the_top_have_their_tabs_in_the_title_bar() {
        let (dir, mut s) = vault("titlebar-panes");
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        s.run("workspace.splitVertical", &json!({})).unwrap();
        let mut h = harness(s);
        h.run();
        let bar = h.state().title_rect.unwrap().bottom();
        // The New Tab buttons (square; the split's empty tab is called "New tab" too).
        let buttons = |h: &Harness<'static, App>| -> Vec<egui::Rect> {
            h.get_all_by_label("New tab").map(|n| n.rect()).filter(|r| r.width() < 40.0).collect()
        };
        let tops = buttons(&h);
        assert_eq!(tops.len(), 2);
        assert!(tops.iter().all(|r| r.bottom() <= bar + 0.5), "{tops:?}");
        h.state_mut().session.run("workspace.splitHorizontal", &json!({})).unwrap();
        h.run();
        let mut all = buttons(&h);
        all.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(all.len(), 3);
        assert!(all[1].bottom() <= bar + 0.5 && all[2].top() > bar + 50.0, "{all:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The ribbon's daily note and canvas buttons: today's note (YYYY-MM-DD), a new board.
    #[test]
    fn the_ribbon_opens_the_daily_note_and_a_new_canvas() {
        let (dir, s) = vault("ribbon");
        let mut h = harness(s);
        h.run();
        h.get_by_label("Open Today's Daily Note").click();
        h.run();
        let name =
            h.state().session.tab.path.as_ref().and_then(|p| p.file_name()).unwrap().to_string_lossy().into_owned();
        let date = name.strip_suffix(".md").unwrap();
        assert!(date.len() == 10 && date.chars().nth(4) == Some('-') && date.chars().nth(7) == Some('-'), "{name}");
        assert!(dir.join(&name).exists());
        h.get_by_label("New Canvas").click();
        h.run();
        assert!(h.state().session.tab.canvas.is_some());
        assert!(dir.join("Untitled.canvas").exists());
        h.get_by_label("Open Quick Switcher").click();
        h.run();
        assert!(h.state().palette.as_ref().is_some_and(|p| p.notes));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The left panel's foot: the vault switcher lists the vaults opened, then Manage vaults…
    /// (the vault picker); Help opens its window, which runs a command it names.
    #[test]
    fn the_left_panel_ends_with_the_vault_switcher_help_and_settings() {
        let (dir, mut s) = vault("footer");
        let other = std::env::temp_dir().join(format!("pyrite-ui-footer-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&other);
        std::fs::create_dir_all(&other).unwrap();
        s.recent_vaults = Some(other.join("vaults.json"));
        s.run("vault.open", &json!({"path": other.to_str().unwrap()})).unwrap();
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": "A.md"})).unwrap();
        let mut h = harness(s);
        h.run();
        h.get_by_label("Switch vault").click();
        h.run();
        let other_name = other.file_name().unwrap().to_string_lossy().into_owned();
        h.get_by_label(&other_name).click();
        h.run();
        assert_eq!(h.state().session.vault_root.as_deref(), Some(other.canonicalize().unwrap().as_path()));
        // The other vault's note is gone with its vault (bug "changer de coffre").
        assert!(h.state().session.tab.path.is_none() && h.state().session.tab_is_empty());
        assert_eq!(h.state().session.tab_count(), 1);
        h.get_by_label("Switch vault").click();
        h.run();
        h.get_by_label("Manage vaults…").click();
        h.run();
        assert!(h.state().picker.is_some());
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().picker.is_none());
        h.get_by_label("Open Help").click();
        h.run();
        assert!(h.state().help.is_some());
        h.get_by_label("Mod+Shift+P");
        h.get_all_by_label("Open Command Palette").last().unwrap().click();
        h.run();
        assert!(h.state().help.is_none());
        assert!(h.state().palette.is_some());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// Without the system's frame, the title bar has the window's buttons; each is a command
    /// the window carries out.
    #[test]
    fn the_window_buttons_minimize_maximize_and_close() {
        let mut h = harness(Session::new(sample_document()));
        h.run();
        assert!(h.query_by_label("Minimize Window").is_none(), "only without the system's frame");
        h.state_mut().frameless = true;
        h.run();
        for (label, want) in [
            ("Minimize Window", egui::ViewportCommand::Minimized(true)),
            ("Maximize or Restore Window", egui::ViewportCommand::Maximized(true)),
            ("Close Window", egui::ViewportCommand::Close),
        ] {
            h.get_by_label(label).click();
            h.step();
            h.step();
            let sent = &h.output().viewport_output.get(&egui::ViewportId::ROOT).unwrap().commands;
            assert!(sent.contains(&want), "{label}: {sent:?}");
            h.run();
        }
    }

    /// The canvas board's buttons are big; Add media from vault offers the vault's pictures,
    /// PDFs, sounds and videos, and puts the one chosen on the board.
    #[test]
    fn the_canvas_adds_a_medium_of_the_vault() {
        let (dir, mut s) = vault("board-media");
        std::fs::write(dir.join("photo.png"), b"not really a png").unwrap();
        s.run("canvas.new", &json!({"name": "Board"})).unwrap();
        let mut h = harness(s);
        h.run();
        let button = h.get_by_label("Add media from vault").rect();
        assert!(button.width() >= 60.0, "{button:?}");
        h.get_by_label("Add media from vault").click();
        h.run();
        let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
        assert_eq!(items, Some(vec!["photo.png".to_string()]));
        h.key_press(Key::Enter);
        h.run();
        let nodes = h.state().session.tab.canvas.as_ref().unwrap().canvas.nodes.clone();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].file.as_deref(), Some("photo.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
