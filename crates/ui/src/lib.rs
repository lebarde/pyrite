//! L6: the window, and nothing but the window. It reads [`Session`] state and runs commands by
//! id; it holds no document logic, so anything it can do, an agent can do without it. Every
//! colour, font and spacing comes from the session's CSS theme through [`look::Look`]; icons are
//! drawn in code.
//!
//! # Where to start reading
//!
//! `frame` is one frame from top to bottom, and the map of everything else. [`App`] is
//! defined here with `run` (a command, then what the window opens for it) and autosave. The rest
//! of `impl App` is spread by job: the title bar (`titlebar`), the ribbon and the formatting bar
//! (`bars`), the panes and their tabs (`panes`, `tabs`), the side panels (`shell`, `panels`), the
//! keyboard (`keys`), the command palette and Quick Switcher (`palette`), the dialogs (`dialogs`),
//! the settings window (`settings`).
//!
//! # An immediate-mode window
//!
//! egui redraws everything at each frame from the state as it is: no widget tree to keep in step
//! with the session, so the window can't disagree with it. The price is that a frame must stay
//! under 16 ms however large the vault, and the rule that pays it is in `AGENTS.md`: **a view
//! never does work proportional to the vault or the note at every frame**. The editor lays out
//! only the lines in view ([`editor`]), panels draw only the rows in view, and what is costly is
//! kept until what it depends on changes (`docs/performance.md` has the measures).
//!
//! # What keeps it honest
//!
//! Tests drive the real window headless with kittest: real clicks and keys, the same frame
//! code. `the_ui_only_paints_nodes_of_the_vocabulary` refuses a colour that doesn't come from the
//! theme's tree.

pub mod bars;
pub mod bases;
mod beside;
mod bidi;
mod bookmarks;
pub mod button;
pub mod canvas;
mod canvas_menu;
pub mod chat;
pub mod editor;
mod embedding_models;
pub mod embeds;
mod export_pdf;
pub mod film;
pub mod font_preview;
pub mod graph;
pub mod icons;
mod in_view;
mod kinetic;
mod lands;
mod lightbox;
mod lines;
pub mod look;
pub mod map;
mod map_work;
pub mod media;
pub mod menu;
pub mod mermaid;
mod mirror;
pub mod models;
mod navbar;
pub mod panels;
pub mod params;
pub mod props;
pub mod query_block;
pub mod record;
mod related;
mod remote;
mod rows;
pub mod settings;
mod sheet;
pub mod shell;
mod slide;
mod slides;
pub mod sound;
mod spelling;
pub mod suggest;
mod swipe;
mod switch;
pub mod tabs;
mod terminal;
pub mod titlebar;
pub mod transition;

mod dialogs;
mod dock;
mod frame;
mod hotkeys;
pub mod keys;
mod pairs;
mod palette;
mod panes;
mod preview;
pub mod table_picker;
pub mod widgets;
mod windows;

use dialogs::{History, Rename};
pub use keys::shortcut_name;
use palette::{Choices, Palette, media_list};
use pyrite_i18n::{fill, tr, trc, trn};
pub use terminal::TerminalKeyboard;

use std::sync::mpsc::{Receiver, Sender};

use egui::{Color32, Stroke};
use pyrite_engine::keymap::Mode as KeyMode;
use pyrite_engine::render::Mode;
use pyrite_engine::shows::{Dialog, List, Shows};
use pyrite_engine::style::Node;
use pyrite_engine::{CmdError, Session};
use serde_json::{Value, json};

use crate::editor::{Action, Editor};
use crate::look::{Look, color};
use crate::shell::{Ask, Backlinks, Explorer};
use crate::tabs::TabAsk;

/// Seconds without typing before a note with a file is saved (Obsidian saves as you type).
pub const AUTOSAVE_AFTER: f64 = 2.0;

/// A control-channel request the window must answer on its own thread.
pub struct ControlRequest {
    /// The request, as [`Handler`] takes it.
    pub request: Value,
    /// Where the answer goes; the thread that serves the agent waits for it.
    pub reply: Sender<Value>,
}

/// A note for another app, through the system's share sheet ([`App::take_share_request`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// Its name (the subject of a mail, say).
    pub title: String,
    /// Its Markdown.
    pub text: String,
}

/// How a request is answered (the desktop app passes the agent crate's `protocol::handle`).
pub type Handler = fn(&mut Session, &Value) -> Value;

