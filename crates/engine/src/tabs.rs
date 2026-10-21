//! Tabs: several notes open at once, one of them active. The active tab lives in the
//! session's own fields (`doc`, `sel`, `path`, `dirty`, undo and redo), so every command works
//! on it unchanged; the other tabs are parked here, whole, and swapped in when they become
//! active.
//!
//! A parked tab with a file is never dirty: a tab is saved before it is parked (like Obsidian,
//! which saves as you type). Only a new note without a file can wait, unsaved, in a tab.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_model::Document;
use serde::Serialize;

use crate::cmd::graph::GraphView;
use crate::session::Snapshot;
use crate::{Selection, Session};

/// Most tabs open at once.
pub const MAX_TABS: usize = 100;
/// Closed tabs remembered for `workspace.reopenClosedTab`.
pub const MAX_CLOSED: usize = 20;

/// A tab that is not the active one: everything the session holds for its note.
pub(crate) struct Parked {
    id: u64,
    doc: Document,
    sel: Selection,
    path: Option<PathBuf>,
    dirty: bool,
    history: Vec<Arc<Snapshot>>,
    redo: Vec<Arc<Snapshot>>,
    typing_open: bool,
    graph_view: Option<GraphView>,
    canvas: Option<crate::canvas::CanvasView>,
}

/// The tabs around the active one: `others[..active]`, then the session's own note, then
/// `others[active..]`.
#[derive(Default)]
pub struct Tabs {
    others: Vec<Parked>,
    active: usize,
    /// The active tab's id (ids never change while a tab is open: a window keys its scroll
    /// position on them).
    active_id: u64,
    next_id: u64,
    /// The files of closed tabs, most recent last.
    closed: Vec<PathBuf>,
}

/// One tab, as `workspace.tabs` and the tab bar show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    pub id: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub active: bool,
    /// No note: a new tab, empty until something is opened in it.
    pub empty: bool,
    /// The tab shows the graph view: `"global"` or `"local"` (around its note).
    pub graph: Option<&'static str>,
    /// The tab shows a canvas (its file is `path`).
    pub canvas: bool,
    /// Where its caret and selection are.
    pub sel: Selection,
}

/// A note that is no note: a new tab (no file, never edited, nothing in it, no graph).
fn is_blank(doc: &Document, path: Option<&PathBuf>, dirty: bool) -> bool {
    path.is_none() && !dirty && doc.blocks.len() <= 1 && doc.blocks.iter().all(|b| b.text.is_empty())
}

fn graph_kind(g: Option<&GraphView>) -> Option<&'static str> {
    g.map(|g| if g.local { "local" } else { "global" })
}

fn title_of(doc: &Document, path: Option<&PathBuf>, blank: bool, graph: Option<&GraphView>) -> String {
    if graph.is_some_and(|g| !g.local) {
        return "Graph view".into();
    }
    if blank {
        return "New tab".into();
    }
    let name = match path.and_then(|p| p.file_stem()).and_then(|s| s.to_str()) {
        Some(stem) => stem.to_string(),
        None if doc.title.is_empty() => "Untitled".into(),
        None => doc.title.clone(),
    };
    if graph.is_some() { format!("Local graph · {name}") } else { name }
}

/// Where `p` is after `from` moved to `to` (the same file, or a file inside the moved folder).
pub(crate) fn moved_path(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = p.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) })
}

impl Tabs {
    pub(crate) fn active_id(&self) -> u64 {
        self.active_id
    }
}

impl Session {
    /// Every tab, in order.
    pub fn tabs(&self) -> Vec<TabInfo> {
        let live = {
            let graph = self.graph_view.as_ref();
            let canvas = self.canvas.as_ref().map(|c| &c.path);
            let path = canvas.or(self.path.as_ref());
            let blank = is_blank(&self.doc, path, self.dirty);
            TabInfo {
                id: self.tabs.active_id,
                title: title_of(&self.doc, path, blank, graph),
                path: path.cloned(),
                dirty: self.dirty,
                active: true,
                empty: blank && graph.is_none(),
                graph: graph_kind(graph),
                canvas: canvas.is_some(),
                sel: self.sel,
            }
        };
        let info = |p: &Parked| {
            let graph = p.graph_view.as_ref();
            let canvas = p.canvas.as_ref().map(|c| &c.path);
            let path = canvas.or(p.path.as_ref());
            let blank = is_blank(&p.doc, path, p.dirty);
            TabInfo {
                id: p.id,
                title: title_of(&p.doc, path, blank, graph),
                path: path.cloned(),
                dirty: p.dirty,
                active: false,
                empty: blank && graph.is_none(),
                graph: graph_kind(graph),
                canvas: canvas.is_some(),
                sel: p.sel,
            }
        };
        let at = self.tabs.active.min(self.tabs.others.len());
        let (before, after) = self.tabs.others.split_at(at);
        before.iter().map(info).chain(std::iter::once(live)).chain(after.iter().map(info)).collect()
    }

