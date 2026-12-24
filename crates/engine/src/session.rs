//! The [`Session`]: the open note, the selection, the settings, and [`Session::run`], the one way
//! to change them.
//!
//! `run` is a list of steps named after when they happen: `before` keeps what to go back to, `call`
//! does the command (once, or at each cursor), then comes `succeeded` or `failed`. Their order gives
//! the guarantees, so that a command has none to give itself:
//!
//! - **The way back is made first.** A command that fails, or panics, half-way needs no clean-up of
//!   its own (`a_failed_command_changes_nothing`, `a_panicking_command_is_contained`). The same copy
//!   is the undo step.
//! - **One step for what the person asked.** A command may run others; only the outermost makes a
//!   step (`a_macro_is_one_undo_step_and_repeat_reruns_the_last_command`). Letters typed in a row
//!   are one too (`typing_is_one_undo_step_and_caret_moves_split_it`).
//! - **A change is seen, not declared.** Whether the note changed is found by comparing its lines'
//!   addresses with the copy's: a command that did nothing leaves no step and no note to save
//!   (`a_command_without_effect_leaves_no_undo_step`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use pyrite_model::{Document, Pos};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::appearance::Appearance;
use crate::cursors::Cursors;
use crate::graph::LinkGraph;
use crate::io::FileAccess;
use crate::{CmdError, CmdResult, Registry};

/// Undo steps kept; older ones are dropped.
pub const UNDO_MAX: usize = 500;
/// Commands may run commands (Repeat, macros); this bounds the nesting.
const MAX_DEPTH: u8 = 4;

/// A selection: where it started (anchor) and where the caret is (focus).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// The end that stays.
    pub anchor: Pos,
    /// The end that moves.
    pub focus: Pos,
}

impl Selection {
    /// No selection, a caret here.
    pub fn caret(p: Pos) -> Self {
        Selection { anchor: p, focus: p }
    }
    /// Whether nothing is selected.
    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }
    /// (start, end) in document order.
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.focus { (self.anchor, self.focus) } else { (self.focus, self.anchor) }
    }
}

/// What the left side panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeftView {
    /// The file explorer.
    #[default]
    Files,
    /// The search.
    Search,
    /// The tags.
    Tags,
    /// The bookmarks.
    Bookmarks,
    /// A module's view, by the command that shows it.
    Extension(crate::names::Name),
}

/// What the right side panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RightView {
    /// The notes that link to the active one.
    #[default]
    Backlinks,
    /// The note's headings; a PDF's pages.
    Outline,
    /// The note's properties, and the vault's.
    Properties,
    /// The open note's outgoing links and the notes it names without a link.
    Outgoing,
    /// The local graph of the open note.
    LocalGraph,
    /// The open note's footnotes.
    Footnotes,
    /// The notes that speak of the same things as the open one.
    Related,
    /// The chat with the assistant.
    Chat,
    /// A module's view, by the command that shows it.
    Extension(crate::names::Name),
}

/// The window's layout, as commands see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    /// Whether the left panel is open.
    pub left_sidebar: bool,
    /// Whether the right one is.
    pub right_sidebar: bool,
    /// The left panel's view (`workspace.showFiles`, `showSearch`, `showTags`).
    pub left_view: LeftView,
    /// The right panel's view (`workspace.showBacklinks`, `showOutline`, `showProperties`).
    pub right_view: RightView,
    /// Full screen (`workspace.toggleFullscreen`, F11): the window fills the screen.
    pub fullscreen: bool,
    /// Focus Mode (`workspace.toggleFocusMode`, Mod+F11): full screen, only the note showing.
    pub focus: bool,
    /// The window stays above the others (`window.toggleAlwaysOnTop`).
    pub on_top: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace {
            left_sidebar: true,
            right_sidebar: true,
            left_view: LeftView::Files,
            right_view: RightView::Backlinks,
            fullscreen: false,
            focus: false,
            on_top: false,
        }
    }
}

/// One undo step: the state *before* a command. Shared, so cloning the stacks is cheap.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub label: &'static str,
    /// Shared with the rollback of the command that took it (one copy of the note, not two).
    pub doc: Arc<Document>,
    pub sel: Selection,
    pub others: Vec<Selection>,
}

/// Everything a failed command must put back: the active tab whole (note, selection, undo,
/// graph, canvas) and the window's layout.
struct Rollback {
    /// The tab without its note (`doc` is it).
    tab: crate::tabs::Tab,
    doc: Arc<Document>,
    workspace: Workspace,
}