/// The window: a [`Session`], and what only a window has to remember (what is open over it, what was
/// laid out, what waits for a yes). The person's work is all in the session.
pub struct App {
    /// What the window shows and changes, by its commands only.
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
    /// Export to PDF's dialog, while it is open.
    export_pdf: Option<export_pdf::Choices>,
    /// What the last export from the window chose: the dialog opens with it.
    export_choices: export_pdf::Choices,
    /// The page preview of a link.
    preview: preview::Preview,
    outgoing: shell::Outgoing,
    /// The notes that speak of the same things as the open one.
    related: related::Related,
    /// The map drawn beside the window, the notes read by a model, a model downloaded.
    map_work: map_work::MapWork,
    properties: panels::PropertiesPane,
    /// The graph view's picture and simulation (shown while `Session::graph_view` is set).
    pub graph: graph::GraphPane,
    /// The local graph of the right panel.
    side_graph: graph::GraphPane,
    /// The canvas board (shown while `Session::canvas` is set).
    pub board: canvas::CanvasPane,
    /// The base view (shown while the active tab has a base).
    pub base_view: bases::BasePane,
    /// The picture or the PDF of the active tab.
    pub media_view: media::MediaPane,
    /// The settings window, while it is open.
    settings: Option<settings::Dialog>,
    /// Files waiting for the user to confirm their deletion: their names, and the parameters
    /// the command was run with (run again once confirmed).
    confirm_delete: Option<(Vec<String>, Value)>,
    /// The deletion confirmed: the next `file.delete` runs without asking.
    delete_confirmed: bool,
    /// The delete dialog's "Don't ask again" is ticked.
    delete_dont_ask: bool,
    /// The first frame was drawn: the time to start is known (Slow startup alert).
    started: bool,
    /// The note takes the keyboard at the next frame, from whatever field has it
    /// (`workspace.focusEditor`).
    focus_editor: bool,
    /// The tab the note was last shown for: another tab (opened, closed, switched to) takes the
    /// keyboard only on a touch of its note.
    shown_tab: Option<u64>,
    /// End just put the caret at a row's end, from the row as it was laid out: where it went,
    /// that row (bytes of the line), and whether Shift held the anchor ([`App::settle_row`]).
    row_move: Option<(pyrite_engine::model::Pos, std::ops::Range<usize>, bool)>,
    /// A merge waiting for the user to confirm it (Confirm file merge): the note it goes into.
    confirm_merge: Option<String>,
    /// The merge confirmed: the next `file.merge` runs without asking.
    merge_confirmed: bool,
    /// A split waiting for the user to confirm it (Split Note by Headings): what it was asked
    /// with, and the notes it will make.
    confirm_split: Option<(Value, Vec<String>)>,
    /// The split confirmed: the next `file.splitByHeadings` runs without asking.
    split_confirmed: bool,
    /// A replace across the vault waiting for the user to confirm it.
    confirm_replace: Option<dialogs::ReplacePlan>,
    /// What a command's answer left to decide, being asked.
    question: Option<dialogs::Question>,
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
    /// The system's file dialog, when the window has one (`file.openOutside`).
    pub pick_file: Option<FolderDialog>,
    /// What plays sounds, when the window has the system's sound output (`embed.audio`).
    pub player: Option<Box<dyn sound::Player>>,
    /// What records the microphone, when the window has it (`audio.toggleRecording`).
    pub recorder: Option<Box<dyn record::Recorder>>,
    /// Reaches a model for the chat's assistant, when the window has one.
    pub connect: Option<chat::Connect>,
    /// Asks a server which models it has, when the window can.
    pub offered: Option<models::Offered>,
    /// The chat with the assistant.
    pub chat: chat::ChatPane,
    /// The right panel's view chosen over the commands.
    switched: Option<Ask>,
    /// The right panel is wide, for the chat to be talked with ([`dock`]).
    wide: bool,
    /// Times the right panel took its place without sliding to it.
    side_jumps: u32,
    /// How far the commands have slid in: 0 to 1.
    slid: f32,
    /// The room between the window's bars, its side panels included.
    side_room: egui::Rect,
    /// The picture of the video playing (`embed.video`).
    video_texture: Option<egui::TextureHandle>,
    /// The active note's pictures from the internet, counted for their banner.
    remote_count: remote::RemoteCount,
    /// That dialog while it is open (on its own thread): the command to run with the file
    /// chosen, and where the file comes back.
    picking_file: Option<(&'static str, std::sync::mpsc::Receiver<Option<std::path::PathBuf>>)>,
    /// Reads the HTML on the system clipboard, where the desktop app can.
    pub clipboard_html: Option<fn() -> Option<String>>,
    /// Puts a text and its HTML on the system clipboard, where the desktop app can: whether
    /// it did.
    pub copy_html: Option<fn(&str, &str) -> bool>,
    /// The link suggestions while a `[[` is being typed.
    suggest: suggest::Suggest,
    /// The vaults the picker offers first (`vault.recent`), read when it opens.
    recent: Vec<Value>,
    /// The Agent Control window, while it is open.
    agent_window: bool,
    /// The Local History window (File recovery), while it is open.
    history: Option<History>,
    /// Text a command copied, and its HTML, for the system clipboard at the next frame.
    copied: Option<(String, Option<String>)>,
    /// A note handed to the system's share sheet (`file.share`), waiting for the app to take it.
    shared: Option<Shared>,
    /// The system's list of keyboards was asked for (`workspace.changeKeyboard`), waiting for
    /// the app to open it.
    keyboard_chooser: bool,
    /// A picture of the vault to copy to the clipboard (`embed.copyImage`).
    copy_picture: Option<String>,
    /// A note's pictures full screen (`embed.lightbox`).
    lightbox: Option<lightbox::Lightbox>,
    /// The slide shown while a note is presented (`slides.*`).
    slides: slides::SlideView,
    /// The status bar's word count, counted again only for the lines that changed.
    words: std::cell::RefCell<pyrite_engine::model::WordCounter>,
    /// When the document was last changed from the window (for autosave), in egui time.
    last_edit: Option<f64>,
    /// Whether the window autosaves (on by default; the iOS self-test turns it off to test the save on leaving).
    pub autosave: bool,
    now: f64,
    fonts_installed: bool,
    /// The full screen state last asked of the window.
    fullscreen: bool,
    /// Whether the window was last asked to stay on top (it follows `workspace.on_top`).
    on_top: bool,
    /// Whether the window was narrow at the last frame: a phone's, or a computer's window
    /// made narrow (`frame::COMPACT`). The side panels are then drawers over the panes.
    compact: bool,
    /// The system's access to all files (a phone's), for a vault outside the app's own folders.
    files_access: dialogs::FilesAccess,
    /// Where Create new vault offers to put a vault (a phone's); none: the picker's folder.
    vault_places: Vec<(dialogs::VaultPlace, std::path::PathBuf)>,
    /// Which drawers were open at the last frame (left, right): one shows at a time.
    drawers_open: (bool, bool),
    /// A finger swiped sideways opens and closes the side panels (#35, M42).
    swipe: swipe::Swipe,
    /// The drawers (left, right) as they slide in and out, following a finger.
    drawer_slides: (slide::Slide, slide::Slide),
    /// A message shown over the top of the window until a time (`now`), as a phone's toast.
    notice: Option<(String, f64)>,
    /// The status bar's message as it was first seen, and when (see `status_clock`).
    status_seen: (String, f64),
    /// Where the active pane showed its content at this frame: the phone's navigation floats
    /// over its foot.
    note_room: Option<egui::Rect>,
    /// The open note's text, for the module that gives it a view of its own.
    own_text: widgets::NoteText,
    /// The pinch or Ctrl+wheel gathered toward the next step of the text's size (Quick font
    /// size adjustment): a factor, 1 when none.
    font_pinch: f32,
    /// A narrow window's bars hid as the note scrolled down (Full screen on scroll).
    bars_hidden: bool,
    /// Whether the window had the focus at the last frame (getting it back checks the vault
    /// for changes made by other programs).
    focused: bool,
    control: Option<(Receiver<ControlRequest>, Handler)>,
    /// The window has no system frame (the desktop app): the title bar draws the window's
    /// buttons, moves the window, and its edges resize it.
    pub frameless: bool,
    /// The window can do without the system's frame (the desktop app): [`Self::frameless`]
    /// then follows the setting (`appearance.setFrame`).
    pub own_frame: bool,
    /// Pyrite's own icon, to put back when a custom one is dropped (the desktop app sets it).
    pub default_icon: Option<std::sync::Arc<egui::IconData>>,
    /// The custom icon the window was last given (`None`: none yet).
    icon_shown: Option<Option<String>>,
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
    /// The release notes (`app.releaseNotes`'s answer), while they are open.
    release_notes: Option<Value>,
    /// The table picker (Insert Table…), while it is open.
    pub table_picker: Option<table_picker::TablePicker>,
    /// What the terminals' panes keep between frames (none on the web, which has no terminal).
    #[cfg(not(target_arch = "wasm32"))]
    terminals: terminal::TerminalViews,
    /// Closing asked while programs run in terminals: what closes once confirmed.
    confirm_close: Option<dialogs::Closing>,
    /// Closing tabs was confirmed: the command runs again without asking.
    close_confirmed: bool,
    /// Closing the window was confirmed: the next close request goes through.
    quit_confirmed: bool,
}

/// Asks the system to choose a folder (or a file), starting at the given one; `None` when
/// cancelled.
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

