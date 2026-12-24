//! L4: Pyrite without a window. The engine holds an editing [`Session`], and everything a person
//! or an agent can do to it is a command. The window, the command line and the MCP server are
//! three ways of asking; none of them can do anything the others can't.
//!
//! # Where to start reading
//!
//! [`Session::run`] is the centre of the program: read it first, it is short. Then one command
//! from end to end, `insert` in [`cmd::text`]; then [`tabs::Tab`], what a session is mostly
//! made of. `docs/code` (« A letter reaches the disk ») follows a key from the window to the disk.
//!
//! # Everything is a command
//!
//! Each user-visible action is a [`CommandSpec`] with a stable id (`format.bold`, `file.save`),
//! a label, its place in the UI, a default shortcut, typed parameters ([`params!`]), an example
//! and a `run` function. Menus, toolbars, shortcuts, the command palette, the CLI, the control
//! channel and the MCP server all call [`Session::run`]. That one door is why a feature is
//! usable by agents the day it exists, and why the guarantees below hold for all of them.
//!
//! What a command needs from the system sits behind the same door: it is declared on its spec
//! as flags ([`CommandSpec::keeps_document`], `.caret()`, `.files()`…), so the rest of the
//! program never reads meaning into an id.
//!
//! # What a run does
//!
//! 1. Finds the command, asks it whether it can run now (`enabled`), parses its parameters into
//!    their type: anything wrong is an error naming the parameter, not a surprise further in.
//! 2. If it changes the document, keeps a copy of the tab to go back to, and pushes an undo
//!    step. A copy costs pointers: blocks are shared ([`pyrite_model`]).
//! 3. Runs it, inside `catch_unwind`: a panic becomes an error and the document comes back.
//!    That is a safety net, not a licence: no code here may panic.
//! 4. Derives what depends on the text (each line's kind), marks the tab dirty, or drops the
//!    empty undo step if nothing changed.
//!
//! # What holds, and what guards it
//!
//! - **No command ever panics, whatever it is given**: `hostile_params_never_panic` and
//!   `hostile_params_per_schema_never_panic` throw junk at every field of every command.
//! - **Every command works and undoes cleanly**: `every_example_runs_and_undo_restores`, also
//!   on graph and canvas tabs (`every_example_runs_on_graph_and_canvas_tabs`).
//! - **A note is only changed by an edit of it**, and saved by replacing the file whole
//!   ([`io::atomic_write`]): `editing_one_line_keeps_every_other_byte_of_the_file`.
//! - **Only [`io`] touches the file system**, under the session's [`FileAccess`]; on the web
//!   that file system is a memory one (`memfs`). Only [`dictionaries`] and
//!   [`remote`] go on the network, when the person said yes.
//! - **Nothing here knows of a window**: `cargo xtask layers` refuses a UI toolkit below L6.
//!
//! # Why it is built so
//!
//! *Tabs are values*: the active one is [`Session::tab`], the others wait whole, so a command
//! has one note to think about and a new kind of tab touches one type. *Commands are data
//! before they are code*: the palette's forms, the JSON Schemas for agents and the hostile tests
//! all come from the same description. *A failed command leaves nothing behind*, because a half
//! done edit in someone's notes is worse than no edit: a command that keeps the document has no
//! copy to go back to (a copy per caret move would cost a millisecond on a huge note), so it
//! checks everything that can fail first and changes things last.

pub mod agents;
pub mod appearance;
pub mod attachments;
pub mod bases;
pub mod bookmarks;
pub mod canvas;
pub mod catalog;
pub mod chat;
pub mod clock;
pub mod cmd;
pub mod completions;
pub mod conversations;
pub mod cursors;
pub mod desktop;
pub mod dictionaries;
pub mod disk;
pub mod embeddings;
pub mod excluded;
mod fsys;
pub mod fuzzy;
pub mod graph;
pub mod graph_view;
pub mod habits;
pub mod hints;
pub mod hotkeys;
pub mod html_copy;
pub mod html_paste;
pub mod icons;
pub mod io;
pub mod keymap;
pub mod log;
pub mod media;
#[cfg(any(target_arch = "wasm32", test))]
pub mod memfs;
pub mod memory;
pub mod mermaid;
pub mod names;
pub mod options;
pub mod panes;
pub mod params;
pub mod pdf;
pub mod plugins;
pub mod properties;
pub mod query;
pub mod raster;
pub mod recent;
pub mod recorder;
pub mod recovery;
pub mod relink;
pub mod remote;
mod rewrite;
pub mod sample;
mod session;
pub mod shows;
pub mod slash;
pub mod sound;
pub mod spell;
pub mod synthetic;
pub mod system_fonts;
pub mod system_trash;
pub mod tabs;
pub mod terminal;
pub mod vault;
pub mod vault_map;
pub mod window;
pub mod windows;

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

