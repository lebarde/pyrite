//! Pyrite engine: the editing session and its commands.
//!
//! **Everything is a command.** Each user-visible action is a [`CommandSpec`] with a stable id
//! (`format.bold`, `file.save`), a label, its place in the UI, a default shortcut, a parameter
//! description, an example and a `run` function. Menus, toolbars, shortcuts, the command
//! palette, the CLI, the control channel and the MCP server all call [`Session::run`].
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod agents;
pub mod appearance;
pub mod attachments;
pub mod bookmarks;
pub mod canvas;
pub mod catalog;
pub mod clock;
pub mod cmd;
pub mod desktop;
pub mod disk;
pub mod fuzzy;
pub mod graph;
pub mod graph_view;
pub mod icons;
pub mod io;
pub mod log;
pub mod mermaid;
pub mod options;
pub mod panes;
pub mod pdf;
pub mod query;
pub mod recent;
pub mod recovery;
pub mod relink;
pub mod sample;
mod session;
pub mod tabs;
pub mod vault;
pub mod window;

use std::collections::HashMap;

use serde_json::Value;

pub use graph::LinkGraph;
pub use io::FileAccess;
pub use pyrite_formats as formats;
pub use pyrite_model as model;
pub use pyrite_render as render;
pub use pyrite_style as style;
pub use session::{LeftView, RightView, Selection, Session, UNDO_MAX, Workspace};
pub use tabs::TabInfo;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum CmdError {
    #[error("unknown command `{0}` (list them with `commands`)")]
    Unknown(String),
    #[error("bad parameters: {0}")]
    Params(String),
    #[error("not available: {0}")]
    Disabled(String),
    #[error("file access refused: {0}")]
    Access(String),
    /// The file changed on disk since Pyrite read it: writing would lose that change
    /// (`file.resolveConflict` says which version to keep).
    #[error("changed outside Pyrite: {0}")]
    Conflict(String),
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

pub type CmdResult = Result<Value, CmdError>;

/// `None` = enabled; `Some(reason)` = disabled, with a reason a user or an agent can act on.
pub type EnabledFn = fn(&Session) -> Option<&'static str>;
pub type RunFn = fn(&mut Session, &Value) -> CmdResult;

/// A registered command.
#[derive(Clone)]
pub struct CommandSpec {
    /// Stable id `area.camelCase`. Never renamed once released (agents and macros use it).
    pub id: &'static str,
    pub label: &'static str,
    /// Where it lives in the UI: `Home › Font`, `File`… (also the catalog's grouping).
    pub location: &'static str,
    /// Default shortcut in portable form (`Mod+B`, `Mod+Shift+Z`, `F7`); `Mod` = Ctrl, ⌘ on macOS.
    pub shortcut: &'static str,
    /// Parameter description for people and agents (`{"text": string}`).
    pub params: &'static str,
    /// A JSON object of parameters that must work on the sample document (tested).
    pub example: &'static str,
    /// Its icon's name in [`icons::ICONS`] (menus, the palette, toolbars). Built-in commands
    /// get theirs from [`icons::for_command`].
    pub icon: &'static str,
    /// Changes the document (and so gets an undo step, dirty flag, rollback on failure).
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
    pub enabled: EnabledFn,
    pub run: RunFn,
}

fn always(_: &Session) -> Option<&'static str> {
    None
}

impl CommandSpec {
    pub const fn new(id: &'static str, label: &'static str, location: &'static str, run: RunFn) -> Self {
        CommandSpec {
            id,
            label,
            location,
            shortcut: "",
            params: "{}",
            example: "{}",
            icon: "",
            mutates: true,
            history: true,
            loads: false,
            touches_files: false,
            moves_caret: false,
            recordable: true,
            joins_typing: false,
            enabled: always,
            run,
        }
    }
    pub const fn key(mut self, s: &'static str) -> Self {
        self.shortcut = s;
        self
    }
    pub const fn params(mut self, p: &'static str) -> Self {
        self.params = p;
        self
    }
    pub const fn example(mut self, e: &'static str) -> Self {
        self.example = e;
        self
    }
    pub const fn icon(mut self, name: &'static str) -> Self {
        self.icon = name;
        self
    }
    /// Doesn't change the document (navigation, view, queries, export).
    pub const fn pure(mut self) -> Self {
        self.mutates = false;
        self.history = false;
        self
    }
    /// Changes the document but manages the undo stacks itself (Undo, Redo).
    pub const fn no_history(mut self) -> Self {
        self.history = false;
        self
    }
    /// Loads another document (see [`CommandSpec::loads`]).
    pub const fn loads(mut self) -> Self {
        self.loads = true;
        self
    }
    /// It changes the vault's files (`file.*`, `vault.*`).
    pub const fn files(mut self) -> Self {
        self.touches_files = true;
        self
    }
    /// It moves the caret or the selection (`caret.*`, `select.*`).
    pub const fn caret(mut self) -> Self {
        self.moves_caret = true;
        self
    }
    /// Macros never record it (`tools.*`: recording, agents).
    pub const fn unrecorded(mut self) -> Self {
        self.recordable = false;
        self
    }
    /// Consecutive runs join one undo step (`text.insert`).
    pub const fn typing(mut self) -> Self {
        self.joins_typing = true;
        self
    }
    pub const fn when(mut self, f: EnabledFn) -> Self {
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
    pub fn new(mut specs: Vec<CommandSpec>) -> Self {
        for s in &mut specs {
            if s.icon.is_empty() {
                s.icon = icons::for_command(s.id);
            }
        }
        let by_id = specs.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        Registry { specs, by_id }
    }
    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.by_id.get(id).and_then(|i| self.specs.get(*i))
    }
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
                        "id": s.id, "label": s.label, "location": s.location, "shortcut": s.shortcut,
                        "params": s.params, "example": s.example, "mutates": s.mutates, "icon": s.icon,
                        "touchesFiles": s.touches_files, "movesCaret": s.moves_caret,
                    })
                })
                .collect(),
        )
    }
    /// The command bound to a shortcut (`Mod+B`), if any.
    pub fn by_shortcut(&self, key: &str) -> Option<&CommandSpec> {
        self.specs.iter().find(|s| !s.shortcut.is_empty() && s.shortcut.eq_ignore_ascii_case(key))
    }
}

/// Parameter helpers: every parameter is hostile (wrong type, NaN, huge, missing).
pub mod p {
    use serde_json::Value;

    use crate::CmdError;

    pub fn str<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
        v.get(k).and_then(Value::as_str)
    }
    pub fn req_str<'a>(v: &'a Value, k: &str) -> Result<&'a str, CmdError> {
        str(v, k).ok_or_else(|| CmdError::Params(format!("`{k}` (string) is required")))
    }
    pub fn f64(v: &Value, k: &str) -> Option<f64> {
        v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite())
    }
    /// A non-negative integer, also from a finite float; `None` for anything else.
    pub fn usize(v: &Value, k: &str) -> Option<usize> {
        let x = v.get(k)?;
        x.as_u64()
            .or_else(|| x.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && *f <= u64::MAX as f64).map(|f| f as u64))
            .and_then(|n| usize::try_from(n).ok())
    }
    pub fn bool(v: &Value, k: &str) -> Option<bool> {
        v.get(k).and_then(Value::as_bool)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_behavior;
