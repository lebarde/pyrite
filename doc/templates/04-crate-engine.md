# 04 · L4 `engine` : la session, le registre de commandes, l'annulation, le catalogue

Le cœur de la méthode. Tout ce qu'un utilisateur, un script ou un agent peut faire passe par
**une seule fonction** : `Session::run(id, params)`. Voir
[`../doc/03-tout-est-commande.md`](../doc/03-tout-est-commande.md) et
[`../doc/04-session-undo-transactions.md`](../doc/04-session-undo-transactions.md).

Ce que `Session::run` garantit, pour chaque commande, sans que la commande ait à y penser :

| Garantie | Mécanisme |
|---|---|
| Une commande inconnue ou indisponible est une erreur lisible | `Registry::get`, puis `enabled(&Session)` qui renvoie la raison |
| Une commande qui échoue ne change **rien** | instantané (document, sélection, piles d'annulation) restauré sur `Err` |
| Une commande qui panique ne ferme pas l'application | `catch_unwind` → `CmdError::Failed`, document restauré |
| Chaque modification est annulable | un point de reprise par commande modifiante, au niveau 0 seulement |
| La frappe continue est **une** étape d'annulation | `typing_open` regroupe les `text.insert` consécutifs |
| Une commande sans effet ne crée pas d'étape d'annulation vide | comparaison par pointeurs `Arc` après exécution |
| Macros et Répéter fonctionnent pour toute commande | enregistrement des `(id, params)` dans `run` |
| Une commande composée (macro) est une seule étape | les commandes imbriquées (profondeur > 0) ne créent pas de point de reprise |
| La récursion est bornée | `MAX_DEPTH` |

Les **tests de structure** (`tests.rs`) vérifient ces garanties pour *toutes* les commandes à
la fois : une nouvelle commande en hérite sans qu'on écrive de test spécifique. Les tests de
**comportement** (`tests_behavior.rs`) figent le comportement observé du logiciel de référence,
ligne par ligne de `docs/behavior-parity.md`.

<!-- file: crates/engine/Cargo.toml -->
````toml
[package]
name = "{{app}}-engine"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} L4: session, undo, command registry, feature catalog, file I/O"

[dependencies]
{{app}}-model = { workspace = true }
{{app}}-formats = { workspace = true }
serde = { workspace = true }
serde_json = { workspace = true }
thiserror = { workspace = true }

[lints]
workspace = true
````

<!-- file: crates/engine/src/lib.rs -->
````rust
//! {{App}} engine: the editing session and its commands.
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

pub mod catalog;
pub mod cmd;
pub mod io;
pub mod sample;
mod session;

use std::collections::HashMap;

use serde_json::Value;

pub use io::FileAccess;
pub use {{app}}_formats as formats;
pub use {{app}}_model as model;
pub use session::{Selection, Session, UNDO_MAX};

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
    #[error("{0}")]
    Failed(String),
}

impl From<{{app}}_model::ModelError> for CmdError {
    fn from(e: {{app}}_model::ModelError) -> Self {
        CmdError::Failed(e.to_string())
    }
}

impl From<{{app}}_formats::FormatError> for CmdError {
    fn from(e: {{app}}_formats::FormatError) -> Self {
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
    /// Changes the document (and so gets an undo step, dirty flag, rollback on failure).
    pub mutates: bool,
    /// Creates its own undo step (false for Undo and Redo themselves).
    pub history: bool,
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
            mutates: true,
            history: true,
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
    pub fn new(specs: Vec<CommandSpec>) -> Self {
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
                        "params": s.params, "example": s.example, "mutates": s.mutates,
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
````

<!-- file: crates/engine/src/session.rs -->
````rust
//! The editing session: document, selection, undo/redo, file, status. One per window/document.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use {{app}}_model::{Document, Pos};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::io::FileAccess;
use crate::{CmdError, CmdResult, Registry};

/// Undo steps kept; older ones are dropped.
pub const UNDO_MAX: usize = 500;
/// Commands may run commands (Repeat, macros); this bounds the nesting.
const MAX_DEPTH: u8 = 4;

/// A selection: where it started (anchor) and where the caret is (focus).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: Pos,
    pub focus: Pos,
}

impl Selection {
    pub fn caret(p: Pos) -> Self {
        Selection { anchor: p, focus: p }
    }
    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }
    /// (start, end) in document order.
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.focus { (self.anchor, self.focus) } else { (self.focus, self.anchor) }
    }
}

/// One undo step: the state *before* a command. Shared, so cloning the stacks is cheap.
#[derive(Debug)]
pub(crate) struct Snapshot {
    pub label: &'static str,
    pub doc: Document,
    pub sel: Selection,
}

/// Everything a failed command must put back.
struct Rollback {
    doc: Document,
    sel: Selection,
    history: Vec<Arc<Snapshot>>,
    redo: Vec<Arc<Snapshot>>,
    typing_open: bool,
    dirty: bool,
}

pub struct Session {
    pub doc: Document,
    pub sel: Selection,
    /// The file the document was opened from or last saved to.
    pub path: Option<PathBuf>,
    pub dirty: bool,
    /// The last message for the status bar (errors included).
    pub status: String,
    /// Who edits: recorded on changes; agents should set their own name.
    pub author: String,
    /// What files commands may read and write (agents are confined).
    pub access: FileAccess,
    pub(crate) history: Vec<Arc<Snapshot>>,
    pub(crate) redo: Vec<Arc<Snapshot>>,
    pub(crate) typing_open: bool,
    pub(crate) last_command: Option<(String, Value)>,
    pub(crate) recording: Option<Vec<(String, Value)>>,
    depth: u8,
    registry: Arc<Registry>,
}

fn default_registry() -> Arc<Registry> {
    static REG: OnceLock<Arc<Registry>> = OnceLock::new();
    Arc::clone(REG.get_or_init(|| Arc::new(crate::cmd::registry())))
}

impl Session {
    pub fn new(doc: Document) -> Self {
        Self::with_registry(doc, default_registry())
    }

