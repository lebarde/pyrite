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
}

/// A note that is no note: a new tab (no file, never edited, nothing in it).
fn is_blank(doc: &Document, path: Option<&PathBuf>, dirty: bool) -> bool {
    path.is_none() && !dirty && doc.blocks.len() <= 1 && doc.blocks.iter().all(|b| b.text.is_empty())
}

fn title_of(doc: &Document, path: Option<&PathBuf>, blank: bool) -> String {
    if blank {
        return "New tab".into();
    }
    if let Some(stem) = path.and_then(|p| p.file_stem()).and_then(|s| s.to_str()) {
        return stem.to_string();
    }
    if doc.title.is_empty() { "Untitled".into() } else { doc.title.clone() }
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
            let blank = is_blank(&self.doc, self.path.as_ref(), self.dirty);
            TabInfo {
                id: self.tabs.active_id,
                title: title_of(&self.doc, self.path.as_ref(), blank),
                path: self.path.clone(),
                dirty: self.dirty,
                active: true,
                empty: blank,
            }
        };
        let info = |p: &Parked| {
            let blank = is_blank(&p.doc, p.path.as_ref(), p.dirty);
            TabInfo {
                id: p.id,
                title: title_of(&p.doc, p.path.as_ref(), blank),
                path: p.path.clone(),
                dirty: p.dirty,
                active: false,
                empty: blank,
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

    /// The active tab shows no note (a new tab): a window shows what to do instead.
    pub fn tab_is_empty(&self) -> bool {
        is_blank(&self.doc, self.path.as_ref(), self.dirty)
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
        }
        for c in &mut self.tabs.closed {
            if let Some(new) = moved_path(c, from, to) {
                *c = new;
            }
        }
    }

    /// A parked tab's note was rewritten on disk (its links updated): it shows the new text.
    /// Parked notes with a file are never dirty, so nothing is lost.
    pub(crate) fn reload_parked(&mut self, path: &Path, doc: Document) {
        if let Some(p) = self.tabs.others.iter_mut().find(|p| p.path.as_deref() == Some(path) && !p.dirty) {
            p.doc = doc;
            p.doc.ensure_nonempty();
        }
    }

    /// A file or folder was deleted: the parked tabs showing it (or a note inside it) close.
    pub(crate) fn tabs_removed(&mut self, gone: &Path) {
        let mut i = 0;
        while i < self.tabs.others.len() {
            let hit = self.tabs.others.get(i).and_then(|p| p.path.as_deref()).is_some_and(|p| p.starts_with(gone));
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