pub use graph::LinkGraph;
pub use io::FileAccess;
pub use pyrite_atlas as atlas;
pub use pyrite_extend as extend;
pub use pyrite_formats as formats;
pub use pyrite_geom::parallel;
pub use pyrite_i18n as i18n;
pub use pyrite_model as model;
pub use pyrite_render as render;
pub use pyrite_style as style;
pub use session::{LeftView, RightView, Selection, Session, TextAction, UNDO_MAX, Workspace};
pub use tabs::TabInfo;

/// Why a command didn't run. Its text is an answer to a person or an agent: it says what was wrong
/// and, when there is a way out, which.
#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum CmdError {
    /// No command has this id.
    #[error("unknown command `{0}` (list them with `commands`)")]
    Unknown(String),
    /// The parameters aren't those the command takes; the message names the one that is wrong.
    #[error("bad parameters: {0}")]
    Params(String),
    /// Not now: there is nothing to undo, no note is open…
    #[error("not available: {0}")]
    Disabled(String),
    /// The file is out of what the session may read or write ([`io::FileAccess`]).
    #[error("file access refused: {0}")]
    Access(String),
    /// The file changed on disk since Pyrite read it: writing would lose that change
    /// (`file.resolveConflict` says which version to keep).
    #[error("changed outside Pyrite: {0}")]
    Conflict(String),
    /// It ran, and couldn't: the reason, as a sentence.
    #[error("{0}")]
    Failed(String),
}

impl From<pyrite_model::ModelError> for CmdError {
    fn from(e: pyrite_model::ModelError) -> Self {
        CmdError::Failed(e.to_string())
    }
}

impl From<pyrite_formats::FormatError> for CmdError {
    fn from(e: pyrite_formats::FormatError) -> Self {
        CmdError::Failed(e.to_string())
    }
}

/// What a command answers: JSON, the same for the window, the command line and an agent.
pub type CmdResult = Result<Value, CmdError>;

/// `None` = enabled; `Some(reason)` = disabled, with a reason a user or an agent can act on.
pub type EnabledFn = fn(&Session) -> Option<&'static str>;
/// How a command runs: its parameters already checked against its type (see `params`).
pub type RunFn = Arc<dyn Fn(&mut Session, &Value) -> CmdResult + Send + Sync>;
/// Checks parameters without running the command (examples, forms, recorded macros).
pub type CheckFn = Arc<dyn Fn(&Value) -> Result<(), CmdError> + Send + Sync>;

/// A key a view gives a command, with the parameters it runs it with ([`CommandSpec::bindings`]):
/// Escape closes the graph, `Mod+1` goes to the first tab. It works while the command is
/// enabled and `when` allows, before any command's own shortcut, and isn't the user's to change.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    /// The key, as the registry writes it (`Escape`, `Mod+1`, `+`).
    pub key: &'static str,
    /// The parameters, a JSON object.
    pub params: &'static str,
    /// Where it applies, besides the command being enabled (`None`: wherever it is).
    pub when: Option<EnabledFn>,
}

impl Binding {
    /// `key` runs the command with `params` wherever the command is enabled.
    pub const fn new(key: &'static str, params: &'static str) -> Binding {
        Binding { key, params, when: None }
    }

    /// `key` runs the command with `params` only where `when` allows.
    pub const fn only(key: &'static str, params: &'static str, when: EnabledFn) -> Binding {
        Binding { key, params, when: Some(when) }
    }
}