    /// A session with its own registry (tests, plugins).
    pub fn with_registry(doc: Document, registry: Arc<Registry>) -> Self {
        Session {
            doc,
            sel: Selection::default(),
            path: None,
            dirty: false,
            status: String::new(),
            author: "{{App}} User".into(),
            access: FileAccess::Unrestricted,
            history: Vec::new(),
            redo: Vec::new(),
            typing_open: false,
            last_command: None,
            recording: None,
            depth: 0,
            registry,
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Labels of the undo steps, most recent first (the Undo list).
    pub fn undo_labels(&self) -> Vec<&'static str> {
        self.history.iter().rev().map(|s| s.label).collect()
    }

    /// Run a command by id with JSON params: the single entry point for the UI, the CLI, the
    /// control channel and MCP. A failed command leaves everything as it was; a panic inside a
    /// command becomes an error and the document is restored.
    pub fn run(&mut self, id: &str, params: &Value) -> CmdResult {
        let reg = Arc::clone(&self.registry);
        let Some(spec) = reg.get(id) else { return Err(CmdError::Unknown(id.chars().take(80).collect())) };
        if let Some(why) = (spec.enabled)(self) {
            let e = CmdError::Disabled(format!("{id}: {why}"));
            self.status = e.to_string();
            return Err(e);
        }
        if self.depth >= MAX_DEPTH {
            return Err(CmdError::Failed(format!("{id}: commands nested too deep")));
        }
        let rollback = spec.mutates.then(|| Rollback {
            doc: self.doc.clone(),
            sel: self.sel,
            history: self.history.clone(),
            redo: self.redo.clone(),
            typing_open: self.typing_open,
            dirty: self.dirty,
        });
        // One undo step per top-level command; consecutive typing joins one step.
        let joins_typing = id == "text.insert" && self.typing_open;
        let checkpoint = spec.mutates && spec.history && self.depth == 0 && !joins_typing;
        if checkpoint {
            self.history.push(Arc::new(Snapshot { label: spec.label, doc: self.doc.clone(), sel: self.sel }));
        }
        let run = spec.run;
        self.depth += 1;
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self, params)));
        self.depth = self.depth.saturating_sub(1);
        let result = caught.unwrap_or_else(|payload| {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            // Never echo document text in full: the message may quote it.
            let msg: String = msg.chars().take(200).collect();
            Err(CmdError::Failed(format!("{id}: internal error ({msg}); nothing was changed")))
        });
        match &result {
            Ok(_) => {
                if spec.mutates {
                    self.doc.ensure_nonempty();
                    let changed = rollback.as_ref().is_none_or(|r| !same_document(&r.doc, &self.doc));
                    if changed {
                        self.dirty = true;
                        if checkpoint {
                            self.redo.clear();
                        }
                    } else if checkpoint {
                        // Nothing changed: no empty undo step.
                        self.history.pop();
                    }
                    if self.history.len() > UNDO_MAX {
                        let extra = self.history.len() - UNDO_MAX;
                        self.history.drain(..extra);
                    }
                    if self.depth == 0 && !matches!(id, "edit.undo" | "edit.redo" | "edit.repeat") {
                        self.last_command = Some((id.to_string(), params.clone()));
                    }
                }
                self.typing_open = if id == "text.insert" {
                    true
                } else if spec.mutates || id.starts_with("caret.") || id.starts_with("select.") {
                    false
                } else {
                    self.typing_open
                };
                let recordable = spec.mutates || id.starts_with("caret.") || id.starts_with("select.");
                if self.depth == 0
                    && recordable
                    && !id.starts_with("tools.")
                    && let Some(steps) = self.recording.as_mut()
                {
                    steps.push((id.to_string(), params.clone()));
                }
                self.clamp_selection();
            }
            Err(e) => {
                if let Some(r) = rollback {
                    self.doc = r.doc;
                    self.sel = r.sel;
                    self.history = r.history;
                    self.redo = r.redo;
                    self.typing_open = r.typing_open;
                    self.dirty = r.dirty;
                } else if checkpoint {
                    self.history.pop();
                }
                self.status = e.to_string();
            }
        }
        result
    }

    /// Keep the selection on valid positions after any change.
    pub fn clamp_selection(&mut self) {
        self.sel = Selection { anchor: self.doc.clamp(self.sel.anchor), focus: self.doc.clamp(self.sel.focus) };
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = self.sel.ordered();
        self.doc.text_range(a, b).unwrap_or_default()
    }
}

/// Same content without comparing text: every block is the same shared allocation.
fn same_document(a: &Document, b: &Document) -> bool {
    a.title == b.title
        && a.blocks.len() == b.blocks.len()
        && a.blocks.iter().zip(&b.blocks).all(|(x, y)| Arc::ptr_eq(x, y))
}
````

<!-- file: crates/engine/src/io.rs -->
````rust
//! File I/O dispatch: the only place in the engine that touches the file system (a test keeps
//! command modules from doing it on their own). Paths are checked against the session's
//! [`FileAccess`]; saves are atomic (temporary sibling, sync, rename): a failed save never
//! damages the previous file.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use {{app}}_formats::{Format, MAX_INPUT_BYTES};
use {{app}}_model::Document;

use crate::CmdError;

/// What files commands may read and write.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FileAccess {
    /// The desktop app and the CLI: the user's own rights.
    #[default]
    Unrestricted,
    /// Agents: only below these roots (canonical); `None` grants nothing.
    Confined { read: Option<PathBuf>, write: Option<PathBuf> },
}

impl FileAccess {
    pub fn deny_all() -> Self {
        FileAccess::Confined { read: None, write: None }
    }

    /// Confine to existing folders (made canonical, so links can't lead out).
    pub fn confined(read: Option<&Path>, write: Option<&Path>) -> Result<Self, String> {
        let canon = |p: &Path| -> Result<PathBuf, String> {
            let c = fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
            if c.is_dir() { Ok(c) } else { Err(format!("{}: not a folder", p.display())) }
        };
        Ok(FileAccess::Confined { read: read.map(canon).transpose()?, write: write.map(canon).transpose()? })
    }

    pub fn check_read(&self, p: &Path) -> Result<PathBuf, CmdError> {
        self.check(p, true)
    }

    pub fn check_write(&self, p: &Path) -> Result<PathBuf, CmdError> {
        self.check(p, false)
    }