    /// A window on `session`, before its first frame.
    #[allow(clippy::too_many_lines, reason = "the first value of each field")]
    pub fn new(session: Session) -> Self {
        let look = Look::new(std::sync::Arc::clone(session.appearance.theme()));
        let mut session = session;
        // Its thread is the person's: a map takes seconds (on the web there is no other).
        session.vault_map.background = !cfg!(target_arch = "wasm32");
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
            export_pdf: None,
            export_choices: Default::default(),
            outgoing: shell::Outgoing::default(),
            related: related::Related::default(),
            map_work: map_work::MapWork::default(),
            properties: panels::PropertiesPane::default(),
            graph: graph::GraphPane::default(),
            board: canvas::CanvasPane::default(),
            base_view: bases::BasePane::default(),
            media_view: media::MediaPane::default(),
            settings: None,
            pick_folder: None,
            pick_file: None,
            player: None,
            recorder: None,
            connect: None,
            offered: None,
            chat: chat::ChatPane::default(),
            switched: None,
            wide: false,
            side_jumps: 0,
            slid: 1.0,
            side_room: egui::Rect::NOTHING,
            video_texture: None,
            remote_count: remote::RemoteCount::default(),
            picking_file: None,
            clipboard_html: None,
            copy_html: None,
            confirm_delete: None,
            delete_confirmed: false,
            delete_dont_ask: false,
            confirm_replace: None,
            confirm_merge: None,
            focus_editor: false,
            shown_tab: None,
            row_move: None,
            started: false,
            merge_confirmed: false,
            confirm_split: None,
            split_confirmed: false,
            question: None,
            rename: None,
            picker: None,
            picking: None,
            recent: Vec::new(),
            copied: None,
            shared: None,
            keyboard_chooser: false,
            copy_picture: None,
            lightbox: None,
            slides: slides::SlideView::default(),
            words: Default::default(),
            agent_window: false,
            history: None,
            suggest: suggest::Suggest::default(),
            last_edit: None,
            autosave: true,
            now: 0.0,
            fonts_installed: false,
            fullscreen: false,
            on_top: false,
            compact: false,
            drawers_open: (false, false),
            files_access: dialogs::FilesAccess::default(),
            vault_places: Vec::new(),
            swipe: swipe::Swipe::default(),
            drawer_slides: Default::default(),
            notice: None,
            status_seen: (String::new(), 0.0),
            note_room: None,
            own_text: widgets::NoteText::default(),
            font_pinch: 1.0,
            bars_hidden: false,
            focused: true,
            control: None,
            frameless: false,
            own_frame: false,
            default_icon: None,
            icon_shown: None,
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
            release_notes: None,
            table_picker: None,
            #[cfg(not(target_arch = "wasm32"))]
            terminals: Default::default(),
            confirm_close: None,
            close_confirmed: false,
            quit_confirmed: false,
        };
        // The caret of a reopened note is brought into view.
        app.editor.reveal = true;
        app
    }

    /// A touch screen's window (a phone's): the soft keyboard waits for the note to be
    /// touched; what a finger touches is big enough for it ([`look::Look::target`]).
    pub fn touch_screen(mut self) -> Self {
        self.editor.keyboard_on_touch = true;
        self.look.finger = true;
        self
    }

    /// A phone's own folders (Android's app storage): a vault in them needs no access to all
    /// files; one elsewhere (Documents, a folder another app syncs) does.
    pub fn own_folders(mut self, folders: Vec<std::path::PathBuf>) -> Self {
        self.files_access.own = folders;
        self
    }

    /// Where a phone keeps a new vault (Create new vault, as Obsidian offers): its device's
    /// shared storage (`device`, Documents: recommended, other apps see it) and its own folder
    /// (`app`). Without them (a computer), a new vault goes in the folder the picker names.
    pub fn vault_places(mut self, device: Option<std::path::PathBuf>, app: Option<std::path::PathBuf>) -> Self {
        use dialogs::VaultPlace;
        self.vault_places = [(VaultPlace::Device, device), (VaultPlace::App, app)]
            .into_iter()
            .filter_map(|(k, p)| Some((k, p?)))
            .collect();
        self
    }

    /// Whether the system gives the app access to all files (Android's "All files access",
    /// looked at again when the app comes back): without it, a vault elsewhere than the app's
    /// own folders shows its folders but none of its notes, and the window says so. Given,
    /// the vault is read again.
    pub fn files_access_granted(&mut self, granted: bool) {
        if granted && self.files_access.granted == Some(false) {
            // Its settings and saved tabs too, refused until now (else written over unread);
            // its files alone when a new note keeps the vault from reloading.
            if self.run_with("app.reload", json!({})).is_err() {
                self.run("vault.refresh", json!({}));
            }
        }
        self.files_access.granted = Some(granted);
    }

    /// Whether the user asked, since the last call, for the system's setting that gives the app
    /// access to all files (the app opens it).
    pub fn take_files_access_request(&mut self) -> bool {
        std::mem::take(&mut self.files_access.asked)
    }

    /// The note the user asked, since the last call, to share with another app (`file.share`):
    /// the app hands it to the system's share sheet.
    pub fn take_share_request(&mut self) -> Option<Shared> {
        self.shared.take()
    }

    /// Whether the user asked, since the last call, for the system's list of keyboards
    /// (`workspace.changeKeyboard`, the terminal's key for it): the app opens it.
    pub fn take_keyboard_chooser_request(&mut self) -> bool {
        std::mem::take(&mut self.keyboard_chooser)
    }

    /// The selected text the user handed, since the last call, to one of the apps that act on
    /// a text (`edit.selectionToApp`): the app passes it on; what comes back is typed over the
    /// selection.
    pub fn take_text_action(&mut self) -> Option<pyrite_engine::TextAction> {
        self.session.text_action.take()
    }

    /// Whether the system's soft keyboard shows now (a phone's: the app tells it from the room
    /// the keyboard takes).
    pub fn soft_keyboard_shown(&mut self, shown: bool) {
        self.editor.keyboard_shown = shown;
    }

    /// The bundled fonts were installed before the first frame (the desktop app does this
    /// from eframe's creation context).
    pub fn fonts_installed(mut self) -> Self {
        self.fonts_installed = true;
        self.look.fonts_ready = true;
        self
    }

    /// Answer the requests that come by `rx`, between two frames: an agent and the person take turns on
    /// one session, so neither sees the other's change half done.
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
        // A terminal's text is the shell's: the word count and the view of a note underneath don't
        // belong to it.
        if tab.graph_view.is_none()
            && tab.canvas.is_none()
            && tab.base.is_none()
            && tab.media.is_none()
            && tab.terminal.is_none()
            && !self.shows_empty_tab()
        {
            // A keymap's mode, and the keys of a command typed only in part (`d2`).
            if self.session.options.keymap != pyrite_engine::keymap::Keymap::Default {
                let keys = &self.session.keys;
                if let Some(register) = pyrite_engine::keymap::vim::recording(keys) {
                    parts.push(fill(trc("keymap mode", "Recording @{register}"), &[("register", &register)]));
                }
                let mode = match keys.mode {
                    KeyMode::Normal => trc("keymap mode", "Normal"),
                    KeyMode::Insert => trc("keymap mode", "Insert"),
                    KeyMode::Visual => trc("keymap mode", "Visual"),
                    KeyMode::VisualLine => trc("keymap mode", "Visual Line"),
                    KeyMode::VisualBlock => trc("keymap mode", "Visual Block"),
                    KeyMode::Replace => trc("keymap mode", "Replace"),
                }
                .to_string();
                let waiting = pyrite_engine::keymap::keys::notation(&keys.pending);
                // The line being typed at the bottom (`/foo`, `:s/a/b/`) takes the mode's place.
                parts.push(match pyrite_engine::keymap::vim::prompt(keys) {
                    Some(line) => line,
                    None if waiting.is_empty() => mode,
                    None => format!("{mode} {waiting}"),
                });
            }
            let words = self.words.borrow_mut().count(&tab.doc);
            parts.push(fill(trn("{n} word", "{n} words", words as u64), &[("n", &words)]));
            parts.push(mode_label(self.session.appearance.mode).to_string());
        }
        if !self.session.status.trim().is_empty() {
            parts.push(tr(&self.session.status).to_string());
        }
        parts
    }

    /// Say in the status bar how long starting took, when it was slow and the user asked
    /// (Settings › General › Slow startup alert). `seconds`: since the program started.
    pub(crate) fn startup_alert(&mut self, seconds: Option<f64>) {
        let Some(seconds) = seconds else { return };
        if self.session.options.slow_startup_alert && seconds > pyrite_engine::options::SLOW_STARTUP {
            self.session.status =
                fill(tr("Pyrite took {seconds} s to start"), &[("seconds", &format!("{seconds:.1}"))]);
        }
    }

    /// Run a command; errors land in the status bar (`Session::run` already put them there).
    /// The commands that answer with a list to choose from open the window's view of it: the
    /// command palette, the Quick Switcher, the settings, the vault picker.
    pub fn run(&mut self, id: &str, params: Value) {
        let _ = self.run_with(id, params);
    }

    /// [`App::run`], with the command's answer: every command the window runs goes through
    /// here (keys, menus, the mouse, the palette and its forms, the dialogs), so that the
    /// window's rules hold for each: Reading view keeps the note, an edit pushes the autosave
    /// back, a note opened shows. `Ok(Null)` when the window asks for what is missing first
    /// (a dialog opens instead).
    pub fn run_with(&mut self, id: &str, params: Value) -> Result<Value, CmdError> {
        let Some(spec) = self.session.registry().get(id) else { return self.session.run(id, &params) };
        let (id, shows, mutates, loads, edits) = (spec.id, spec.shows, spec.mutates, spec.loads, spec.edits_note());
        // What is missing, the window asks for with its own dialog (agents and the command
        // line give it: they don't come through here).
        if let Some(dialog) = shows.and_then(|w| w.asks(&params)) {
            self.ask(id, dialog, &params)?;
            return Ok(Value::Null);
        }
        // Reading view shows the note: the window doesn't change its text there (keys, menus,
        // the format bar), but a checkbox can still be ticked, as in Obsidian. Agents and the
        // command line run every command (they don't go through here).
        // A note with a view of its own (a board) is changed there: its text doesn't show.
        let own_view = self.session.note_view().is_some();
        if edits && self.session.appearance.mode == Mode::Reading && id != "format.toggleTask" && !own_view {
            return Err(self.reading_view());
        }
        // Closing what ends programs in terminals asks first.
        if let Some(closing) = self.closing_ends_programs(id, &params) {
            self.confirm_close = Some(closing);
            return Ok(Value::Null);
        }
        // Deleting a file asks first (Confirm file deletion), from the palette, the keys and the
        // menus alike; agents and scripts run `file.delete` directly.
        if id == "file.delete"
            && self.session.options.confirm_delete
            && !std::mem::take(&mut self.delete_confirmed)
            && let Some(names) = self.delete_names(&params)
        {
            self.delete_dont_ask = false;
            self.confirm_delete = Some((names, params));
            return Ok(Value::Null);
        }
        // A note merging into another asks first (Note composer's Confirm file merge).
        if id == "file.merge"
            && let Some(into) = params.get("path").and_then(Value::as_str)
            && self.session.options.confirm_merge
            && !std::mem::take(&mut self.merge_confirmed)
        {
            self.confirm_merge = Some(into.to_string());
            return Ok(Value::Null);
        }
        // A note split by its headings asks first, the notes it will make shown (owner's
        // request, 2026-12-14).
        if id == "file.splitByHeadings" && params.get("dryRun").is_none() && !std::mem::take(&mut self.split_confirmed)
        {
            let mut dry = params.as_object().cloned().unwrap_or_default();
            dry.insert("dryRun".into(), json!(true));
            let found = self.session.run(id, &Value::Object(dry))?;
            let notes = found
                .get("notes")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |n| n.iter().filter_map(Value::as_str).map(str::to_string).collect());
            self.confirm_split = Some((params, notes));
            return Ok(Value::Null);
        }
        let before = self.session.tab.dirty;
        let view_before = self.session.tab.graph_view.as_ref().map(|v| v.local);
        let result = self.session.run(id, &params);
        if id.starts_with("workspace.close") || dialogs::CLOSE_ALL.contains(&id) {
            self.forget_closed_terminals();
        }
        if id.starts_with("terminal.set") && result.is_ok() {
            self.terminals_follow_settings();
        }
        // Each edit pushes the autosave back (it saves 2 s after the last one).
        if self.session.tab.dirty && (!before || mutates) {
            self.last_edit = Some(self.now);
        }
        let Ok(answer) = &result else { return result };
        // Opening a note from anywhere shows it: the global graph steps aside (a local graph
        // stays and moves to the note).
        if loads && self.session.tab.graph_view.as_ref().is_some_and(|v| !v.local) {
            let _ = self.session.run("graph.close", &json!({}));
        }
        // The time-lapse is of the view being left.
        if self.session.tab.graph_view.as_ref().map(|v| v.local) != view_before {
            self.graph.film = None;
        }
        if let Some(shows) = shows {
            self.show(id, shows, &params, answer);
        }
        if id.starts_with(pyrite_engine::extend::PREFIX) {
            self.ask_questions(id, answer);
        }
        if let Some(q) = dialogs::Question::of(answer) {
            self.question = Some(q);
        }
        result
    }

    /// A name typed in a note's title, once the field let the keyboard go (each frame; `leave`:
    /// a shortcut run from the title takes the keyboard first): the note it was typed for is
    /// renamed, though another one may be shown by now.
    pub(crate) fn title_left(&mut self, ctx: &egui::Context, leave: bool) {
        let Some((from, name)) = self.editor.title_left(ctx, leave) else { return };
        if let Some(c) = pyrite_engine::model::forbidden_name_char(&name) {
            self.session.status = fill(tr("A note's name can't contain {c}."), &[("c", &c)]);
            return;
        }
        let ext = from.extension().and_then(|e| e.to_str()).unwrap_or("md");
        let to = from.with_file_name(format!("{name}.{ext}"));
        self.run("file.rename", json!({"from": from, "to": to}));
    }

    /// Ask with `dialog` for what a command run from the window lacks ([`Shows::Asks`]).
    fn ask(&mut self, id: &'static str, dialog: Dialog, params: &Value) -> Result<(), CmdError> {
        match dialog {
            // Rename without a new name (F2, the palette): about the open note.
            Dialog::Rename => {
                let from = params.get("from").and_then(Value::as_str).map(String::from).or_else(|| {
                    let p = self.session.tab.path.as_deref()?;
                    pyrite_engine::io::vault_relative(self.session.vault_root.as_deref()?, p)
                });
                if let Some(from) = from {
                    self.rename = Some(Rename::new(&from));
                }
            }
            // A dictionary to download: the dialog says what it means first.
            Dialog::Download => self.ask_download(),
            // Export to PDF from the window: its options first, as Obsidian asks.
            Dialog::ExportPdf => self.ask_export_pdf(),
            // A file or a folder of the computer: the system's dialog, on its own thread.
            Dialog::OpenFile | Dialog::OpenFolder => {
                let own = if dialog == Dialog::OpenFile { self.pick_file } else { self.pick_folder };
                let Some(dialog) = own else {
                    return Err(CmdError::Disabled("this window has no file dialog".into()));
                };
                let start = pyrite_engine::io::home();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(dialog(start.as_deref()));
                });
                self.picking_file = Some((id, rx));
            }
            // Insert Table without a size (its shortcut, the palette, a menu): on a grid.
            Dialog::TableSize => {
                if self.session.appearance.mode == Mode::Reading {
                    return Err(self.reading_view());
                }
                if self.table_picker.is_none() {
                    self.table_picker = Some(table_picker::TablePicker::new(None));
                }
            }
        }
        Ok(())
    }

    /// What the window does with the `answer` of the command `id`, run with `params`.
    fn show(&mut self, id: &'static str, shows: Shows, params: &Value, answer: &Value) {
        match shows {
            Shows::Palette => self.open_commands(),
            Shows::QuickSwitcher => self.open_switcher(),
            Shows::Settings => self.settings = Some(settings::Dialog::default()),
            Shows::SettingsAt(setting) => {
                // Run with what to change (from the settings), it leaves the window as it is;
                // from the palette, with nothing, it opens the settings there.
                if params.as_object().is_none_or(serde_json::Map::is_empty) {
                    self.settings = Some(settings::Dialog::at(&self.session, setting));
                }
            }
            Shows::SettingsSearch => {
                let query = params.get("query").and_then(Value::as_str).unwrap_or_default();
                self.settings = Some(settings::Dialog::searching(query));
            }
            Shows::Help => self.help = Some(answer.clone()),
            Shows::ReleaseNotes => self.release_notes = Some(answer.clone()),
            Shows::CaretMenu => self.editor.caret_menu.open = true,
            Shows::Editor => self.focus_editor = true,
            Shows::Keyboard => {
                if self.editor.keyboard_asked() {
                    self.editor.release_keyboard();
                } else {
                    self.focus_editor = true;
                }
            }
            // Where the system has such a list (Android's).
            Shows::KeyboardChooser => self.keyboard_chooser |= self.session.keyboard_chooser,
            // The terminal's tab is the command's own work: the window has nothing to add.
            Shows::Terminal => {}
            Shows::Agents => self.agent_window = true,
            Shows::History => self.history = Some(History::new(answer)),
            Shows::VaultPicker => self.browse(params.get("path").and_then(Value::as_str).map(String::from)),
            Shows::SearchField => self.search.focus(),
            Shows::MapField if params.get("query").is_none() => {
                self.run("graph.openMap", json!({}));
                self.graph.focus_question();
            }
            Shows::MapField => {}
            Shows::ChatField => self.chat_opened(),
            Shows::Proposals => {
                self.run("workspace.showChat", json!({}));
                self.chat.show_proposals();
            }
            Shows::Clipboard => {
                if let Some(text) = answer.get("text").and_then(Value::as_str) {
                    let html = answer.get("html").and_then(Value::as_str).map(String::from);
                    self.copied = Some((text.to_string(), html));
                }
            }
            Shows::Share => {
                let field = |k| answer.get(k).and_then(Value::as_str).map(String::from);
                if let (true, Some(title), Some(text)) = (self.session.share_sheet, field("title"), field("text")) {
                    self.shared = Some(Shared { title, text });
                }
            }
            Shows::CopyPicture => self.copy_picture = answer.get("path").and_then(Value::as_str).map(String::from),
            Shows::Lightbox => self.lightbox = lightbox::Lightbox::new(answer),
            Shows::System(key) => self.show_folder(Some(answer), key),
            // The caret is on the place reached: it comes into view.
            Shows::Reveal => self.editor.reveal = true,
            // A new note: its name is selected in the inline title, typing replaces it.
            Shows::Title => self.editor.edit_title = self.session.tab.path.is_some(),
            Shows::Popover => {
                let caret = self.editor.point_of(&self.session.tab.doc, self.session.tab.sel.focus);
                self.preview.show_at_caret(answer, caret);
            }
            Shows::Asks(..) => {}
            Shows::Picks(param, list) => {
                if params.get(param).is_some() {
                    return;
                }
                match list {
                    List::Media => self.choose_media(media_list(answer), params.clone()),
                    _ => self.choose_from(id, param, list, params, answer),
                }
            }
        }
    }

    /// Let the user choose `param` of the command `id` among the answer's list (`list`), then
    /// run it again with it and the other `params`.
    pub(crate) fn choose_from(
        &mut self,
        id: &'static str,
        param: &'static str,
        list: List,
        params: &Value,
        answer: &Value,
    ) {
        // An answer without its list chose nothing to pick from (`files.setDefaultFile` with
        // `{"open": "daily"}`).
        let Some(found) = answer.get(list.key()).and_then(Value::as_array) else { return };
        let items: Vec<String> = found.iter().filter_map(|t| t.as_str().map(String::from)).collect();
        let hint = match list {
            List::Templates => "Type a template name…",
            List::Pictures => "Choose a picture of the vault…",
            List::Files => "Choose a file of the vault…",
            List::Parts => "Choose a heading or a block…",
            List::Groups => "Choose a group…",
            List::Bookmarks => "Search the bookmarks…",
            List::Layouts => "Choose a layout…",
            List::Formats => "Choose a format…",
            List::Conversions => "Choose what to convert in every note…",
            List::Plugins => "Turn a core plugin on or off…",
            List::Colors => "Choose a colour…",
            List::TextApps => "Choose an app…",
            List::Models => "Find a model…",
            List::Conversations => "Find a conversation…",
            // A setting's folder: the setting's name says what for.
            List::Folders if id != "vault.moveFile" => self.session.registry().get(id).map_or("", |s| s.label),
            List::Folders => "Move to a folder…",
            List::Media => "Choose a picture, PDF, sound or video of the vault…",
        };
        let folders = list == List::Folders;
        // Labels beside the list, one each: they show, the list's values run.
        let labels: Vec<String> = answer
            .get("labels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str())
            // The engine's conversions and plugins are named in English.
            .map(|t| {
                if matches!(list, List::Conversions | List::Plugins | List::Colors) {
                    tr(t).to_string()
                } else {
                    t.to_string()
                }
            })
            .collect();
        let (items, options) = if labels.len() == items.len() && !labels.is_empty() {
            let options = labels.iter().zip(&items).map(|(l, v)| (l.clone(), json!({param: v}))).collect();
            (labels, options)
        } else {
            (items, Vec::new())
        };
        let choices = Choices { command: id, param, hint, items, base: params.clone(), folders, options };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
    }

    /// Reading view refuses an edit from the window: the status bar says how to make one.
    fn reading_view(&mut self) -> CmdError {
        let text = tr("Reading view: switch to editing (Mod+E) to change the note.");
        self.session.status = text.into();
        CmdError::Disabled(text.into())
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
        if focused && !self.focused {
            // Android shows the phone's keyboard by itself when the window gets the focus back,
            // over the note touched before: the keyboard waits for a touch again, as Obsidian's.
            self.editor.release_keyboard();
            if self.session.vault_root.is_some() || self.session.tab.path.is_some() {
                let _ = self.session.run("vault.refresh", &json!({}));
            }
        }
        self.focused = focused;
    }

    /// Autosave once typing has paused for [`AUTOSAVE_AFTER`] seconds.
    fn autosave(&mut self, ctx: &egui::Context) {
        let Some(t) = self.last_edit else { return };
        if !self.autosave {
            return;
        }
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

    /// New folder, as Obsidian's: made at once in `parent` ("Untitled", or "Untitled 1"… when
    /// taken), shown in the explorer, its name edited in its row.
    fn new_folder_in_place(&mut self, parent: &str) {
        let Some(root) = self.session.vault_root.clone() else { return };
        let name = tr("Untitled");
        let at = |n: &str| if parent.is_empty() { n.to_string() } else { format!("{parent}/{n}") };
        let free = (0..1000)
            .map(|i| if i == 0 { at(name) } else { at(&format!("{name} {i}")) })
            .find(|p| !root.join(p).exists());
        let Some(path) = free else { return };
        if let Err(e) = self.run_with("vault.newFolder", json!({"path": path})) {
            self.session.status = e.to_string();
            return;
        }
        if !parent.is_empty() {
            self.run("files.toggleFolder", json!({"path": parent, "open": true}));
        }
        self.session.explorer.revealed = Some(path.clone());
        self.explorer.name_in_place(&path);
    }

    fn panel_ask(&mut self, ask: Ask) {
        match ask {
            Ask::Open(path) => self.run("file.open", json!({"path": path})),
            Ask::OpenInNewTab(path) => self.run("file.open", json!({"path": path, "newTab": true})),
            Ask::OpenVault => self.browse(None),
            Ask::NewNote(folder) => self.run("file.new", json!({"folder": folder})),
            Ask::NewFolder(parent) => self.new_folder_in_place(&parent),
            Ask::Rename(path) => self.rename = Some(Rename::new(&path)),
            Ask::Delete(path) => self.delete(vec![path]),
            Ask::DeleteMany(paths) => self.delete(paths),
            Ask::MoveMany(paths) => self.ask_move_many(paths),
            Ask::Then(first, then) => {
                self.panel_ask(*first);
                self.panel_ask(*then);
            }
            Ask::Replace(query, with) => self.ask_replace(query, with),
            Ask::Move(path) => self.ask_move(path),
            Ask::Run(id, params) => self.run(id, params),
            Ask::Widget(act, new_tab) => self.widget_ask(act, new_tab),
            Ask::Form(id, params) => self.ask_params(id, &params),
            Ask::Caret(block) => {
                self.run(
                    "select.set",
                    json!({"anchor": {"block": block, "off": 0}, "focus": {"block": block, "off": 0}}),
                );
            }
            Ask::Find(path, block, new_tab) => self.find(&path, block, new_tab),
        }
        self.editor.reveal = true;
    }

    /// Open `path` (unless it is the open note, or a new tab is asked for) and select the
    /// search's first hit on line `block`, or put the caret at the line's start.
    fn find(&mut self, path: &str, block: usize, new_tab: bool) {
        if new_tab || !self.shows_note(path) {
            self.run("file.open", json!({"path": path, "newTab": new_tab}));
        }
        // It couldn't open, or new tabs open behind the active one: another note's caret stays.
        if !self.shows_note(path) {
            return;
        }
        let q = pyrite_engine::query::Query::parse_with(&self.session.search_query, self.session.search_compare(false));
        let line = self.session.tab.doc.block(block).map(|b| b.text.clone()).unwrap_or_default();
        let (a, b) = q.hits(&line).first().copied().unwrap_or((0, 0));
        self.run("select.set", json!({"anchor": {"block": block, "off": a}, "focus": {"block": block, "off": b}}));
    }

    /// Whether the active tab shows the vault's note at `path`.
    fn shows_note(&self, path: &str) -> bool {
        let open = self.session.tab.path.as_ref();
        open.and_then(|p| pyrite_engine::vault::note_path(&self.session, p)).is_some_and(|n| n.as_str() == path)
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

    /// Open with the system what a command named under `key` (the engine only names it): a
    /// folder in the file manager, a file in its program.
    fn show_folder(&mut self, result: Option<&Value>, key: &str) {
        let Some(path) = result.and_then(|r| r.get(key)?.as_str()) else { return };
        if let Err(e) = pyrite_engine::desktop::open_folder(std::path::Path::new(path)) {
            self.session.status = e.to_string();
        }
    }

    /// Delete these files and folders (the window asks first when the setting says so).
    fn delete(&mut self, paths: Vec<String>) {
        if !paths.is_empty() {
            self.run("file.delete", json!({"paths": paths}));
        }
    }

    /// The names of the files a `file.delete` with these parameters deletes, for its dialog:
    /// `paths`, else `path`, else the open note. None when there is nothing to name.
    fn delete_names(&self, params: &Value) -> Option<Vec<String>> {
        if let Some(paths) = params.get("paths").and_then(Value::as_array) {
            let names: Vec<String> = paths.iter().filter_map(Value::as_str).map(str::to_string).collect();
            return (!names.is_empty()).then_some(names);
        }
        if let Some(path) = params.get("path").and_then(Value::as_str) {
            return Some(vec![path.to_string()]);
        }
        let path = self.session.tab.path.as_deref()?;
        let shown = match self.session.vault_root.as_deref() {
            Some(root) => path.strip_prefix(root).unwrap_or(path),
            None => path,
        };
        Some(vec![shown.to_string_lossy().into_owned()])
    }

    /// Do what was asked of something a module drew: a command, which the window asks its missing
    /// parameters for; a link followed.
    pub(crate) fn widget_ask(&mut self, act: widgets::Act, new_tab: bool) {
        match act {
            widgets::Act::Run(action) => {
                let Some(spec) = self.session.registry().get(&action.command) else { return };
                let mut params = if action.params.is_null() { json!({}) } else { action.params };
                // What it needs and wasn't given, and what the module wants looked at.
                let id = spec.id;
                let mut asked = action.ask;
                for f in spec.shape.iter().flat_map(|shape| &shape.fields) {
                    if f.required && params.get(&f.name).is_none() && !asked.contains(&f.name) {
                        asked.push(f.name.clone());
                    }
                }
                if !asked.is_empty() {
                    return self.ask_some(id, &params, &asked);
                }
                if new_tab
                    && spec.shape.as_ref().is_some_and(|shape| shape.fields.iter().any(|f| f.name == "newTab"))
                    && let Some(params) = params.as_object_mut()
                {
                    params.insert("newTab".into(), json!(true));
                }
                self.run(id, params);
            }
            widgets::Act::Follow(target) => {
                if let Ok(r) = self.run_with("link.followLink", json!({"target": target, "newTab": new_tab}))
                    && let Some(url) = r.get("external").and_then(Value::as_str)
                {
                    self.session.pending_url = Some(pyrite_engine::cmd::links::web_address(url));
                }
            }
            widgets::Act::Set(field) => match field.kind {
                // Where no control was drawn: a switch turns, anything else is asked.
                pyrite_engine::extend::FieldKind::Toggle => {
                    let on = field.value.as_bool().unwrap_or(false);
                    self.widget_ask(widgets::Act::set(&field, json!(!on)), false);
                }
                _ => {
                    let mut act = widgets::Act::set(&field, field.value.clone());
                    if let widgets::Act::Run(action) = &mut act {
                        action.ask = vec![field.param.clone()];
                    }
                    self.widget_ask(act, false);
                }
            },
            widgets::Act::Flip(id) => self.editor.drawings.flip(id),
        }
    }

    /// Run what the base view asked for.
    fn base_ask(&mut self, ask: bases::BaseAsk) {
        match ask {
            bases::BaseAsk::Run(id, params) => self.run(id, params),
            bases::BaseAsk::Open(path, new_tab) => self.run("file.open", json!({"path": path, "newTab": new_tab})),
        }
    }

    /// Run what the canvas board asked for.
    fn canvas_ask(&mut self, ctx: &egui::Context, ask: canvas::CanvasAsk) {
        match ask {
            canvas::CanvasAsk::Run(id, params) => self.run(id, params),
            canvas::CanvasAsk::AddAndEdit(x, y) => {
                let r = self.run_with("canvas.addCard", json!({"x": x, "y": y}));
                if let Some(id) = r.ok().and_then(|r| r.get("id").and_then(Value::as_str).map(String::from)) {
                    self.board.start_edit(id, String::new());
                }
            }
            canvas::CanvasAsk::Open(file) => self.run("file.open", json!({"path": file, "newTab": true})),
            canvas::CanvasAsk::Url(url) => {
                ctx.open_url(egui::OpenUrl::new_tab(pyrite_engine::cmd::links::web_address(&url)));
            }
            // A command that lists what to choose from: its list, then the command again.
            canvas::CanvasAsk::Choose(id, params) => {
                let Some(pyrite_engine::shows::Shows::Picks(param, list)) =
                    self.session.registry().get(id).and_then(|spec| spec.shows)
                else {
                    return self.run(id, params);
                };
                match self.session.run(id, &params) {
                    Ok(answer) => self.choose_from(id, param, list, &params, &answer),
                    Err(e) => self.session.status = e.to_string(),
                }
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
                    options: Vec::new(),
                };
                self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
            }
        }
    }

    /// Run what the graph view asked for.
    fn graph_ask(&mut self, ask: graph::GraphAsk) {
        match ask {
            graph::GraphAsk::Open(path, new_tab) => self.run("file.open", json!({"path": path, "newTab": new_tab})),
            graph::GraphAsk::Follow(target, new_tab) => {
                self.run("link.followLink", json!({"target": target, "newTab": new_tab}));
            }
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
        let from = self.main_panes().pane_of(id).cloned();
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
            // Nothing selected: nothing to copy (nor to put on the clipboard).
            Action::Run("edit.copy" | "edit.cut", _) if self.session.selected_text().is_empty() => {}
            Action::Run(id, params) => self.run(id, params),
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
            Action::Widget(act, new_tab) => self.widget_ask(act, new_tab),
            Action::ToggleTask(block) => self.run("format.toggleTask", json!({"block": block})),
            Action::OpenNote(path, new_tab) => self.run("file.open", json!({"path": path, "newTab": new_tab})),
            Action::FollowLink(at, new_tab) => {
                self.editor.reveal = true;
                if let Ok(r) = self.run_with("link.followLink", json!({"at": at, "newTab": new_tab}))
                    && let Some(url) = r.get("external").and_then(Value::as_str)
                {
                    // Opening a browser is the window's job; the engine only names the URL.
                    ctx.open_url(egui::OpenUrl::new_tab(pyrite_engine::cmd::links::web_address(url)));
                }
            }
        }
    }
}

/// A field of a command's answer (null when it is missing): the views read the engine's
/// answers with it.
pub(crate) fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// What the phone's soft keyboard is asked this frame, from the note's request (the output's
/// `ime`): whether it is wanted, and the call to make on the system's keyboard, if any. The call
/// is `show` when the wish changed from `last` (what was told before), or when the note asks
/// again: a touch after the system's Back hid the keyboard, which `last` doesn't know of. The
/// request's interrupt is taken here: winit would answer it by hiding and showing NativeActivity's
/// view, which the system hides in the same frame as the field's show.
pub fn soft_keyboard_call(ctx: &egui::Context, last: Option<bool>) -> (bool, Option<bool>) {
    let (wanted, again) = ctx.output_mut(|o| {
        let again = o.ime.as_mut().is_some_and(|i| std::mem::take(&mut i.should_interrupt_composition));
        (o.ime.is_some(), again)
    });
    let call = if last != Some(wanted) {
        Some(wanted)
    } else if wanted && again {
        Some(true)
    } else {
        None
    };
    (wanted, call)
}

/// Whether the phone's soft keyboard starts afresh this frame, its copy of the text taken again
/// from the note's words before the caret: after a touch (the caret may move), and whenever
/// those words changed (`was` to `now`, see [`take_caret_context`]) in a frame the keyboard
/// wrote nothing in: the caret moved, or the text changed, by something else (a tap placing the
/// caret, which acts after the frame it came in; a key; a button of the toolbar). The keyboard
/// names places in its copy by their offsets: a copy that no longer ends with the note's words
/// before the caret would have it change the wrong characters.
pub fn soft_keyboard_restart(was: Option<&str>, now: Option<&str>, keyboard_wrote: bool, touched: bool) -> bool {
    touched || now.is_some() && now != was && !keyboard_wrote
}

/// How many characters before the caret the soft keyboard is told: enough to see the sentence
/// the caret is in, which decides its capitals.
pub const CARET_CONTEXT_CHARS: usize = 64;

/// The last [`CARET_CONTEXT_CHARS`] characters of `text` before the byte offset `caret`: empty
/// when the offset is not on a character boundary inside the text (never a panic).
pub fn text_before_caret(text: &str, caret: usize) -> &str {
    let Some(before) = text.get(..caret) else { return "" };
    let start = before.char_indices().rev().nth(CARET_CONTEXT_CHARS - 1).map_or(0, |(i, _)| i);
    before.get(start..).unwrap_or("")
}

/// The id of the note's caret context in the frame's temporary data.
fn caret_context_id() -> egui::Id {
    egui::Id::new("pyrite_caret_context")
}

/// The note's caret context (see [`text_before_caret`]), written in the frame by the editor
/// that has the caret: the platform's soft keyboard reads it with [`take_caret_context`].
pub fn set_caret_context(ctx: &egui::Context, before: &str) {
    ctx.data_mut(|d| d.insert_temp(caret_context_id(), before.to_owned()));
}

/// The caret context the editor wrote this frame, taken away (`None` when no note's caret was
/// drawn, so the keyboard keeps its own bookkeeping, as in a search field).
pub fn take_caret_context(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(caret_context_id()))
}

/// A stroke in the theme's text colour (icons and separators).
pub fn stroke(c: Color32) -> Stroke {
    Stroke::new(1.6, c)
}

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;

/// The name of the note's view (`mode`), as the status bar shows it.
pub(crate) fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Source => tr("Source"),
        Mode::LivePreview => tr("Live Preview"),
        Mode::Reading => tr("Reading"),
    }
}