/// What [`Session::run`] keeps before a command runs.
struct Before {
    /// What to put back if it fails (a command that may change the note).
    rollback: Option<Rollback>,
    /// Whether an undo step was pushed for it.
    checkpoint: bool,
    /// The tab that was active: a command may make another one active.
    tab: u64,
}

/// A selected text handed to an app ([`Session::text_action`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextAction {
    /// Its place in [`Session::text_apps`].
    pub app: usize,
    /// The text.
    pub text: String,
    /// Whether the app may give back a text to replace it (the note can be edited).
    pub editable: bool,
}

/// What is open and what the settings say: all that a command may read or change. The window, the command
/// line and an agent each hold one, and change it by [`Session::run`].
pub struct Session {
    /// The active tab: its note (`tab.doc`, `tab.sel`, `tab.path`, `tab.dirty`), undo and redo,
    /// or the graph or canvas it shows ([`crate::tabs`]).
    pub tab: crate::tabs::Tab,
    /// The root folder of the active vault.
    pub vault_root: Option<PathBuf>,
    /// Whether the vault is a temporary one (`vault.open {"temporary": true}`, `pyrite DIR`
    /// on a folder that is no vault): Pyrite writes nothing in it but the notes the user edits;
    /// its settings, tabs and bookmarks live in memory ([`Session::settings_dir`]).
    pub vault_temporary: bool,
    /// The vault link and backlink graph.
    pub graph: LinkGraph,
    /// The last message for the status bar (errors included).
    pub status: String,
    /// The error the status bar shows, when a command failed with it: the next top-level command
    /// that works clears it, unless it has set a message of its own ([`Session::run`]).
    pub(crate) status_error: Option<String>,
    /// Who edits: recorded on changes; agents should set their own name.
    pub author: String,
    /// What files commands may read and write (agents are confined).
    pub access: FileAccess,
    /// Light or dark, editing view, theme and snippets (`appearance.*` commands).
    pub appearance: Appearance,
    /// What `edit.copy` and `edit.cut` keep for `edit.paste` (the window also uses the system
    /// clipboard; agents and the CLI have this one).
    pub clipboard: String,
    /// Which side panels show (`workspace.toggleLeftSidebar`, `workspace.toggleRightSidebar`).
    pub workspace: Workspace,
    /// The graph filters used last: a graph opened in another tab starts with them.
    pub graph_filters: crate::graph_view::GraphQuery,
    /// The channel agents reach this session on, and their last requests
    /// (`tools.agentControl`).
    pub agents: crate::agents::AgentLog,
    /// What the search pane looks for (`workspace.showSearch {"query"}`; the pane runs
    /// `search.global` with it).
    pub search_query: String,
    /// Where the search pane looks: one note (`find.find`, Mod+F: the open one), or the whole
    /// vault (`None`: `workspace.showSearch`, Mod+Shift+F). `search.setScope` changes it.
    pub search_file: Option<pyrite_model::VaultPath>,
    /// The vault's options: files and links, templates (`files.*`, `templates.*`).
    pub options: crate::options::Options,
    /// The types chosen for property names, by lowercase name ([`crate::properties`]).
    pub property_types: BTreeMap<String, crate::properties::PropType>,
    /// The spell checker.
    pub spell: crate::spell::Spell,
    /// The vault's bookmarks (`bookmark.*`), loaded on first use ([`crate::bookmarks::of`]).
    pub bookmarks: crate::bookmarks::Bookmarks,
    /// An address for the window to open (a `pyrite://` link's callback).
    pub pending_url: Option<String>,
    /// A link asked to choose a vault (`pyrite://choose-vault`): the window opens its vault
    /// picker.
    pub choose_vault: bool,
    /// The system has a program to hand a file to and a file manager
    /// ([`crate::desktop::SYSTEM_APPS`]): the window offers the commands that use them.
    pub system_apps: bool,
    /// The system has a share sheet that hands text to another app
    /// ([`crate::desktop::SHARE_SHEET`]): the window offers `file.share`.
    pub share_sheet: bool,
    /// The field of the window's that has the keyboard, if not the note (the window says so).
    pub typing_in: Option<crate::hints::Field>,
    /// The apps that act on a selected text, by their names (a phone's: Translate, and what
    /// else is installed, as Android's text bar offers them): `edit.selectionToApp`.
    pub text_apps: Vec<String>,
    /// The selected text the user handed to one of [`Session::text_apps`], for the window to
    /// pass on (`edit.selectionToApp`); what the app gives back replaces the selection.
    pub text_action: Option<TextAction>,
    /// The keyboard is the system's on the screen ([`crate::desktop::SOFT_KEYBOARD`]): the
    /// window offers `workspace.toggleKeyboard`.
    pub soft_keyboard: bool,
    /// The system lists its keyboards for the user to pick one
    /// ([`crate::desktop::KEYBOARD_CHOOSER`]): the window offers `workspace.changeKeyboard`.
    pub keyboard_chooser: bool,
    /// The system lets an app start programs, so terminals open ([`crate::desktop::TERMINAL`]):
    /// the window offers `terminal.open` and its menus only where it does.
    pub terminal: bool,
    /// The list of recent vaults (`vaults.json` in the user's cache folder), when this session
    /// keeps it: `vault.open` records each vault there. `None` (the default): no list.
    pub recent_vaults: Option<PathBuf>,
    /// The sandbox vault's folder (`sandbox/` in the user's cache folder,
    /// `vault.openSandbox`), when this session keeps one. `None` (the default): none.
    pub sandbox: Option<PathBuf>,
    /// The commands run from the palette, which it learns from.
    pub habits: crate::habits::Habits,
    /// Their file (`commands.json` in the user's cache folder), when this session keeps them.
    commands_file: Option<PathBuf>,
    /// Where the vaults' maps are kept (`maps/` in the user's cache folder, [`crate::vault_map`]), when
    /// this session keeps them ([`Session::keep_snapshots`]). `None` (the default): drawn each time.
    pub maps: Option<PathBuf>,
    /// The vault's map: its notes laid out by what they say.
    pub vault_map: crate::vault_map::VaultMap,
    /// The language models that read the notes for it.
    pub embeddings: crate::embeddings::Embeddings,
    /// The user's language choice's file (`cmd::language`), when the binary keeps it.
    pub language_file: Option<PathBuf>,
    /// `auto` or a language's code (`fr`).
    pub language_choice: String,
    /// The system's language, when Pyrite speaks it.
    pub system_language: Option<pyrite_i18n::Lang>,
    /// Where this session keeps the notes' snapshots (`recovery/` in the user's cache folder,
    /// [`crate::recovery`]), when it does. `None` (the default): none.
    pub snapshots: Option<PathBuf>,
    /// Where a temporary vault's deleted files go (`trash/` in the user's cache folder), when
    /// this session keeps them ([`Session::keep_snapshots`]). `None` (the default): they can
    /// only be deleted for good.
    pub trash: Option<PathBuf>,
    /// The system's trash, when this session may use it ([`Session::keep_snapshots`],
    /// [`crate::system_trash`]). `None` (the default): Deleted files › System trash is refused.
    pub system_trash: Option<PathBuf>,
    /// The file explorer's folded folders, selection, and the row to show.
    pub explorer: crate::cmd::explorer::Explorer,
    /// This device's name for the vault's settings folder instead of `.pyrite` (Obsidian's
    /// "Override config folder"), and the user's file of them, when this session keeps it
    /// ([`Session::remember_vaults`]).
    pub config_folder: Option<String>,
    pub(crate) config_folders_file: Option<PathBuf>,
    /// Bumped by every successful `file.*` and `vault.*` command: a file explorer reloads the
    /// vault's tree when it changes.
    pub files_version: u64,
    /// Bumped by every command run, whoever ran it: what the window computes from the session's
    /// state (the settings' description) is computed again only when it moved.
    pub ran: u64,
    /// The vault's files that aren't notes but which the Quick Switcher may list (canvases,
    /// bases, attachments), as [`Session::files_version`] numbered them: read from the disk
    /// once, not at each keystroke.
    pub(crate) switcher_files: Option<(u64, Vec<pyrite_model::VaultPath>)>,
    /// The notes links name that don't exist yet, for the Quick Switcher, as the vault (its
    /// folder, its links' version) had them: found once, not at each keystroke (every link
    /// target of the vault resolved and sorted: 3.3 ms of a keystroke's 7 in 20,000 notes).
    pub(crate) switcher_missing: Option<((Option<PathBuf>, u64), Vec<String>)>,
    /// The note being presented, one slide at a time (`slides.*`).
    pub presentation: Option<crate::cmd::slides::Presentation>,
    /// The notes whose pictures from the internet may load while the window is open
    /// (`embed.externalImage`).
    pub remote_shown: std::collections::BTreeSet<PathBuf>,
    /// Where pictures from the internet are kept once fetched, when this session keeps them
    /// ([`Session::remember_vaults`]).
    pub remote_cache: Option<PathBuf>,
    /// The sound playing or paused (`embed.audio`).
    pub sound: crate::sound::Sound,
    /// The chat with the window's assistant (`chat.*`).
    pub chat: crate::chat::Chat,
    /// The terminals' settings (`terminal.*`); the terminals themselves are in their tabs.
    pub terminals: crate::terminal::Terminals,
    /// The audio recorder (`audio.toggleRecording`).
    pub recorder: crate::recorder::Recorder,
    /// The vault's canvases and the notes they point to (backlinks from canvases).
    pub(crate) canvas_links: crate::canvas::links::CanvasLinks,
    /// What Pyrite last saw of the files it read and wrote: changes made by other programs are
    /// noticed, never overwritten ([`crate::disk`]).
    pub disk: crate::disk::Disk,
    /// What a `window.*` command asked of the desktop window, until it does it.
    pub window_request: Option<crate::window::Request>,
    /// The other open notes (`workspace.*Tab` commands); the active one is this session's.
    pub(crate) tabs: crate::tabs::Tabs,
    /// The keymap's mode, the keys it waits on, its registers (`keys.press`,
    /// [`crate::keymap`]).
    pub keys: crate::keymap::State,
    /// Whether this session saves the vault's open tabs and reopens them with the vault
    /// ([`Session::remember_workspace`]).
    pub keep_tabs: bool,
    /// The last moves, and the links they left for the user to decide (Automatically update
    /// internal links off), until `vault.updateMovedLinks` or the next move.
    pub(crate) links_left: Vec<crate::relink::Moved>,
    /// The tabs last saved, and in which vault (saved again only when they change).
    pub(crate) saved_tabs: Option<(PathBuf, crate::tabs::saved::SavedTabs)>,
    /// Whether the vault's saved tabs' file was read, so that it may be written.
    pub(crate) tabs_file: crate::tabs::saved::TabsFile,
    /// Saved tabs whose notes couldn't be opened yet (refused, not gone): saved again with the
    /// others, opened when the vault is reloaded.
    pub(crate) unopened_tabs: Vec<crate::tabs::saved::SavedTab>,
    /// Set by a command that loaded a document (open, new): it is no edit, and starts a fresh
    /// undo history.
    pub(crate) loaded: bool,
    pub(crate) last_command: Option<(String, Value)>,
    pub(crate) recording: Option<Vec<(String, Value)>>,
    depth: u8,
    /// What the modules on have here ([`crate::plugins`]).
    pub plugins: crate::plugins::Plugins,
    /// The commands without the modules', and with them: the same one when none is on.
    pub(crate) base_registry: Arc<Registry>,
    registry: Arc<Registry>,
}