/// A registered command.
#[derive(Clone)]
pub struct CommandSpec {
    /// Stable id `area.camelCase`. Never renamed once released (agents and macros use it).
    pub id: &'static str,
    /// Its name for a person, in English: the window translates it where it is shown.
    pub label: &'static str,
    /// Where it lives in the UI: `Home › Font`, `File`… (also the catalog's grouping).
    pub location: &'static str,
    /// Default shortcut in portable form (`Mod+B`, `Mod+Shift+Z`, `F7`); `Mod` = Ctrl, ⌘ on macOS.
    pub shortcut: &'static str,
    /// Other shortcuts that run it too, not shown (`Mod+Shift+P` for the palette, besides
    /// Obsidian's `Mod+P`).
    pub also: &'static [&'static str],
    /// Parameter summary for people and agents (`{"text": string}`), written from [`Self::shape`].
    pub params: String,
    /// The command's own remark about its parameters (after the summary).
    pub note: &'static str,
    /// Its parameters, typed (`None`: an untyped command, whatever object it is given).
    pub shape: Option<params::Shape>,
    /// Checks parameters against its type without running it.
    pub check: CheckFn,
    /// A JSON object of parameters that must work on the sample document (tested).
    pub example: &'static str,
    /// Its icon's name in [`icons::ICONS`] (menus, the palette, toolbars). Built-in commands
    /// get theirs from [`icons::for_command`].
    pub icon: &'static str,
    /// Changes the document (and so gets an undo step, dirty flag, rollback on failure);
    /// `false`: [`CommandSpec::keeps_document`].
    pub mutates: bool,
    /// Creates its own undo step (false for Undo and Redo themselves).
    pub history: bool,
    /// Replaces the document with another one (open, new): a fresh undo history, not an edit.
    pub loads: bool,
    /// It changes the vault's files: a file explorer reloads the tree after it.
    pub touches_files: bool,
    /// It moves the caret or the selection: it closes the typing step, is recorded in macros,
    /// and its shortcut works while the editor has the keyboard.
    pub moves_caret: bool,
    /// Macros record it (when it mutates or moves the caret).
    pub recordable: bool,
    /// Consecutive runs join one undo step (typing).
    pub joins_typing: bool,
    /// What it does with several cursors.
    pub cursors: cursors::Cursors,
    /// What the desktop window does around it besides running it (a view it opens, a dialog it
    /// asks with): [`shows::Shows`].
    pub shows: Option<shows::Shows>,
    /// The keys a view gives it, with their parameters ([`Binding`]).
    pub bindings: &'static [Binding],
    /// Listed in the command palette. `false` for a command whose window entry is another one
    /// (`search.global`, the data behind the search pane, is reached by
    /// `workspace.showSearch`): the palette offers one way to do one thing.
    pub palette: bool,
    /// Whether it can run now, and if not why.
    pub enabled: EnabledFn,
    /// What it does.
    pub run: RunFn,
}

fn always(_: &Session) -> Option<&'static str> {
    None
}

fn any_params(_: &Value) -> Result<(), CmdError> {
    Ok(())
}