    fn check(&self, p: &Path, read: bool) -> Result<PathBuf, CmdError> {
        let resolved = resolve(p)?;
        let FileAccess::Confined { read: r, write: w } = self else { return Ok(resolved) };
        let (root, what) = if read { (r, "read") } else { (w, "write") };
        match root {
            None => Err(CmdError::Access(format!("{what} access is not granted: {}", p.display()))),
            Some(root) if resolved.starts_with(root) => Ok(resolved),
            Some(root) => Err(CmdError::Access(format!("outside the {what} root {}: {}", root.display(), p.display()))),
        }
    }
}

/// Absolute, with links followed; for a file that doesn't exist yet, its folder must exist and
/// the name must be a plain name (no `..`).
fn resolve(p: &Path) -> Result<PathBuf, CmdError> {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().map_err(|e| CmdError::Failed(format!("current folder: {e}")))?.join(p)
    };
    if let Ok(c) = fs::canonicalize(&abs) {
        return Ok(c);
    }
    let name = match abs.components().next_back() {
        Some(Component::Normal(n)) => n.to_owned(),
        _ => return Err(CmdError::Params(format!("not a file name: {}", p.display()))),
    };
    let parent = abs.parent().ok_or_else(|| CmdError::Params(format!("no folder: {}", p.display())))?;
    let parent = fs::canonicalize(parent).map_err(|e| CmdError::Failed(format!("{}: {e}", parent.display())))?;
    Ok(parent.join(name))
}

/// The format a path's extension names.
pub fn format_of(p: &Path) -> Result<Format, CmdError> {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    Ok(Format::from_extension(ext)?)
}

pub fn open_path(access: &FileAccess, p: &Path) -> Result<(Document, PathBuf), CmdError> {
    let path = access.check_read(p)?;
    let format = format_of(&path)?;
    let len = fs::metadata(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?.len();
    if len > MAX_INPUT_BYTES as u64 {
        return Err(CmdError::Failed(format!("{}: larger than {MAX_INPUT_BYTES} bytes", p.display())));
    }
    let bytes = fs::read(&path).map_err(|e| CmdError::Failed(format!("{}: {e}", p.display())))?;
    Ok(({{app}}_formats::read(format, &bytes)?, path))
}

pub fn save_path(access: &FileAccess, p: &Path, doc: &Document) -> Result<(Format, PathBuf), CmdError> {
    let path = access.check_write(p)?;
    let format = format_of(&path)?;
    let bytes = {{app}}_formats::write(format, doc)?;
    atomic_write(&path, &bytes).map_err(|e| CmdError::Failed(format!("couldn't save {}: {e}", p.display())))?;
    Ok((format, path))
}

/// Write to an exclusively created sibling, sync it, then rename over the destination.
/// The original stays intact until the new content is safely on disk.
pub fn atomic_write(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = dest.with_file_name(format!(".{{app}}-save-{}-{id}.tmp", std::process::id()));
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("{{app}}-io-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn confinement_refuses_paths_outside_the_roots() {
        let root = temp_dir("confine");
        let inside = root.join("in.txt");
        fs::write(&inside, "x").unwrap();
        let access = FileAccess::confined(Some(&root), None).unwrap();
        assert!(access.check_read(&inside).is_ok());
        assert!(access.check_read(&root.join("../x.txt")).is_err());
        assert!(matches!(access.check_write(&root.join("out.txt")), Err(CmdError::Access(_))));
        assert!(matches!(FileAccess::deny_all().check_read(&inside), Err(CmdError::Access(_))));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn save_then_open_round_trips_and_leaves_no_temporary_file() {
        let root = temp_dir("save");
        let doc = Document::from_text("Hello\nWorld").unwrap();
        let file = root.join("a.{{app}}");
        save_path(&FileAccess::Unrestricted, &file, &doc).unwrap();
        let (back, _) = open_path(&FileAccess::Unrestricted, &file).unwrap();
        assert_eq!(back, doc);
        let names: Vec<_> = fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 1, "{names:?}");
        let _ = fs::remove_dir_all(&root);
    }
}
````

<!-- file: crates/engine/src/sample.rs -->
````rust
//! The sample document: original text written for {{App}} (never copied from the reference
//! application's templates or samples). Used by `--sample`, the tests and the screenshots.

use {{app}}_model::{BlockKind, Document};

pub fn sample_document() -> Document {
    let text = "The {{App}} Handbook\n\
                {{App}} is built one command at a time.\n\
                Every action has an id, and every id can be run by a person, a script or an agent.\n\
                Getting started\n\
                Type anywhere, undo anything, and save without fear: a failed save never touches your file.";
    let mut d = Document::from_text(text).unwrap_or_default();
    d.title = "The {{App}} Handbook".into();
    let _ =
        d.update_blocks({{app}}_model::Pos::new(0, 0), {{app}}_model::Pos::new(0, 0), |b| b.kind = BlockKind::Heading1);
    let _ =
        d.update_blocks({{app}}_model::Pos::new(3, 0), {{app}}_model::Pos::new(3, 0), |b| b.kind = BlockKind::Heading2);
    d
}
````

<!-- file: crates/engine/src/cmd/mod.rs -->
````rust
//! Command implementations, one module per area. Each module exposes `specs()`.
//! Command modules never touch the file system: they go through `crate::io` (tested).

pub mod caret;
pub mod document;
pub mod edit;
pub mod file;
pub mod format;
pub mod text;
pub mod tools;

use {{app}}_model::Pos;
use serde_json::Value;

use crate::{CmdError, Registry, Session};

/// The full registry.
pub fn registry() -> Registry {
    let mut v = Vec::new();
    v.extend(text::specs());
    v.extend(caret::specs());
    v.extend(edit::specs());
    v.extend(format::specs());
    v.extend(document::specs());
    v.extend(file::specs());
    v.extend(tools::specs());
    Registry::new(v)
}

/// Parse a position `{"block": 0, "off": 3}`; it must exist in the document.
pub fn parse_pos(s: &Session, v: Option<&Value>) -> Result<Option<Pos>, CmdError> {
    let Some(v) = v else { return Ok(None) };
    let p: Pos = serde_json::from_value(v.clone())
        .map_err(|_| CmdError::Params("a position is {\"block\": n, \"off\": byte offset}".into()))?;
    s.doc.check(p)?;
    Ok(Some(p))
}

/// Enabled-check helpers shared by the modules.
pub fn has_selection(s: &Session) -> Option<&'static str> {
    if s.sel.is_collapsed() { Some("select some text first") } else { None }
}
````