pub(crate) fn default_registry() -> Arc<Registry> {
    static REG: OnceLock<Arc<Registry>> = OnceLock::new();
    Arc::clone(REG.get_or_init(|| Arc::new(crate::cmd::registry())))
}

impl Session {
    /// A session on `doc`, with every command. It keeps nothing for the next one (settings, habits,
    /// snapshots, open tabs) until told where; `access` narrows what its commands may read and write.
    pub fn new(doc: Document) -> Self {
        let mut s = Self::with_registry(doc, default_registry());
        // The modules that are on before anyone chose.
        (s.plugins.on, s.registry) = crate::plugins::at_first();
        s
    }

    /// A session with its own registry and no module on (tests).
    pub fn with_registry(doc: Document, registry: Arc<Registry>) -> Self {
        Session {
            tab: crate::tabs::Tab { doc, ..crate::tabs::Tab::default() },
            vault_root: None,
            vault_temporary: false,
            graph: LinkGraph::new(),
            status: String::new(),
            status_error: None,
            author: "Pyrite User".into(),
            access: FileAccess::Unrestricted,
            appearance: Appearance::default(),
            options: crate::options::Options::default(),
            property_types: BTreeMap::new(),
            spell: crate::spell::Spell::default(),
            bookmarks: crate::bookmarks::Bookmarks::default(),
            pending_url: None,
            links_left: Vec::new(),
            choose_vault: false,
            system_apps: crate::desktop::SYSTEM_APPS,
            share_sheet: crate::desktop::SHARE_SHEET,
            typing_in: None,
            text_apps: Vec::new(),
            text_action: None,
            soft_keyboard: crate::desktop::SOFT_KEYBOARD,
            keyboard_chooser: crate::desktop::KEYBOARD_CHOOSER,
            terminal: crate::desktop::TERMINAL,
            recent_vaults: None,
            sandbox: None,
            habits: Default::default(),
            commands_file: None,
            maps: None,
            vault_map: crate::vault_map::VaultMap::default(),
            embeddings: crate::embeddings::Embeddings::default(),
            language_file: None,
            language_choice: "auto".into(),
            system_language: None,
            snapshots: None,
            trash: None,
            system_trash: None,
            explorer: crate::cmd::explorer::Explorer::default(),
            config_folder: None,
            config_folders_file: None,
            files_version: 0,
            ran: 0,
            switcher_files: None,
            switcher_missing: None,
            presentation: None,
            sound: crate::sound::Sound::default(),
            chat: crate::chat::Chat::default(),
            terminals: crate::terminal::Terminals::default(),
            recorder: crate::recorder::Recorder::default(),
            remote_shown: std::collections::BTreeSet::new(),
            remote_cache: None,
            canvas_links: crate::canvas::links::CanvasLinks::default(),
            disk: crate::disk::Disk::default(),
            clipboard: String::new(),
            workspace: Workspace::default(),
            graph_filters: crate::graph_view::GraphQuery::default(),
            search_query: String::new(),
            search_file: None,
            agents: crate::agents::AgentLog::default(),
            window_request: None,
            tabs: crate::tabs::Tabs::default(),
            keys: crate::keymap::State::default(),
            keep_tabs: false,
            saved_tabs: None,
            tabs_file: crate::tabs::saved::TabsFile::Unread,
            unopened_tabs: Vec::new(),
            loaded: false,
            last_command: None,
            recording: None,
            depth: 0,
            plugins: Default::default(),
            base_registry: Arc::clone(&registry),
            registry,
        }
    }