    /// How many tabs are open (at least one).
    pub fn tab_count(&self) -> usize {
        self.tabs.others.len().saturating_add(1)
    }

    /// The active tab's place in [`Session::tabs`].
    pub fn active_tab(&self) -> usize {
        self.tabs.active.min(self.tabs.others.len())
    }

    /// The active tab's id.
    pub fn tab_id(&self) -> u64 {
        self.tabs.active_id
    }

    /// The active tab shows no note and no graph (a new tab): a window shows what to do
    /// instead.
    pub fn tab_is_empty(&self) -> bool {
        self.graph_view.is_none() && self.canvas.is_none() && is_blank(&self.doc, self.path.as_ref(), self.dirty)
    }

    /// Whether a tab was closed that `workspace.reopenClosedTab` can bring back.
    pub fn has_closed_tab(&self) -> bool {
        !self.tabs.closed.is_empty()
    }

    /// The place of the tab showing `path`, if one does.
    pub(crate) fn tab_with(&self, path: &Path) -> Option<usize> {
        self.tabs().iter().position(|t| t.path.as_deref() == Some(path))
    }

    fn fresh_id(&mut self) -> u64 {
        self.tabs.next_id = self.tabs.next_id.wrapping_add(1);
        self.tabs.next_id
    }

    /// Take the active note out of the session, leaving an empty one.
    fn park(&mut self) -> Parked {
        Parked {
            id: self.tabs.active_id,
            doc: std::mem::take(&mut self.doc),
            sel: std::mem::take(&mut self.sel),
            path: self.path.take(),
            dirty: std::mem::take(&mut self.dirty),
            history: std::mem::take(&mut self.history),
            redo: std::mem::take(&mut self.redo),
            typing_open: std::mem::take(&mut self.typing_open),
            graph_view: self.graph_view.take(),
            canvas: self.canvas.take(),
        }
    }

    fn unpark(&mut self, p: Parked) {
        self.tabs.active_id = p.id;
        self.doc = p.doc;
        self.sel = p.sel;
        self.path = p.path;
        self.dirty = p.dirty;
        self.history = p.history;
        self.redo = p.redo;
        self.typing_open = p.typing_open;
        self.graph_view = p.graph_view;
        self.canvas = p.canvas;
        self.doc.ensure_nonempty();
        self.clamp_selection();
    }

    /// Make tab `to` the active one. The caller saved the active note first.
    pub(crate) fn switch_tab(&mut self, to: usize) -> bool {
        let at = self.active_tab();
        if to == at || to > self.tabs.others.len() {
            return to == at;
        }
        let live = self.park();
        self.tabs.others.insert(at, live);
        // `others` is now every tab: `to` is in it.
        let next = self.tabs.others.remove(to);
        self.tabs.active = to;
        self.unpark(next);
        true
    }

    /// Open a new, empty tab after the active one and make it active. The caller saved the
    /// active note first.
    pub(crate) fn push_tab(&mut self) -> bool {
        if self.tab_count() >= MAX_TABS {
            return false;
        }
        let at = self.active_tab();
        let live = self.park();
        self.tabs.others.insert(at, live);
        self.tabs.active = at.saturating_add(1);
        let id = self.fresh_id();
        self.unpark(Parked {
            id,
            doc: Document::new(),
            sel: Selection::default(),
            path: None,
            dirty: false,
            history: Vec::new(),
            redo: Vec::new(),
            typing_open: false,
            graph_view: None,
            canvas: None,
        });
        true
    }

    /// Close the active tab: the one on its right becomes active, else the one on its left;
    /// the last tab becomes a new, empty one. The caller saved or gave up the note first.
    pub(crate) fn drop_active_tab(&mut self) {
        let closed = self.park();
        self.remember_closed(closed.path);
        let at = self.active_tab();
        let next = if at < self.tabs.others.len() {
            Some(self.tabs.others.remove(at))
        } else if at > 0 {
            self.tabs.active = at - 1;
            self.tabs.others.pop()
        } else {
            None
        };
        match next {
            Some(p) => self.unpark(p),
            None => {
                self.tabs.active = 0;
                self.tabs.active_id = self.fresh_id();
                self.doc.ensure_nonempty();
            }
        }
    }