<!-- file: crates/engine/src/cmd/text.rs -->
````rust
//! Typing: insert, Enter, Backspace, Delete. Behaviour follows docs/behavior-parity.md.

use {{app}}_model::BlockKind;
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("text.insert", "Type Text", "Keyboard", insert)
            .params(r#"{"text": string}"#)
            .example(r#"{"text": "Hello"}"#),
        CommandSpec::new("text.enter", "New Paragraph", "Keyboard", enter).key("Enter"),
        CommandSpec::new("text.backspace", "Delete Backward", "Keyboard", backspace).key("Backspace"),
        CommandSpec::new("text.delete", "Delete Forward", "Keyboard", delete).key("Delete"),
    ]
}

/// Replace the selection (if any) and return where the caret lands.
fn delete_selection(s: &mut Session) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let at = s.doc.delete_range(a, b)?;
    s.sel = Selection::caret(at);
    Ok(json!({}))
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?;
    delete_selection(s)?;
    let end = s.doc.insert_text(s.sel.focus, text)?;
    s.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}

fn enter(s: &mut Session, _: &Value) -> CmdResult {
    delete_selection(s)?;
    let at = s.sel.focus;
    let block = s.doc.block(at.block).cloned().unwrap_or_default();
    let at_end = at.off == block.text.len();
    let end = s.doc.insert_text(at, "\n")?;
    // As in the reference application: Enter at the end of a heading starts a Normal paragraph.
    if at_end && block.kind != BlockKind::Normal {
        s.doc.update_blocks(end, end, |b| b.kind = BlockKind::Normal)?;
    }
    s.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}