    /// The folder of the vault's own settings (`<vault>/.pyrite`, or this device's override):
    /// none without a vault, or for a temporary vault, whose settings are never written.
    pub fn settings_dir(&self) -> Option<PathBuf> {
        let name = self.config_folder.as_deref().unwrap_or(crate::appearance::SETTINGS_DIR);
        self.vault_root.as_ref().filter(|_| !self.vault_temporary).map(|r| r.join(name))
    }

    /// Keep the user's list of recent vaults (the app and the CLI do; see [`crate::recent`]).
    pub fn remember_vaults(&mut self) {
        for dir in [crate::io::cache_dir(), crate::io::profile_dir()].into_iter().flatten() {
            crate::io::private_folder(&dir);
        }
        self.recent_vaults = crate::io::cache_dir().map(|d| d.join(crate::recent::FILE));
        self.sandbox = crate::io::cache_dir().map(|d| d.join(crate::cmd::about::SANDBOX_DIR));
        self.config_folders_file = crate::io::cache_dir().map(|d| d.join(crate::recent::CONFIG_FOLDERS_FILE));
        self.remote_cache = crate::io::cache_dir().map(|d| d.join(crate::remote::CACHE));
    }

    /// Keep the commands run from the palette between sessions (the desktop app does).
    /// `file`: where (`None`: the user's cache folder).
    pub fn remember_commands(&mut self, file: Option<PathBuf>) {
        self.commands_file = file.or_else(|| crate::io::cache_dir().map(|d| d.join(crate::recent::COMMANDS_FILE)));
        if let Some(f) = &self.commands_file {
            self.habits = crate::recent::read_commands(f);
            // A module's commands may come back with the vault that turns it on.
            self.habits.keep(|id| self.registry.get(id).is_some() || id.starts_with(pyrite_extend::PREFIX));
        }
    }