    /// Close the parked tab at `index` (in [`Session::tabs`]); `false` if it is the active one
    /// or there is none.
    pub(crate) fn drop_parked_tab(&mut self, index: usize) -> bool {
        let at = self.active_tab();
        let slot = match index.cmp(&at) {
            std::cmp::Ordering::Less => index,
            std::cmp::Ordering::Equal => return false,
            std::cmp::Ordering::Greater => index - 1,
        };
        if slot >= self.tabs.others.len() {
            return false;
        }
        let p = self.tabs.others.remove(slot);
        self.remember_closed(p.path);
        if index < at {
            self.tabs.active = at - 1;
        }
        true
    }

    /// Parked tabs that hold unsaved notes without a file (closing them loses those notes).
    pub(crate) fn unsaved_parked(&self) -> usize {
        self.tabs.others.iter().filter(|p| p.dirty && p.path.is_none()).count()
    }

    /// Close every parked tab.
    pub(crate) fn drop_parked_tabs(&mut self) {
        for p in std::mem::take(&mut self.tabs.others) {
            self.remember_closed(p.path);
        }
        self.tabs.active = 0;
    }

    fn remember_closed(&mut self, path: Option<PathBuf>) {
        if let Some(p) = path {
            self.tabs.closed.retain(|c| *c != p);
            self.tabs.closed.push(p);
            if self.tabs.closed.len() > MAX_CLOSED {
                self.tabs.closed.remove(0);
            }
        }
    }

    pub(crate) fn pop_closed(&mut self) -> Option<PathBuf> {
        self.tabs.closed.pop()
    }

    /// A file or folder moved: the parked tabs showing it (or a note inside it) follow.
    pub(crate) fn tabs_moved(&mut self, from: &Path, to: &Path) {
        for p in &mut self.tabs.others {
            if let Some(new) = p.path.as_deref().and_then(|cur| moved_path(cur, from, to)) {
                p.path = Some(new);
            }
            if let Some(c) = p.canvas.as_mut()
                && let Some(new) = moved_path(&c.path, from, to)
            {
                c.path = new;
            }
        }
        if let Some(c) = self.canvas.as_mut()
            && let Some(new) = moved_path(&c.path, from, to)
        {
            c.path = new;
        }
        for c in &mut self.tabs.closed {
            if let Some(new) = moved_path(c, from, to) {
                *c = new;
            }
        }
    }

    /// What a tab other than the active one shows: its note and selection, or what it is
    /// instead of a note (`"graph"`, `"canvas"`, `"empty"`); the second pane of a split paints it.
    pub fn parked_view(&self, id: u64) -> Option<(&Document, Selection, Option<&'static str>)> {
        let p = self.tabs.others.iter().find(|p| p.id == id)?;
        let other = if p.graph_view.is_some() {
            Some("graph")
        } else if p.canvas.is_some() {
            Some("canvas")
        } else if is_blank(&p.doc, p.path.as_ref(), p.dirty) {
            Some("empty")
        } else {
            None
        };
        Some((&p.doc, p.sel, other))
    }

    /// A tab's place in [`Session::tabs`], by id.
    pub fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs().iter().position(|t| t.id == id)
    }

    /// A parked tab's note was rewritten on disk (its links updated): it shows the new text.
    /// Parked notes with a file are never dirty, so nothing is lost.
    pub(crate) fn reload_parked(&mut self, path: &Path, doc: Document) {
        if let Some(p) = self.tabs.others.iter_mut().find(|p| p.path.as_deref() == Some(path) && !p.dirty) {
            p.doc = doc;
            p.doc.ensure_nonempty();
        }
    }

    /// The files of the parked tabs that show a note.
    pub(crate) fn parked_files(&self) -> Vec<PathBuf> {
        self.tabs.others.iter().filter(|p| p.canvas.is_none() && !p.dirty).filter_map(|p| p.path.clone()).collect()
    }

    /// A file or folder was deleted: the parked tabs showing it (or a note inside it) close.
    pub(crate) fn tabs_removed(&mut self, gone: &Path) {
        let mut i = 0;
        while i < self.tabs.others.len() {
            let hit = self
                .tabs
                .others
                .get(i)
                .and_then(|p| p.canvas.as_ref().map(|c| c.path.as_path()).or(p.path.as_deref()))
                .is_some_and(|p| p.starts_with(gone));
            if hit {
                self.tabs.others.remove(i);
                if i < self.tabs.active {
                    self.tabs.active -= 1;
                }
            } else {
                i += 1;
            }
        }
        self.tabs.closed.retain(|c| !c.starts_with(gone));
    }
}

/// The open tabs of a vault, saved in `<vault>/.pyrite/workspace.json` by the sessions that
/// keep it ([`Session::remember_workspace`]: the desktop app) and reopened by `vault.open`
/// (the "Reopen tabs" setting) or `workspace.restoreTabs`.
pub mod saved {
    use std::path::Path;

    use serde::{Deserialize, Serialize};
    use serde_json::{Value, json};