fn backspace(s: &mut Session, _: &Value) -> CmdResult {
    if !s.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(prev) = s.doc.prev(s.sel.focus) else { return Ok(json!({"changed": false})) };
    let at = s.doc.delete_range(prev, s.sel.focus)?;
    s.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

fn delete(s: &mut Session, _: &Value) -> CmdResult {
    if !s.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(next) = s.doc.next(s.sel.focus) else { return Ok(json!({"changed": false})) };
    let at = s.doc.delete_range(s.sel.focus, next)?;
    s.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}
````

<!-- file: crates/engine/src/cmd/caret.rs -->
````rust
//! Caret movement and selection. Pure: they never change the document.

use serde_json::{Value, json};

use crate::cmd::parse_pos;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    let ext = r#"{"extend"?: bool}"#;
    vec![
        CommandSpec::new("caret.left", "Move Left", "Keyboard", left).key("Left").params(ext).pure(),
        CommandSpec::new("caret.right", "Move Right", "Keyboard", right).key("Right").params(ext).pure(),
        CommandSpec::new("caret.lineStart", "Start of Paragraph", "Keyboard", home).key("Home").params(ext).pure(),
        CommandSpec::new("caret.lineEnd", "End of Paragraph", "Keyboard", end).key("End").params(ext).pure(),
        CommandSpec::new("caret.docStart", "Start of Document", "Keyboard", doc_start)
            .key("Mod+Home")
            .params(ext)
            .pure(),
        CommandSpec::new("caret.docEnd", "End of Document", "Keyboard", doc_end).key("Mod+End").params(ext).pure(),
        CommandSpec::new("select.all", "Select All", "Edit › Selection", all).key("Mod+A").pure(),
        CommandSpec::new("select.set", "Set Selection", "Agents", set)
            .params(r#"{"anchor": {"block": n, "off": n}, "focus"?: {"block": n, "off": n}}"#)
            .example(r#"{"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 4}}"#)
            .pure(),
        CommandSpec::new("select.text", "Select Text", "Agents", select_text)
            .params(r#"{"text": string, "occurrence"?: n (1-based)}"#)
            .example(r#"{"text": "command"}"#)
            .pure(),
    ]
}

fn place(s: &mut Session, v: &Value, to: {{app}}_model::Pos) -> CmdResult {
    let extend = p::bool(v, "extend").unwrap_or(false);
    s.sel = if extend { Selection { anchor: s.sel.anchor, focus: to } } else { Selection::caret(to) };
    Ok(json!({"selection": s.sel}))
}

fn left(s: &mut Session, v: &Value) -> CmdResult {
    let to = if !s.sel.is_collapsed() && !p::bool(v, "extend").unwrap_or(false) {
        s.sel.ordered().0
    } else {
        s.doc.prev(s.sel.focus).unwrap_or(s.sel.focus)
    };
    place(s, v, to)
}

fn right(s: &mut Session, v: &Value) -> CmdResult {
    let to = if !s.sel.is_collapsed() && !p::bool(v, "extend").unwrap_or(false) {
        s.sel.ordered().1
    } else {
        s.doc.next(s.sel.focus).unwrap_or(s.sel.focus)
    };
    place(s, v, to)
}

fn home(s: &mut Session, v: &Value) -> CmdResult {
    let to = {{app}}_model::Pos::new(s.sel.focus.block, 0);
    place(s, v, to)
}

fn end(s: &mut Session, v: &Value) -> CmdResult {
    let b = s.sel.focus.block;
    let to = {{app}}_model::Pos::new(b, s.doc.block(b).map_or(0, |x| x.text.len()));
    place(s, v, to)
}

fn doc_start(s: &mut Session, v: &Value) -> CmdResult {
    let to = s.doc.start();
    place(s, v, to)
}

fn doc_end(s: &mut Session, v: &Value) -> CmdResult {
    let to = s.doc.end();
    place(s, v, to)
}

fn all(s: &mut Session, _: &Value) -> CmdResult {
    s.sel = Selection { anchor: s.doc.start(), focus: s.doc.end() };
    Ok(json!({"selection": s.sel}))
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let anchor = parse_pos(s, v.get("anchor"))?.ok_or_else(|| CmdError::Params("`anchor` is required".into()))?;
    let focus = parse_pos(s, v.get("focus"))?.unwrap_or(anchor);
    s.sel = Selection { anchor, focus };
    Ok(json!({"selection": s.sel}))
}

fn select_text(s: &mut Session, v: &Value) -> CmdResult {
    let needle = p::req_str(v, "text")?;
    if needle.is_empty() || needle.contains('\n') {
        return Err(CmdError::Params("`text` must be non-empty and on one line".into()));
    }
    let wanted = p::usize(v, "occurrence").unwrap_or(1).max(1);
    let mut seen = 0usize;
    for (i, b) in s.doc.blocks.iter().enumerate() {
        for (off, _) in b.text.match_indices(needle) {
            seen += 1;
            if seen == wanted {
                let a = {{app}}_model::Pos::new(i, off);
                let f = {{app}}_model::Pos::new(i, off + needle.len());
                s.sel = Selection { anchor: a, focus: f };
                return Ok(json!({"selection": s.sel}));
            }
        }
    }
    Err(CmdError::Failed(format!(
        "`{}` found {seen} time(s), not {wanted}",
        needle.chars().take(40).collect::<String>()
    )))
}
````

<!-- file: crates/engine/src/cmd/edit.rs -->
````rust
//! Undo, Redo, Repeat. Undo and Redo manage the stacks themselves (`no_history`).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::session::Snapshot;
use crate::{CmdError, CmdResult, CommandSpec, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.undo", "Undo", "Quick Access", undo)
            .key("Mod+Z")
            .no_history()
            .when(|s| if s.can_undo() { None } else { Some("nothing to undo") }),
        CommandSpec::new("edit.redo", "Redo", "Quick Access", redo)
            .key("Mod+Y")
            .no_history()
            .when(|s| if s.can_redo() { None } else { Some("nothing to redo") }),
        CommandSpec::new("edit.repeat", "Repeat", "Quick Access", repeat)
            .key("F4")
            .when(|s| if s.last_command.is_some() { None } else { Some("nothing to repeat") }),
    ]
}

fn undo(s: &mut Session, _: &Value) -> CmdResult {
    let snap = s.history.pop().ok_or_else(|| CmdError::Disabled("nothing to undo".into()))?;
    s.redo.push(Arc::new(Snapshot { label: snap.label, doc: s.doc.clone(), sel: s.sel }));
    s.doc = snap.doc.clone();
    s.sel = snap.sel;
    Ok(json!({"undone": snap.label}))
}

fn redo(s: &mut Session, _: &Value) -> CmdResult {
    let snap = s.redo.pop().ok_or_else(|| CmdError::Disabled("nothing to redo".into()))?;
    s.history.push(Arc::new(Snapshot { label: snap.label, doc: s.doc.clone(), sel: s.sel }));
    s.doc = snap.doc.clone();
    s.sel = snap.sel;
    Ok(json!({"redone": snap.label}))
}

fn repeat(s: &mut Session, _: &Value) -> CmdResult {
    let (id, params) = s.last_command.clone().ok_or_else(|| CmdError::Disabled("nothing to repeat".into()))?;
    s.run(&id, &params)
}
````

<!-- file: crates/engine/src/cmd/format.rs -->
````rust
//! Character and paragraph formatting.

use {{app}}_model::BlockKind;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.bold", "Bold", "Home › Font", bold)
            .key("Mod+B")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.heading", "Heading", "Home › Styles", heading)
            .params(r#"{"level": 0 | 1 | 2 | "quote"}"#)
            .example(r#"{"level": 1}"#),
        CommandSpec::new("format.state", "Formatting State", "Agents", state).pure(),
    ]
}

fn bold(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let current = s.doc.block(a.block).is_some_and(|x| x.bold);
    let value = p::bool(v, "value").unwrap_or(!current);
    s.doc.update_blocks(a, b, |blk| blk.bold = value)?;
    Ok(json!({"bold": value}))
}

fn heading(s: &mut Session, v: &Value) -> CmdResult {
    let kind = match v.get("level") {
        Some(Value::String(q)) if q == "quote" => BlockKind::Quote,
        Some(l) => match l.as_u64() {
            Some(0) => BlockKind::Normal,
            Some(1) => BlockKind::Heading1,
            Some(2) => BlockKind::Heading2,
            _ => return Err(CmdError::Params("`level` is 0, 1, 2 or \"quote\"".into())),
        },
        None => return Err(CmdError::Params("`level` is required".into())),
    };
    let (a, b) = s.sel.ordered();
    s.doc.update_blocks(a, b, |blk| blk.kind = kind)?;
    Ok(json!({"kind": kind}))
}

fn state(s: &mut Session, _: &Value) -> CmdResult {
    let b = s.doc.block(s.sel.focus.block).cloned().unwrap_or_default();
    Ok(json!({"bold": b.bold, "kind": b.kind}))
}
````

<!-- file: crates/engine/src/cmd/document.rs -->
````rust
//! Whole-document queries and edits, mostly for agents: they can check their work through
//! `document.inspect` without a screenshot.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("document.getText", "Get Text", "Agents", get_text).pure(),
        CommandSpec::new("document.inspect", "Inspect Document", "Agents", inspect).pure(),
        CommandSpec::new("document.setText", "Set Text", "Agents", set_text)
            .params(r#"{"text": string}"#)
            .example(r#"{"text": "One\nTwo"}"#),
        CommandSpec::new("document.setTitle", "Set Title", "File › Properties", set_title)
            .params(r#"{"title": string}"#)
            .example(r#"{"title": "Notes"}"#),
    ]
}

fn get_text(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"text": s.doc.plain_text()}))
}

fn inspect(s: &mut Session, _: &Value) -> CmdResult {
    let blocks: Vec<Value> = s
        .doc
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| json!({"index": i, "text": b.text, "kind": b.kind, "bold": b.bold}))
        .collect();
    Ok(json!({
        "title": s.doc.title,
        "blocks": blocks,
        "selection": s.sel,
        "selectedText": s.selected_text(),
        "words": s.doc.word_count(),
        "dirty": s.dirty,
        "path": s.path,
        "undo": s.undo_labels(),
    }))
}

fn set_text(s: &mut Session, v: &Value) -> CmdResult {
    s.doc.set_text(p::req_str(v, "text")?)?;
    s.sel = Selection::caret(s.doc.end());
    Ok(json!({"blocks": s.doc.blocks.len()}))
}

fn set_title(s: &mut Session, v: &Value) -> CmdResult {
    let t = p::req_str(v, "title")?;
    if t.chars().count() > 1000 {
        return Err(CmdError::Params("`title` is limited to 1000 characters".into()));
    }
    s.doc.title = t.to_string();
    Ok(json!({"title": t}))
}
````

<!-- file: crates/engine/src/cmd/file.rs -->
````rust
//! File commands. They never touch the file system themselves: `crate::io` does, under the
//! session's `FileAccess`. Programmatic calls never open a dialog: the UI asks for a path and
//! then runs the same command with it.

use std::path::PathBuf;

use {{app}}_model::Document;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.new", "New", "File", new).key("Mod+N"),
        CommandSpec::new("file.open", "Open", "File", open)
            .key("Mod+O")
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "example.{{app}}"}"#),
        CommandSpec::new("file.save", "Save", "File", save)
            .key("Mod+S")
            .params(r#"{"path"?: string (default: the document's file)}"#)
            .example(r#"{"path": "example.{{app}}"}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save)
            .key("Mod+Shift+S")
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "example.txt"}"#)
            .pure(),
    ]
}