    /// `id` was run from the palette, which learns from it (saved, if this session keeps it;
    /// only a convenience, so a failed save is just logged).
    pub fn command_ran(&mut self, id: &str) {
        self.habits.ran(id, crate::clock::seconds());
        if let Some(f) = &self.commands_file
            && let Err(e) = crate::recent::write_commands(f, &self.habits)
        {
            crate::log::debug(&format!("the palette's commands not saved: {e}"));
        }
    }

    /// Keep snapshots of the notes as they are saved (File recovery), a temporary vault's
    /// deleted files and the vaults' maps, in the user's cache folder (the app and the CLI do).
    pub fn keep_snapshots(&mut self) {
        self.maps = crate::io::cache_dir().map(|d| d.join(crate::vault_map::DIR));
        self.snapshots = crate::io::cache_dir().map(|d| d.join(crate::recovery::DIR));
        self.trash = crate::io::cache_dir().map(|d| d.join(crate::cmd::file::TEMPORARY_TRASH));
        self.system_trash = crate::system_trash::home_trash();
    }

    /// Save the vault's open tabs as they change, and reopen them when the vault opens (the
    /// desktop app does; scripts and agents start from an empty tab).
    pub fn remember_workspace(&mut self) {
        self.keep_tabs = true;
        // A vault already open: what its saved tabs' file is, so that it may be written.
        if self.vault_root.is_some() {
            let _ = crate::tabs::saved::read(self);
        }
    }