    use super::MAX_TABS;
    use crate::appearance::SETTINGS_DIR;
    use crate::{CmdError, Selection, Session, io};

    const FILE: &str = "workspace.json";
    const MAX_BYTES: usize = 256 * 1024;

    /// One saved tab: a note (vault path), a graph (`"global"`, or `"local"` around its note).
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct SavedTab {
        #[serde(skip_serializing_if = "Option::is_none")]
        pub path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub graph: Option<String>,
        /// The note's caret and selection when the window closed.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub caret: Option<Selection>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct SavedTabs {
        pub tabs: Vec<SavedTab>,
        pub active: usize,
    }

    /// The session's tabs as they would be saved: notes of the vault and graphs (new tabs and
    /// notes outside the vault are left out), with their carets when `carets`.
    pub fn current(s: &Session, carets: bool) -> SavedTabs {
        let mut out = SavedTabs::default();
        let active = s.active_tab();
        for (i, t) in s.tabs().iter().enumerate() {
            let path = t.path.as_deref().and_then(|p| crate::vault::note_path(s, p)).map(|n| n.as_str().to_string());
            let graph = t.graph.map(str::to_string);
            if path.is_none() && graph.as_deref() != Some("global") {
                continue;
            }
            if i == active {
                out.active = out.tabs.len();
            }
            let caret = (carets && path.is_some() && t.sel != Selection::default()).then_some(t.sel);
            out.tabs.push(SavedTab { path, graph, caret });
        }
        out
    }

    fn file(root: &Path) -> std::path::PathBuf {
        root.join(SETTINGS_DIR).join(FILE)
    }

    /// Save the tabs if they changed since the last save (after every command, in the sessions
    /// that keep them; a caret that moved alone waits for [`save`]). Best effort: a vault that
    /// can't be written still works.
    pub fn persist(s: &mut Session) {
        let Some(root) = s.vault_root.clone() else { return };
        let key = (root.clone(), current(s, false));
        if s.saved_tabs.as_ref() == Some(&key) {
            return;
        }
        write(s, &root, key);
    }

    /// Save the tabs with their carets now (the window closes).
    pub fn save(s: &mut Session) {
        let Some(root) = s.vault_root.clone() else { return };
        let key = (root.clone(), current(s, false));
        write(s, &root, key);
    }

    fn write(s: &mut Session, root: &Path, key: (std::path::PathBuf, SavedTabs)) {
        let text = serde_json::to_string_pretty(&current(s, true)).unwrap_or_default();
        if io::write_text(&s.access, &file(root), &text).is_ok() {
            s.saved_tabs = Some(key);
        }
    }

    /// The vault's saved tabs (none when there is no file or it can't be read).
    pub fn read(s: &Session) -> Result<SavedTabs, CmdError> {
        let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
        let f = file(&root);
        if !io::exists(&s.access, &f) {
            return Ok(SavedTabs::default());
        }
        let text = io::read_text(&s.access, &f, MAX_BYTES)?;
        let mut saved: SavedTabs =
            serde_json::from_str(&text).map_err(|e| CmdError::Failed(format!("{}: {e}", f.display())))?;
        saved.tabs.truncate(MAX_TABS);
        Ok(saved)
    }

    /// Open the saved tabs after the active one (the first in the active tab when it is empty),
    /// then make the saved active tab active. Notes that are gone are skipped.
    pub fn restore(s: &mut Session, saved: &SavedTabs) -> Value {
        let mut opened = 0usize;
        let mut skipped = Vec::new();
        let mut active_at = None;
        for (i, t) in saved.tabs.iter().enumerate() {
            let fresh = s.tab_is_empty() && !s.dirty;
            let new_tab = !fresh;
            let ok = match (&t.path, t.graph.as_deref()) {
                (Some(path), graph) => {
                    let ok = s.run("file.open", &json!({"path": path, "newTab": new_tab})).is_ok();
                    if ok && let Some(c) = t.caret {
                        // The note may have changed since: the caret stays inside it.
                        s.sel = Selection { anchor: s.doc.clamp(c.anchor), focus: s.doc.clamp(c.focus) };
                    }
                    ok && (graph != Some("local") || s.run("graph.openLocal", &json!({})).is_ok())
                }
                (None, Some("global")) => s.run("graph.openGlobal", &json!({"newTab": new_tab})).is_ok(),
                _ => false,
            };
            if ok {
                opened = opened.saturating_add(1);
                if i == saved.active {
                    active_at = Some(s.active_tab());
                }
            } else {
                skipped.push(t.path.clone().unwrap_or_default());
            }
        }
        if let Some(i) = active_at {
            let _ = s.run("workspace.goToTab", &json!({"index": i}));
        }
        json!({"opened": opened, "skipped": skipped})
    }
}