impl CommandSpec {
    /// A command whose parameters are `P` ([`params!`](crate::params!)): the caller's JSON is
    /// parsed into it before `run`, unknown fields and wrong types refused with a message that
    /// names the field.
    pub fn new<P, F>(id: &'static str, label: &'static str, location: &'static str, run: F) -> Self
    where
        P: params::Params,
        F: Fn(&mut Session, P) -> CmdResult + Send + Sync + 'static,
    {
        let shape = P::shape();
        let mut spec = Self::raw(id, label, location, |_, _| Ok(Value::Null));
        spec.params = shape.summary("");
        spec.shape = Some(shape);
        spec.check = Arc::new(params::validate::<P>);
        spec.run = Arc::new(move |s: &mut Session, v: &Value| run(s, params::parse::<P>(v)?));
        spec
    }
    /// A command that reads its parameters itself from the JSON value (tests, extensions whose
    /// parameters are described at run time). Prefer [`Self::new`].
    pub fn raw(
        id: &'static str,
        label: &'static str,
        location: &'static str,
        run: fn(&mut Session, &Value) -> CmdResult,
    ) -> Self {
        CommandSpec {
            id,
            label,
            location,
            shortcut: "",
            also: &[],
            params: "{}".into(),
            note: "",
            shape: None,
            check: Arc::new(any_params),
            example: "{}",
            icon: "",
            mutates: true,
            history: true,
            loads: false,
            touches_files: false,
            moves_caret: false,
            recordable: true,
            joins_typing: false,
            cursors: cursors::Cursors::One,
            shows: None,
            bindings: &[],
            palette: true,
            enabled: always,
            run: Arc::new(run),
        }
    }
    /// Left out of the command palette: the window reaches it through another command
    /// ([`Self::palette`]). Agents, macros and the command line still run it.
    pub fn not_in_palette(mut self) -> Self {
        self.palette = false;
        self
    }
    /// The keys a view gives it ([`Binding`]).
    pub fn bindings(mut self, bindings: &'static [Binding]) -> Self {
        self.bindings = bindings;
        self
    }
    /// What the window does around it ([`shows::Shows`]).
    pub fn shows(mut self, shows: shows::Shows) -> Self {
        self.shows = Some(shows);
        self
    }
    /// Its default shortcut ([`Self::shortcut`]).
    pub fn key(mut self, s: &'static str) -> Self {
        self.shortcut = s;
        self
    }
    /// Other shortcuts ([`Self::also`]).
    pub fn also_keys(mut self, keys: &'static [&'static str]) -> Self {
        self.also = keys;
        self
    }
    /// The parameter summary of an untyped command ([`Self::raw`]).
    pub fn params(mut self, p: &'static str) -> Self {
        self.params = p.into();
        self
    }
    /// The command's remark about its parameters, shown after the summary.
    pub fn note(mut self, n: &'static str) -> Self {
        self.note = n;
        if let Some(shape) = &self.shape {
            self.params = shape.summary(n);
        }
        self
    }
    /// The JSON Schema of its parameters (an open object for an untyped command).
    pub fn schema(&self) -> Value {
        match &self.shape {
            Some(shape) => {
                let mut s = shape.schema();
                if !self.note.is_empty()
                    && let Value::Object(m) = &mut s
                {
                    m.insert("description".into(), Value::String(self.note.into()));
                }
                s
            }
            None => serde_json::json!({"type": "object", "description": self.params}),
        }
    }
    /// Parameters that work on the sample note. Not only for the reader: a test runs every command with
    /// its example, then undoes it (`every_example_runs_and_undo_restores`).
    pub fn example(mut self, e: &'static str) -> Self {
        self.example = e;
        self
    }
    /// Its icon, by name; without this, one is found from its id.
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = name;
        self
    }
    /// Leaves the document alone (navigation, view, queries, export): no undo step, no dirty
    /// flag, and no rollback. Such a command may still change other things (the tab shown,
    /// the panes, bookmarks, settings): it checks everything that can fail first and changes
    /// things last, so a failure leaves them as they were (`Session::run` puts back only what
    /// a command that changes the document touched: the active tab and the layout).
    pub fn keeps_document(mut self) -> Self {
        self.mutates = false;
        self.history = false;
        self
    }
    /// Whether the command changes the note's text (typing, deleting, formatting, Undo):
    /// Reading view doesn't run those from the window. Opening another note, renaming a file
    /// or changing the view aren't edits.
    pub fn edits_note(&self) -> bool {
        self.mutates && !self.loads && !self.touches_files && !self.moves_caret
    }
    /// Changes the document but manages the undo stacks itself (Undo, Redo).
    pub fn no_history(mut self) -> Self {
        self.history = false;
        self
    }
    /// Loads another document (see [`CommandSpec::loads`]).
    pub fn loads(mut self) -> Self {
        self.loads = true;
        self
    }
    /// It changes the vault's files (most of `file.*` and `vault.*`): the views read from
    /// them (the file explorer, backlinks, embeds) read them again after it. Never on a
    /// command that only reads: a view that runs it would then read again at every frame.
    pub fn files(mut self) -> Self {
        self.touches_files = true;
        self
    }
    /// It moves the caret or the selection (`caret.*`, `select.*`).
    pub fn caret(mut self) -> Self {
        self.moves_caret = true;
        self
    }
    /// Macros never record it (`tools.*`: recording, agents).
    pub fn unrecorded(mut self) -> Self {
        self.recordable = false;
        self
    }
    /// Consecutive runs join one undo step (`text.insert`).
    pub fn typing(mut self) -> Self {
        self.joins_typing = true;
        self
    }
    /// It acts at each cursor ([`cursors::Cursors::Each`]).
    pub fn at_each_cursor(mut self) -> Self {
        self.cursors = cursors::Cursors::Each;
        self
    }
    /// It moves the caret at each cursor while extending, else the main one only
    /// ([`cursors::Cursors::EachWhenExtending`]).
    pub fn at_each_cursor_when_extending(mut self) -> Self {
        self.cursors = cursors::Cursors::EachWhenExtending;
        self
    }
    /// It manages the cursors itself ([`cursors::Cursors::Keep`]).
    pub fn keep_cursors(mut self) -> Self {
        self.cursors = cursors::Cursors::Keep;
        self
    }
    /// When it can run (always, without this).
    pub fn when(mut self, f: EnabledFn) -> Self {
        self.enabled = f;
        self
    }
}

/// All commands by id.
pub struct Registry {
    specs: Vec<CommandSpec>,
    by_id: HashMap<&'static str, usize>,
}

impl Registry {
    /// The commands, each with its icon, found by id from now on.
    pub fn new(mut specs: Vec<CommandSpec>) -> Self {
        for s in &mut specs {
            if s.icon.is_empty() {
                s.icon = icons::for_command(s.id);
            }
        }
        let by_id = specs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        Registry { specs, by_id }
    }
    /// The command `id`.
    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.by_id.get(id).and_then(|i| self.specs.get(*i))
    }
    /// Every command, in the order they were declared.
    pub fn all(&self) -> &[CommandSpec] {
        &self.specs
    }
    /// The command list as JSON (`commands`, MCP `list_commands`, the command palette).
    pub fn describe(&self) -> Value {
        Value::Array(
            self.specs
                .iter()
                .map(|s| {
                    serde_json::json!({
                        "id": s.id, "label": s.label, "location": s.location, "shortcut": s.shortcut, "viewKeys": s.bindings.iter().map(|b| b.key).collect::<Vec<_>>(),
                        "params": s.params, "schema": s.schema(), "example": s.example, "mutates": s.mutates, "icon": s.icon,
                        "touchesFiles": s.touches_files, "movesCaret": s.moves_caret,
                    })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod answers;
#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_behavior;
#[cfg(test)]
mod tests_modules;
#[cfg(test)]
mod tests_plugins;
#[cfg(test)]
mod tests_terminal;