fn new(s: &mut Session, _: &Value) -> CmdResult {
    s.doc = Document::new();
    s.sel = Selection::default();
    s.path = None;
    Ok(json!({}))
}

fn open(s: &mut Session, v: &Value) -> CmdResult {
    let path = PathBuf::from(p::req_str(v, "path")?);
    let (doc, resolved) = io::open_path(&s.access, &path)?;
    s.doc = doc;
    s.sel = Selection::default();
    s.path = Some(resolved);
    Ok(json!({"blocks": s.doc.blocks.len()}))
}

fn save(s: &mut Session, v: &Value) -> CmdResult {
    let path = match p::str(v, "path") {
        Some(p) => PathBuf::from(p),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`path` is required for a new document".into()))?,
    };
    let (format, resolved) = io::save_path(&s.access, &path, &s.doc)?;
    // A lossy format keeps the document "dirty" against its native file.
    if !format.is_lossy() {
        s.path = Some(resolved.clone());
        s.dirty = false;
    }
    Ok(json!({"path": resolved, "lossy": format.is_lossy()}))
}
````

<!-- file: crates/engine/src/cmd/tools.rs -->
````rust
//! Tools: word count, macro recording and playback. A macro is a list of (command, params):
//! the same thing an agent sends, so recorded macros double as scripts.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session};

/// Steps a macro may contain.
const MAX_MACRO_STEPS: usize = 10_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("tools.wordCount", "Word Count", "Review › Proofing", word_count).pure(),
        CommandSpec::new("tools.recordMacro", "Record Macro", "View › Macros", record)
            .params(r#"{"action": "start" | "stop"}"#)
            .example(r#"{"action": "start"}"#)
            .pure(),
        CommandSpec::new("tools.playMacro", "Play Macro", "View › Macros", play)
            .params(r#"{"steps": [{"command": id, "params"?: object}]}"#)
            .example(
                r#"{"steps": [{"command": "caret.docEnd"}, {"command": "text.insert", "params": {"text": "!"}}]}"#,
            ),
    ]
}

fn word_count(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"words": s.doc.word_count(), "characters": s.doc.plain_text().chars().count()}))
}

fn record(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("action").and_then(Value::as_str) {
        Some("start") => {
            s.recording = Some(Vec::new());
            Ok(json!({"recording": true}))
        }
        Some("stop") => {
            let steps = s.recording.take().ok_or_else(|| CmdError::Disabled("not recording".into()))?;
            let steps: Vec<Value> = steps.into_iter().map(|(c, p)| json!({"command": c, "params": p})).collect();
            Ok(json!({"steps": steps}))
        }
        _ => Err(CmdError::Params("`action` is \"start\" or \"stop\"".into())),
    }
}

/// All steps or none: the first failing step fails the macro and `Session::run` rolls back.
fn play(s: &mut Session, v: &Value) -> CmdResult {
    let steps = v
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Params("`steps` (array) is required".into()))?;
    if steps.len() > MAX_MACRO_STEPS {
        return Err(CmdError::Params(format!("at most {MAX_MACRO_STEPS} steps")));
    }
    for (i, step) in steps.iter().enumerate() {
        let id = step
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::Params(format!("step {i}: `command` is required")))?;
        if id == "tools.playMacro" {
            return Err(CmdError::Params(format!("step {i}: a macro can't play a macro")));
        }
        let params = step.get("params").cloned().unwrap_or_else(|| json!({}));
        s.run(id, &params).map_err(|e| CmdError::Failed(format!("step {i} ({id}): {e}")))?;
    }
    Ok(json!({"steps": steps.len()}))
}
````

<!-- file: crates/engine/src/catalog.rs -->
````rust
//! The feature catalog: the reference application's menu and toolbar features (feature names
//! only, never its wording or assets) mapped to our command ids. `parity()` compares it with the
//! registry; the gap is the work list (`cargo xtask parity` → docs/parity-checklist.md).
//!
//! Fill it from black-box observation of {{target}} (docs/target-app-parity.md § Method):
//! one line per feature, `Area|Group|Feature|command.id`. Add features as you discover them;
//! a new line without a command lowers the percentage — that is the point: the number is honest.

use serde_json::{Value, json};

use crate::Registry;

/// The parity percentage may never fall below this. Raise it when you close gaps; never lower it.
pub const PARITY_FLOOR: f64 = 60.0;

/// `Area|Group|Feature|command id`
pub const CATALOG: &str = "\
File|File|New|file.new
File|File|Open|file.open
File|File|Save|file.save
File|File|Save As|file.saveAs
File|Export|Export PDF|file.exportPdf
File|Print|Print|file.print
Edit|History|Undo|edit.undo
Edit|History|Redo|edit.redo
Edit|History|Repeat|edit.repeat
Edit|Clipboard|Cut|edit.cut
Edit|Clipboard|Copy|edit.copy
Edit|Clipboard|Paste|edit.paste
Edit|Find|Find|find.find
Edit|Find|Replace|find.replace
Edit|Selection|Select All|select.all
Home|Font|Bold|format.bold
Home|Font|Italic|format.italic
Home|Styles|Headings|format.heading
Review|Proofing|Word Count|tools.wordCount
View|Macros|Record Macro|tools.recordMacro
View|Macros|Play Macro|tools.playMacro
";

/// Catalog entries: (area, group, feature, id).
pub fn entries() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    CATALOG
        .lines()
        .filter_map(|l| {
            let mut it = l.split('|');
            Some((it.next()?, it.next()?, it.next()?, it.next()?))
        })
        .collect()
}