    /// Save the open tabs now, with each note's caret (the window closes). Only in the
    /// sessions that keep their tabs.
    pub fn save_workspace(&mut self) {
        if self.keep_tabs {
            crate::tabs::saved::save(self);
        }
    }

    /// Its commands.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The same, to be kept while the session changes.
    pub(crate) fn registry_shared(&self) -> Arc<Registry> {
        Arc::clone(&self.registry)
    }

    /// Its commands are these from now on.
    pub(crate) fn set_registry(&mut self, registry: Arc<Registry>) {
        self.registry = registry;
    }

    /// Whether the caret is where an edit of the note left it (typing, a paste, Insert
    /// Wikilink), not moved since by a click, a key or another note opened: suggestions open
    /// for what was just written there, not wherever the caret lands.
    pub fn caret_after_edit(&self) -> bool {
        self.tab.after_edit
    }

    /// Whether there is an edit to take back.
    pub fn can_undo(&self) -> bool {
        !self.tab.history.is_empty()
    }
    /// Whether there is one to do again.
    pub fn can_redo(&self) -> bool {
        !self.tab.redo.is_empty()
    }
    /// Labels of the undo steps, most recent first (the Undo list).
    pub fn undo_labels(&self) -> Vec<&'static str> {
        self.tab.history.iter().rev().map(|s| s.label).collect()
    }

    /// Why `spec` can't run now: its core plugin is off, or what the command itself says
    /// (`None`: it can). Everything that offers a command asks this.
    pub fn why_off(&self, spec: &crate::CommandSpec) -> Option<&'static str> {
        if crate::plugins::turned_off(self, spec.id) {
            return Some(crate::plugins::OFF);
        }
        (spec.enabled)(self)
    }

    /// Run a command by id with JSON params: the single entry point for the UI, the CLI, the
    /// control channel and MCP. A failed command leaves everything as it was; a panic inside a
    /// command becomes an error and the document is restored.
    ///
    /// Its steps: the command found and allowed; what it may change kept aside (the rollback,
    /// the undo step); the cursors it runs for; the command itself, a panic caught; then what
    /// its success or its failure means for the tab (dirty, history, recording, status).
    pub fn run(&mut self, id: &str, params: &Value) -> CmdResult {
        let reg = Arc::clone(&self.registry);
        let Some(spec) = reg.get(id) else { return Err(CmdError::Unknown(id.chars().take(80).collect())) };
        if let Some(why) = self.why_off(spec) {
            let e = CmdError::Disabled(format!("{id}: {why}"));
            self.show_error(&e);
            return Err(e);
        }
        if self.depth >= MAX_DEPTH {
            return Err(CmdError::Failed(format!("{id}: commands nested too deep")));
        }
        let watched = if self.depth == 0 { self.before_events() } else { None };
        let before = self.before(spec);
        let each = self.cursors_for(spec, params);
        let timer = crate::log::Timer::start();
        let result = self.call(spec, params, each);
        if result.is_ok() && spec.touches_files {
            self.files_version = self.files_version.wrapping_add(1);
        }
        self.ran = self.ran.wrapping_add(1);
        match &result {
            Ok(_) => {
                if self.depth == 0 {
                    self.clear_error_status();
                }
                let changed = self.succeeded(spec, params, &before);
                if self.depth == 0 && (watched.is_some() || self.plugins.has_news()) {
                    self.tell_events(watched.as_ref(), changed);
                }
                self.follow_styles();
            }
            Err(e) => self.failed(e, before),
        }
        if crate::log::verbose() {
            let ms = timer.ms().map_or(String::new(), |ms| format!(" {ms:.2} ms"));
            let outcome = match &result {
                Ok(_) => "ok".to_string(),
                Err(e) => format!("error: {e}"),
            };
            let indent = "  ".repeat(usize::from(self.depth));
            crate::log::debug(&format!("{indent}{id} {}{ms} {outcome}", crate::log::params(params)));
        }
        result
    }

    /// What a command may change, kept before it runs: the tab and the workspace to put back
    /// if it fails, and its undo step (pushed now, taken back if it changed nothing).
    fn before(&mut self, spec: &crate::CommandSpec) -> Before {
        // The note is copied once (its lines are shared, the list of them is not): for the
        // rollback and the undo step both. On a note of 200,000 lines a copy is a millisecond.
        let rollback = spec.mutates.then(|| {
            let doc = std::mem::replace(&mut self.tab.doc, Document::new());
            let tab = self.tab.clone();
            self.tab.doc = doc;
            Rollback { tab, doc: Arc::new(self.tab.doc.clone()), workspace: self.workspace }
        });
        // One undo step per top-level command; consecutive typing joins one step.
        let joins_typing = spec.joins_typing && self.tab.typing_open;
        // A command that loads a document starts a fresh history: no step to undo it.
        let checkpoint = spec.mutates && spec.history && !spec.loads && self.depth == 0 && !joins_typing;
        if checkpoint {
            let doc = rollback.as_ref().map_or_else(|| Arc::new(self.tab.doc.clone()), |r| Arc::clone(&r.doc));
            self.tab.history.push(Arc::new(Snapshot {
                label: spec.label,
                doc,
                sel: self.tab.sel,
                others: self.tab.others.clone(),
            }));
        }
        // A command may make another tab active (open in a new tab, close a tab): that tab's
        // note, undo history and dirty flag are its own, not this command's result.
        Before { rollback, checkpoint, tab: self.tab.id }
    }

    /// Whether the command runs once for each cursor; the other cursors go when it acts at
    /// one place only.
    fn cursors_for(&mut self, spec: &crate::CommandSpec, params: &Value) -> bool {
        let each = self.depth == 0
            && !self.tab.others.is_empty()
            && match spec.cursors {
                Cursors::Each => true,
                Cursors::EachWhenExtending => crate::cursors::at_each_when_moving(self, params),
                Cursors::One | Cursors::Keep => false,
            };
        let alone = match spec.cursors {
            Cursors::One => spec.mutates || spec.moves_caret || spec.loads,
            Cursors::EachWhenExtending => !each,
            Cursors::Each | Cursors::Keep => false,
        };
        if alone {
            self.tab.others.clear();
        }
        each
    }

    /// The command itself (for `each` cursor, or once), one level deeper; a panic becomes an
    /// error that quotes at most 200 characters of its message (it may quote the note).
    fn call(&mut self, spec: &crate::CommandSpec, params: &Value, each: bool) -> CmdResult {
        let run = &spec.run;
        self.depth += 1;
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if each { crate::cursors::run_each(self, spec, params) } else { run(self, params) }
        }));
        self.depth = self.depth.saturating_sub(1);
        caught.unwrap_or_else(|payload| {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let msg: String = msg.chars().take(200).collect();
            Err(CmdError::Failed(format!("{}: internal error ({msg}); nothing was changed", spec.id)))
        })
    }

    /// After a command that worked: the note's kinds follow its text, the tab is dirty if it
    /// changed (else its empty undo step goes), typing goes on or stops, the step is recorded,
    /// the selection kept within the note, the tabs saved. Answers whether the note changed.
    fn succeeded(&mut self, spec: &crate::CommandSpec, params: &Value, before: &Before) -> bool {
        let id = spec.id;
        let mut changed = false;
        if spec.mutates {
            self.tab.doc.ensure_nonempty();
            // Kinds follow the text: a command that typed `# ` made a heading. Only the lines it
            // changed (and what a fence there reaches) are classified again.
            match &before.rollback {
                Some(r) => self.tab.doc.reclassify_changed(&r.doc.blocks),
                None => self.tab.doc.reclassify(),
            }
            changed = self.mark_changed(before);
            if self.depth == 0 && !matches!(id, "edit.undo" | "edit.redo" | "edit.repeat") {
                self.last_command = Some((id.to_string(), params.clone()));
            }
        }
        if spec.moves_caret && !spec.mutates {
            self.tab.after_edit = false;
        }
        self.tab.typing_open = if spec.joins_typing {
            true
        } else if spec.mutates || spec.moves_caret {
            false
        } else {
            self.tab.typing_open
        };
        let recordable = spec.recordable && (spec.mutates || spec.moves_caret);
        if self.depth == 0
            && recordable
            && let Some(steps) = self.recording.as_mut()
        {
            steps.push((id.to_string(), params.clone()));
        }
        self.clamp_selection();
        if self.depth == 0 && self.keep_tabs {
            crate::tabs::saved::persist(self);
        }
        changed
    }

    /// What a command that may change the note did to the tab: another tab's note is left as
    /// it is; a note loaded starts a fresh history; a change makes it dirty and clears redo; no
    /// change takes back the empty undo step. The history keeps [`UNDO_MAX`] steps. Answers whether
    /// the tab's note changed.
    fn mark_changed(&mut self, before: &Before) -> bool {
        // A note with a file takes its title from the file's name: renaming it is no edit of
        // its text.
        let titled = self.tab.path.is_none();
        let changed = before.rollback.as_ref().is_none_or(|r| !same_document(&r.doc, &self.tab.doc, titled));
        if self.tab.id != before.tab {
            self.loaded = false;
            self.tab.after_edit = false;
        } else if std::mem::take(&mut self.loaded) {
            // A new document: not an edit of the old one.
            self.tab.history.clear();
            self.tab.redo.clear();
            self.tab.typing_open = false;
            self.tab.after_edit = false;
        } else if changed {
            self.tab.dirty = true;
            self.tab.after_edit = true;
            if before.checkpoint {
                self.tab.redo.clear();
            }
        } else if before.checkpoint {
            // Nothing changed: no empty undo step.
            self.tab.history.pop();
        }
        if self.tab.history.len() > UNDO_MAX {
            let extra = self.tab.history.len() - UNDO_MAX;
            self.tab.history.drain(..extra);
        }
        changed && self.tab.id == before.tab
    }

    /// After a command that failed: what it changed is put back (never into another tab: a
    /// command switches tabs last, after all that can fail), its undo step goes, the status
    /// bar says why.
    fn failed(&mut self, e: &CmdError, before: Before) {
        self.loaded = false;
        if self.tab.id != before.tab {
            // The safety net: this note never goes back into another tab.
        } else if let Some(r) = before.rollback {
            // The tab first: its undo step held the note too.
            self.tab = r.tab;
            self.tab.doc = Arc::unwrap_or_clone(r.doc);
            self.workspace = r.workspace;
        } else if before.checkpoint {
            self.tab.history.pop();
        }
        self.show_error(e);
    }

    /// The status bar says what failed, as the error's own text.
    fn show_error(&mut self, e: &CmdError) {
        let text = e.to_string();
        self.status_error = Some(text.clone());
        self.status = text;
    }

    /// After a command that worked: the error the status bar shows goes, unless the command
    /// (or a message set since) replaced it. A nested failure inside a command that worked leaves
    /// nothing behind either.
    fn clear_error_status(&mut self) {
        if let Some(error) = self.status_error.take()
            && self.status == error
        {
            self.status.clear();
        }
    }

    /// Run `f` as one step of undo, from inside a command declared without one
    /// (`.no_history()`): a keymap's command decides itself which of its keys change the note
    /// (`dw` does, `u` undoes). A step that changed nothing is no step.
    pub(crate) fn one_step<T>(
        &mut self,
        label: &'static str,
        f: impl FnOnce(&mut Session) -> Result<T, CmdError>,
    ) -> Result<T, CmdError> {
        let before = Arc::new(self.tab.doc.clone());
        let (sel, others) = (self.tab.sel, self.tab.others.clone());
        let done = f(self)?;
        if !same_document(&before, &self.tab.doc, self.tab.path.is_none()) {
            self.tab.history.push(Arc::new(Snapshot { label, doc: before, sel, others }));
            self.tab.redo.clear();
            if self.tab.history.len() > UNDO_MAX {
                let extra = self.tab.history.len() - UNDO_MAX;
                self.tab.history.drain(..extra);
            }
        }
        Ok(done)
    }

    /// Full screen in Focus Mode: only the note shows.
    pub fn focus_mode(&self) -> bool {
        self.workspace.focus
    }

    /// Focus Mode with deleting turned off: what is written stays (typing over a selection
    /// adds after it instead of replacing it).
    pub fn keeps_text(&self) -> bool {
        self.focus_mode() && !self.options.focus_allow_delete
    }

    /// Keep the selection on valid positions after any change.
    pub fn clamp_selection(&mut self) {
        self.tab.sel = Selection {
            anchor: self.tab.doc.clamp(self.tab.sel.anchor),
            focus: self.tab.doc.clamp(self.tab.sel.focus),
        };
        let doc = &self.tab.doc;
        for c in &mut self.tab.others {
            *c = Selection { anchor: doc.clamp(c.anchor), focus: doc.clamp(c.focus) };
        }
    }

    /// The selected text.
    pub fn selected_text(&self) -> String {
        let (a, b) = self.tab.sel.ordered();
        self.tab.doc.text_range(a, b).unwrap_or_default()
    }
}

/// Same content without comparing text: every block is the same shared allocation. The
/// title counts only when `titled` (a document without a file).
fn same_document(a: &Document, b: &Document, titled: bool) -> bool {
    (!titled || a.title == b.title)
        && a.frontmatter == b.frontmatter
        && a.source.frontmatter == b.source.frontmatter
        && a.blocks.len() == b.blocks.len()
        && a.blocks.iter().zip(&b.blocks).all(|(x, y)| Arc::ptr_eq(x, y))
}
