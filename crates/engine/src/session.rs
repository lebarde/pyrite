//! The editing session: document, selection, undo/redo, file, status. One per window/document.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use pyrite_model::{Document, Pos};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::appearance::Appearance;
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

/// What the left side panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeftView {
    #[default]
    Files,
    Search,
    Tags,
}

/// What the right side panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RightView {
    #[default]
    Backlinks,
    Outline,
    Properties,
}

/// Two panes side by side (`vertical`) or one over the other, each showing a tab: the active
/// tab is always one of them (`focus`: 0 the first, 1 the second).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub vertical: bool,
    pub first: u64,
    pub second: u64,
    pub focus: u8,
}

/// The window's layout, as commands see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub left_sidebar: bool,
    pub right_sidebar: bool,
    /// The left panel's view (`workspace.showFiles`, `showSearch`, `showTags`).
    pub left_view: LeftView,
    /// The right panel's view (`workspace.showBacklinks`, `showOutline`, `showProperties`).
    pub right_view: RightView,
    /// Two panes (`workspace.splitVertical`, `workspace.splitHorizontal`), by tab id.
    pub split: Option<Split>,
    /// Full screen (`workspace.toggleFullscreen`, F11): the window fills the screen; in Focus
    /// Mode only the note shows.
    pub fullscreen: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace {
            left_sidebar: true,
            right_sidebar: true,
            left_view: LeftView::Files,
            right_view: RightView::Backlinks,
            split: None,
            fullscreen: false,
        }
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
    /// The root folder of the active vault.
    pub vault_root: Option<PathBuf>,
    /// The vault link and backlink graph.
    pub graph: LinkGraph,
    pub dirty: bool,
    /// The last message for the status bar (errors included).
    pub status: String,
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
    /// The active tab's graph view, while it shows one (`graph.openGlobal`, `graph.openLocal`).
    pub graph_view: Option<crate::cmd::graph::GraphView>,
    /// The active tab's canvas, while it shows one (`canvas.*`).
    pub canvas: Option<crate::canvas::CanvasView>,
    /// The graph filters used last: a graph opened in another tab starts with them.
    pub graph_filters: crate::graph_view::GraphQuery,
    /// The channel agents reach this session on, and their last requests
    /// (`tools.agentControl`).
    pub agents: crate::agents::AgentLog,
    /// What the search pane looks for (`workspace.showSearch {"query"}`; the pane runs
    /// `search.global` with it).
    pub search_query: String,
    /// The vault's options: files and links, templates (`files.*`, `templates.*`).
    pub options: crate::options::Options,
    /// The list of recent vaults (`vaults.json` in the user's cache folder), when this session
    /// keeps it: `vault.open` records each vault there. `None` (the default): no list.
    pub recent_vaults: Option<PathBuf>,
    /// Where this session keeps the notes' snapshots (`recovery/` in the user's cache folder,
    /// [`crate::recovery`]), when it does. `None` (the default): none.
    pub snapshots: Option<PathBuf>,
    /// Bumped by every successful `file.*` and `vault.*` command: a file explorer reloads the
    /// vault's tree when it changes.
    pub files_version: u64,
    /// What Pyrite last saw of the files it read and wrote: changes made by other programs are
    /// noticed, never overwritten ([`crate::disk`]).
    pub disk: crate::disk::Disk,
    /// The other open notes (`workspace.*Tab` commands); the active one is this session's.
    pub(crate) tabs: crate::tabs::Tabs,
    /// Whether this session saves the vault's open tabs and reopens them with the vault
    /// ([`Session::remember_workspace`]).
    pub keep_tabs: bool,
    /// The tabs last saved, and in which vault (saved again only when they change).
    pub(crate) saved_tabs: Option<(PathBuf, crate::tabs::saved::SavedTabs)>,
    pub(crate) history: Vec<Arc<Snapshot>>,
    pub(crate) redo: Vec<Arc<Snapshot>>,
    pub(crate) typing_open: bool,
    /// Set by a command that loaded a document (open, new): it is no edit, and starts a fresh
    /// undo history.
    pub(crate) loaded: bool,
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
            vault_root: None,
            graph: LinkGraph::new(),
            dirty: false,
            status: String::new(),
            author: "Pyrite User".into(),
            access: FileAccess::Unrestricted,
            appearance: Appearance::default(),
            options: crate::options::Options::default(),
            recent_vaults: None,
            snapshots: None,
            files_version: 0,
            disk: crate::disk::Disk::default(),
            clipboard: String::new(),
            workspace: Workspace::default(),
            graph_view: None,
            graph_filters: crate::graph_view::GraphQuery::default(),
            canvas: None,
            search_query: String::new(),
            agents: crate::agents::AgentLog::default(),
            tabs: crate::tabs::Tabs::default(),
            keep_tabs: false,
            saved_tabs: None,
            history: Vec::new(),
            redo: Vec::new(),
            typing_open: false,
            loaded: false,
            last_command: None,
            recording: None,
            depth: 0,
            registry,
        }
    }

    /// Keep the user's list of recent vaults (the app and the CLI do; see [`crate::recent`]).
    pub fn remember_vaults(&mut self) {
        self.recent_vaults = crate::io::cache_dir().map(|d| d.join(crate::recent::FILE));
    }

    /// Keep snapshots of the notes as they are saved (File recovery; the app and the CLI do).
    pub fn keep_snapshots(&mut self) {
        self.snapshots = crate::io::cache_dir().map(|d| d.join(crate::recovery::DIR));
    }

    /// Save the vault's open tabs as they change, and reopen them when the vault opens (the
    /// desktop app does; scripts and agents start from an empty tab).
    pub fn remember_workspace(&mut self) {
        self.keep_tabs = true;
    }

    /// Save the open tabs now, with each note's caret (the window closes). Only in the
    /// sessions that keep their tabs.
    pub fn save_workspace(&mut self) {
        if self.keep_tabs {
            crate::tabs::saved::save(self);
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
        let joins_typing = spec.joins_typing && self.typing_open;
        // A command that loads a document starts a fresh history: no step to undo it.
        let checkpoint = spec.mutates && spec.history && !spec.loads && self.depth == 0 && !joins_typing;
        // A command may make another tab active (open in a new tab, close a tab): that tab's
        // note, undo history and dirty flag are its own, not this command's result.
        let tab = self.tabs.active_id();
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
        if result.is_ok() && spec.touches_files {
            self.files_version = self.files_version.wrapping_add(1);
        }
        match &result {
            Ok(_) => {
                if spec.mutates {
                    self.doc.ensure_nonempty();
                    // Kinds follow the text: a command that typed `# ` made a heading.
                    self.doc.reclassify();
                    // A note with a file takes its title from the file's name: renaming it is
                    // no edit of its text.
                    let titled = self.path.is_none();
                    let changed = rollback.as_ref().is_none_or(|r| !same_document(&r.doc, &self.doc, titled));
                    if self.tabs.active_id() != tab {
                        self.loaded = false;
                    } else if std::mem::take(&mut self.loaded) {
                        // A new document: not an edit of the old one.
                        self.history.clear();
                        self.redo.clear();
                        self.typing_open = false;
                    } else if changed {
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
                self.typing_open = if spec.joins_typing {
                    true
                } else if spec.mutates || spec.moves_caret {
                    false
                } else {
                    self.typing_open
                };
                let recordable = spec.recordable && (spec.mutates || spec.moves_caret);
                if self.depth == 0
                    && recordable
                    && let Some(steps) = self.recording.as_mut()
                {
                    steps.push((id.to_string(), params.clone()));
                }
                self.clamp_selection();
                if self.depth == 0 {
                    self.follow_split();
                }
                if self.depth == 0 && self.keep_tabs {
                    crate::tabs::saved::persist(self);
                }
            }
            Err(e) => {
                self.loaded = false;
                if self.tabs.active_id() != tab {
                    // Never put this note back into another tab (commands switch tabs last,
                    // after everything that can fail; this is the safety net).
                } else if let Some(r) = rollback {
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

    /// Keep the panes right after a command: the active tab takes the place of the focused
    /// pane's (opening a tab from the tab bar shows it there); a pane whose tab closed goes.
    pub(crate) fn follow_split(&mut self) {
        let Some(mut sp) = self.workspace.split else { return };
        let active = self.tab_id();
        if active == sp.first {
            sp.focus = 0;
        } else if active == sp.second {
            sp.focus = 1;
        } else if sp.focus == 0 {
            sp.first = active;
        } else {
            sp.second = active;
        }
        let ids: Vec<u64> = self.tabs().iter().map(|t| t.id).collect();
        let ok = sp.first != sp.second && ids.contains(&sp.first) && ids.contains(&sp.second);
        self.workspace.split = ok.then_some(sp);
    }

    /// Full screen in Focus Mode: only the note shows.
    pub fn focus_mode(&self) -> bool {
        self.workspace.fullscreen && self.options.fullscreen_mode == crate::options::FullscreenMode::Focus
    }

    /// Focus Mode with deleting turned off: what is written stays (typing over a selection
    /// adds after it instead of replacing it).
    pub fn keeps_text(&self) -> bool {
        self.focus_mode() && !self.options.focus_allow_delete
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

/// Same content without comparing text: every block is the same shared allocation. The
/// title counts only when `titled` (a document without a file).
fn same_document(a: &Document, b: &Document, titled: bool) -> bool {
    (!titled || a.title == b.title)
        && a.frontmatter == b.frontmatter
        && a.blocks.len() == b.blocks.len()
        && a.blocks.iter().zip(&b.blocks).all(|(x, y)| Arc::ptr_eq(x, y))
}