/// Coverage of one area of the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub name: &'static str,
    pub live: usize,
    pub total: usize,
    /// `Group › Feature (`id`)` for every feature without a command.
    pub missing: Vec<String>,
}

/// Parity summary: per area and overall, with the missing features.
#[derive(Debug, Clone, PartialEq)]
pub struct Parity {
    pub live: usize,
    pub total: usize,
    pub percent: f64,
    pub areas: Vec<Area>,
}

pub fn compute(reg: &Registry) -> Parity {
    let mut areas: Vec<Area> = Vec::new();
    let all = entries();
    for (area, group, feature, id) in &all {
        if !areas.iter().any(|a| a.name == *area) {
            areas.push(Area { name: area, live: 0, total: 0, missing: Vec::new() });
        }
        let Some(a) = areas.iter_mut().find(|a| a.name == *area) else { continue };
        a.total += 1;
        if reg.get(id).is_some() {
            a.live += 1;
        } else {
            a.missing.push(format!("{group} › {feature} (`{id}`)"));
        }
    }
    let live = areas.iter().map(|a| a.live).sum();
    Parity { live, total: all.len(), percent: percent(live, all.len()), areas }
}

/// The summary as JSON (CLI `parity`, control `engine.parity`).
pub fn parity(reg: &Registry) -> Value {
    let p = compute(reg);
    json!({
        "target": "{{target}}",
        "live": p.live,
        "total": p.total,
        "percent": p.percent,
        "areas": p.areas.iter().map(|a| json!({"area": a.name, "live": a.live, "total": a.total, "missing": a.missing})).collect::<Vec<_>>(),
    })
}

fn percent(live: usize, total: usize) -> f64 {
    if total == 0 { 0.0 } else { (live as f64 * 1000.0 / total as f64).round() / 10.0 }
}

/// docs/parity-checklist.md (generated: never edit it by hand).
pub fn markdown(reg: &Registry) -> String {
    let p = compute(reg);
    let mut out = String::from("# Parity checklist\n\n");
    out.push_str("Generated by `cargo xtask parity` from `crates/engine/src/catalog.rs` and the command registry. ");
    out.push_str("Do not edit by hand.\n\n");
    out.push_str(&format!("**{} / {} features of {{target}} have a command ({}%).**\n\n", p.live, p.total, p.percent));
    out.push_str("| Area | Live | Total | % |\n|---|---|---|---|\n");
    for a in &p.areas {
        out.push_str(&format!("| {} | {} | {} | {}% |\n", a.name, a.live, a.total, percent(a.live, a.total)));
    }
    out.push_str("\n## Missing\n\n");
    for a in p.areas.iter().filter(|a| !a.missing.is_empty()) {
        out.push_str(&format!("### {}\n\n", a.name));
        for m in &a.missing {
            out.push_str(&format!("- [ ] {m}\n"));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lines_are_well_formed_and_unique() {
        let e = entries();
        assert_eq!(e.len(), CATALOG.lines().count(), "every line has four fields");
        assert!(e.iter().all(|x| x.3.contains('.')));
        let mut keys: Vec<_> = e.iter().map(|x| (x.0, x.1, x.2)).collect();
        keys.sort();
        let n = keys.len();
        keys.dedup();
        assert_eq!(n, keys.len(), "a feature is listed twice");
    }

    #[test]
    fn parity_floor() {
        let pct = compute(&crate::cmd::registry()).percent;
        // The floor only ever rises: raise PARITY_FLOOR when you close gaps.
        assert!(pct >= PARITY_FLOOR, "parity {pct}% fell below the floor {PARITY_FLOOR}%");
    }
}
````

<!-- file: crates/engine/src/tests.rs -->
````rust
//! Structural tests: properties every command must have. A new command is covered by all of
//! them without writing anything (keep its `example` meaningful).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::sample::sample_document;
use crate::{CmdError, CommandSpec, FileAccess, Registry, Session, cmd};

fn session() -> Session {
    let mut s = Session::new(sample_document());
    s.access = FileAccess::deny_all(); // tests never touch the user's files
    s
}

#[test]
fn ids_are_unique_and_namespaced() {
    let reg = cmd::registry();
    let mut ids: Vec<&str> = reg.all().iter().map(|s| s.id).collect();
    for id in &ids {
        let (area, name) = id.split_once('.').unwrap_or(("", ""));
        assert!(!area.is_empty() && !name.is_empty(), "`{id}`: ids are `area.camelCase`");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'), "`{id}`");
        assert!(name.chars().next().unwrap().is_ascii_lowercase(), "`{id}`");
    }
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(n, ids.len(), "duplicate command id");
}

#[test]
fn every_command_is_documented() {
    for s in cmd::registry().all() {
        assert!(!s.label.is_empty() && !s.location.is_empty(), "{}", s.id);
        assert!(s.params.starts_with('{'), "{}: params describe an object", s.id);
        let ex: Value =
            serde_json::from_str(s.example).unwrap_or_else(|e| panic!("{}: example is not JSON: {e}", s.id));
        assert!(ex.is_object(), "{}: example is an object", s.id);
    }
}

#[test]
fn shortcuts_are_unique() {
    let reg = cmd::registry();
    let mut keys: Vec<String> =
        reg.all().iter().filter(|s| !s.shortcut.is_empty()).map(|s| s.shortcut.to_ascii_lowercase()).collect();
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(n, keys.len(), "two commands share a shortcut");
    assert_eq!(reg.by_shortcut("mod+b").map(|s| s.id), Some("format.bold"));
}

/// The never-crash test: every command, junk parameters, never a panic.
#[test]
fn hostile_params_never_panic() {
    let junk = [
        json!(null),
        json!({}),
        json!([1, 2, 3]),
        json!("text"),
        json!({"text": 5, "value": "x", "path": [], "level": -1, "steps": "no"}),
        json!({"anchor": {"block": 9_999_999, "off": 99_999}, "focus": {"block": -1, "off": 1e308}}),
        json!({"text": "é\u{0}\u{202e}\r\n\r", "occurrence": 1e300, "title": "x".repeat(5000)}),
        json!({"steps": [{"command": "tools.playMacro", "params": {"steps": []}}, {"command": "nope"}]}),
        json!({"path": "../../../../etc/passwd"}),
    ];
    for spec in cmd::registry().all() {
        for j in &junk {
            let mut s = session();
            let _ = s.run(spec.id, j);
            assert!(s.doc.validate().is_ok(), "{} left an invalid document", spec.id);
            assert!(s.doc.check(s.sel.anchor).is_ok() && s.doc.check(s.sel.focus).is_ok(), "{}", spec.id);
        }
    }
}

/// Every example works on the sample, and Undo after it restores the document exactly.
#[test]
fn every_example_runs_and_undo_restores() {
    for spec in cmd::registry().all() {
        if matches!(spec.id, "edit.undo" | "edit.redo") {
            continue;
        }
        let mut s = session();
        let _ = s.run("select.text", &json!({"text": "command"}));
        let before = s.doc.clone();
        let params: Value = serde_json::from_str(spec.example).unwrap();
        match s.run(spec.id, &params) {
            Ok(_) => {}
            Err(CmdError::Disabled(_) | CmdError::Access(_)) => continue,
            Err(e) => panic!("{}: its example fails: {e}", spec.id),
        }
        if spec.mutates && s.doc != before {
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(s.doc, before, "{}: undo didn't restore the document", spec.id);
            s.run("edit.redo", &json!({})).unwrap();
            assert_ne!(s.doc, before, "{}: redo didn't reapply it", spec.id);
        }
    }
}

#[test]
fn a_failed_command_changes_nothing() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "a"})).unwrap();
    let (doc, undo) = (s.doc.clone(), s.undo_labels());
    let err = s.run(
        "tools.playMacro",
        &json!({"steps": [{"command": "text.insert", "params": {"text": "b"}}, {"command": "nope"}]}),
    );
    assert!(err.is_err());
    assert_eq!(s.doc, doc, "the first step was rolled back");
    assert_eq!(s.undo_labels(), undo);
    assert!(s.status.contains("nope"), "the status bar says why: {}", s.status);
}

#[test]
fn a_panicking_command_is_contained() {
    fn boom(_: &mut Session, _: &Value) -> crate::CmdResult {
        let v: Vec<u8> = Vec::new();
        #[allow(clippy::indexing_slicing)]
        let x = v[3]; // a bug
        Ok(json!(x))
    }
    let mut specs = cmd::registry().all().to_vec();
    specs.push(CommandSpec::new("test.boom", "Boom", "Tests", boom));
    let mut s = Session::with_registry(sample_document(), Arc::new(Registry::new(specs)));
    let before = s.doc.clone();
    let err = s.run("test.boom", &json!({})).unwrap_err();
    assert!(err.to_string().contains("internal error"), "{err}");
    assert_eq!(s.doc, before);
    assert!(!s.can_undo(), "no undo step for a failed command");
    assert!(s.run("text.insert", &json!({"text": "still alive"})).is_ok());
}

#[test]
fn typing_is_one_undo_step_and_caret_moves_split_it() {
    let mut s = session();
    s.run("caret.docEnd", &json!({})).unwrap();
    for c in ["a", "b", "c"] {
        s.run("text.insert", &json!({"text": c})).unwrap();
    }
    assert_eq!(s.undo_labels(), vec!["Type Text"]);
    s.run("caret.left", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "d"})).unwrap();
    assert_eq!(s.undo_labels().len(), 2);
}

#[test]
fn a_command_without_effect_leaves_no_undo_step() {
    let mut s = session();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert!(!s.can_undo());
    assert!(!s.dirty);
}

#[test]
fn a_macro_is_one_undo_step_and_repeat_reruns_the_last_command() {
    let mut s = session();
    s.run("tools.recordMacro", &json!({"action": "start"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let steps = s.run("tools.recordMacro", &json!({"action": "stop"})).unwrap();
    let before = s.doc.clone();
    s.run("tools.playMacro", &steps).unwrap();
    assert!(s.doc.plain_text().ends_with("!!"));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc, before);
    s.run("edit.repeat", &json!({})).unwrap();
    assert!(s.doc.plain_text().ends_with("!!"));
}

/// Architecture fitness: only `io.rs` touches the file system.
#[test]
fn command_modules_never_touch_the_file_system() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cmd");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        for bad in ["std::fs", "fs::", "File::open", "File::create"] {
            assert!(!text.contains(bad), "{:?} uses `{bad}`: go through crate::io", e.path());
        }
    }
}

#[test]
fn the_registry_describes_every_command() {
    let reg = cmd::registry();
    let d = reg.describe();
    assert_eq!(d.as_array().map(Vec::len), Some(reg.all().len()));
}
````

<!-- file: crates/engine/src/tests_behavior.rs -->
````rust
//! Behaviour parity: what {{target}} does, observed black-box and written down in
//! docs/behavior-parity.md, pinned here. One test per row of that document; change behaviour,
//! doc and test together. Keys go through the same commands as the keyboard.

use {{app}}_model::{BlockKind, Document};
use serde_json::json;

use crate::Session;

fn session(text: &str) -> Session {
    let mut s = Session::new(Document::from_text(text).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    s
}

fn kinds(s: &Session) -> Vec<BlockKind> {
    s.doc.blocks.iter().map(|b| b.kind).collect()
}

#[test]
fn enter_at_the_end_of_a_heading_starts_a_normal_paragraph() {
    let mut s = session("Title");
    s.run("format.heading", &json!({"level": 1})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1, BlockKind::Normal]);
}

#[test]
fn enter_inside_a_heading_splits_it_into_two_headings() {
    let mut s = session("Big Title");
    s.run("format.heading", &json!({"level": 1})).unwrap();
    s.run("select.text", &json!({"text": " Title"})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1, BlockKind::Heading1]);
}

#[test]
fn backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one() {
    let mut s = session("one\ntwo");
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(), "onetwo");
}

#[test]
fn typing_over_a_selection_replaces_it_and_undo_brings_it_back_selected() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("text.insert", &json!({"text": "there"})).unwrap();
    assert_eq!(s.doc.plain_text(), "hello there");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(), "hello world");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn left_with_a_selection_collapses_to_its_start() {
    let mut s = session("abc");
    s.run("select.all", &json!({})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.sel.focus, s.doc.start());
}
````
