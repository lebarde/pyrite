//! Tabs: several notes open at once, one of them active. A tab is one value, [`Tab`]: its note,
//! selection, file, undo and redo, or the graph or canvas it shows. The active one is the
//! session's `tab`; the others wait here, whole, and change places with it when they become
//! active (one move, nothing copied). A new kind of tab is one new field of [`Tab`].
//!
//! A parked tab with a file is never dirty: a tab is saved before it is parked (like Obsidian,
//! which saves as you type). Only a new note without a file can wait, unsaved, in a tab.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_model::{Document, Pos};
use serde::Serialize;

use crate::cmd::graph::GraphView;
use crate::session::Snapshot;
use crate::{Selection, Session};

/// Most tabs open at once.
pub const MAX_TABS: usize = 100;
/// Closed tabs remembered for `workspace.reopenClosedTab`.
pub const MAX_CLOSED: usize = 20;

/// One tab: everything it shows and keeps.
#[derive(Clone, Debug, Default)]
pub struct Tab {
    /// Never changes while the tab is open (a window keys its scroll position on it).
    pub id: u64,
    /// Pinned: it isn't closed by accident, and what opens from it opens in a new tab.
    pub pinned: bool,
    /// The note. An empty one in a tab that shows something else.
    pub doc: Document,
    /// The caret and the selection.
    pub sel: Selection,
    /// The other cursors ([`crate::cursors`]).
    pub others: Vec<Selection>,
    /// Where the caret was left between a pair auto-pairing just opened: Backspace there
    /// takes both characters.
    pub paired: Option<Pos>,
    /// The file the note was opened from or last saved to.
    pub path: Option<PathBuf>,
    /// The note has changes its file doesn't.
    pub dirty: bool,
    pub(crate) history: Vec<Arc<Snapshot>>,
    pub(crate) redo: Vec<Arc<Snapshot>>,
    pub(crate) typing_open: bool,
    /// The properties on top of the note show their heading only (`props.toggleFold`).
    pub props_folded: bool,
    /// The caret is where an edit of the note left it, not moved since ([`Session::caret_after_edit`]).
    pub(crate) after_edit: bool,
    /// Where it has been ([`crate::cmd::nav`]).
    pub(crate) visits: crate::cmd::nav::Visits,
    /// The graph view it shows instead of its note (`graph.openGlobal`, `graph.openLocal`).
    pub graph_view: Option<GraphView>,
    /// The canvas it shows (`canvas.*`).
    pub canvas: Option<crate::canvas::CanvasView>,
    /// The base it shows (`bases.*`).
    pub base: Option<crate::bases::BaseView>,
    /// The picture, PDF, sound or video it shows (`media.*`).
    pub media: Option<crate::media::MediaView>,
    /// The terminal it shows (`terminal.*`).
    pub terminal: Option<crate::terminal::TerminalTab>,
    /// How it shows its note, kept while it isn't the active tab (the active one's is
    /// `appearance.mode`); `None` for a tab never shown: it takes the new tabs' view.
    pub(crate) mode: Option<pyrite_render::Mode>,
}

impl Tab {
    fn with_id(id: u64) -> Tab {
        Tab { id, ..Tab::default() }
    }

    /// The file a canvas, a base or a media file it shows is read from.
    fn view_file(&self) -> Option<&PathBuf> {
        self.canvas
            .as_ref()
            .map(|c| &c.path)
            .or(self.base.as_ref().map(|b| &b.path))
            .or(self.media.as_ref().map(|m| &m.path))
    }

    /// How a tab bar shows it.
    fn info(&self, active: bool) -> TabInfo {
        let graph = self.graph_view.as_ref();
        let canvas = self.canvas.as_ref().map(|c| &c.path);
        let path = self.view_file().or(self.path.as_ref());
        let blank = is_blank(&self.doc, path, self.dirty) && self.terminal.is_none();
        let title = match &self.terminal {
            Some(t) => t.title(),
            None => title_of(&self.doc, path, blank, graph),
        };
        TabInfo {
            id: self.id,
            title,
            path: path.cloned(),
            dirty: self.dirty,
            active,
            pinned: self.pinned,
            empty: blank && graph.is_none(),
            graph: graph_kind(graph),
            canvas: canvas.is_some(),
            base: self.base.is_some(),
            media: self.media.as_ref().map(|m| m.kind),
            terminal: self.terminal.is_some(),
            running: self.terminal.as_ref().is_some_and(crate::terminal::TerminalTab::running),
            sel: self.sel,
        }
    }
}

/// The tabs other than the active one, and the panes that order them ([`crate::panes`]): the
/// tab bar of each pane lists its tabs; [`Session::tabs`] lists them pane after pane.
#[derive(Default)]
pub struct Tabs {
    others: Vec<Tab>,
    /// The panes of the window holding the active tab ([`Tabs::window`]).
    pub(crate) layout: crate::panes::Layout,
    /// The other windows' panes, by window ([`crate::windows`]).
    pub(crate) windows: Vec<(u64, crate::panes::Layout)>,
    /// The window [`Tabs::layout`] is (0: the main one).
    pub(crate) window: u64,
    pub(crate) next_window: u64,
    next_id: u64,
    /// The files of closed tabs, most recent last.
    closed: Vec<PathBuf>,
}

/// One tab, as `workspace.tabs` and the tab bar show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    /// Its id, while the session lives.
    pub id: u64,
    /// What the tab bar shows.
    pub title: String,
    /// Its file.
    pub path: Option<PathBuf>,
    /// It has changes not saved.
    pub dirty: bool,
    /// It is the one shown.
    pub active: bool,
    /// It is pinned.
    pub pinned: bool,
    /// No note: a new tab, empty until something is opened in it.
    pub empty: bool,
    /// The tab shows the graph view: `"global"` or `"local"` (around its note).
    pub graph: Option<&'static str>,
    /// The tab shows a canvas (its file is `path`).
    pub canvas: bool,
    /// The tab shows a base (its file is `path`).
    pub base: bool,
    /// The tab shows a picture, a PDF, a sound or a video (its file is `path`).
    pub media: Option<crate::media::MediaKind>,
    /// The tab shows a terminal.
    pub terminal: bool,
    /// Its terminal's program still runs: closing the tab ends it (`workspace.closeTab` wants
    /// `discard`).
    pub running: bool,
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
    use pyrite_i18n::{fill, tr};
    if graph.is_some_and(|g| !g.local) {
        return tr("Graph view").into();
    }
    if blank {
        return tr("New tab").into();
    }
    let name = match path.and_then(|p| p.file_stem()).and_then(|s| s.to_str()) {
        Some(stem) => stem.to_string(),
        None if doc.title.is_empty() => tr("Untitled").into(),
        None => doc.title.clone(),
    };
    if graph.is_some() { fill(tr("Local graph · {note}"), &[("note", &name)]) } else { name }
}

/// Where `p` is after `from` moved to `to` (the same file, or a file inside the moved folder).
pub(crate) fn moved_path(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = p.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) })
}

impl Session {
    /// Every tab, pane after pane, each pane's in its tab bar's order.
    pub fn tabs(&self) -> Vec<TabInfo> {
        self.tab_order()
            .into_iter()
            .filter_map(|id| {
                if id == self.tab.id {
                    Some(self.tab.info(true))
                } else {
                    self.tabs.others.iter().find(|t| t.id == id).map(|t| t.info(false))
                }
            })
            .collect()
    }

    /// The tab ids in [`Session::tabs`]' order (a tab the panes lost, which never happens, at
    /// the end rather than nowhere).
    fn tab_order(&self) -> Vec<u64> {
        let mut order: Vec<u64> = self.window_layouts().into_iter().flat_map(|(_, l)| l.order()).collect();
        for id in std::iter::once(self.tab.id).chain(self.tabs.others.iter().map(|t| t.id)) {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        order
    }

    /// The panes: their tree, each pane's tabs (ids), the focused pane.
    pub fn panes(&self) -> &crate::panes::Layout {
        &self.tabs.layout
    }

    /// Set the shares of a split of the panes ([`crate::panes::Layout::resize`]).
    pub fn resize_split(&mut self, path: &[usize], weights: &[f64]) -> bool {
        self.tabs.layout.resize(path, weights)
    }

    /// How many tabs are open (at least one).
    pub fn tab_count(&self) -> usize {
        self.tabs.others.len().saturating_add(1)
    }

    /// The active tab's place in [`Session::tabs`].
    pub fn active_tab(&self) -> usize {
        self.tab_order().iter().position(|id| *id == self.tab.id).unwrap_or(0)
    }

    /// The active tab's id.
    pub fn tab_id(&self) -> u64 {
        self.tab.id
    }

    /// The active tab shows no note and no graph (a new tab): a window shows what to do
    /// instead.
    pub fn tab_is_empty(&self) -> bool {
        self.tab.graph_view.is_none()
            && self.tab.canvas.is_none()
            && self.tab.base.is_none()
            && self.tab.media.is_none()
            && self.tab.terminal.is_none()
            && is_blank(&self.tab.doc, self.tab.path.as_ref(), self.tab.dirty)
    }

    /// What opens from the active tab opens in a new one: it is pinned, or it shows a terminal
    /// (whose program would end).
    pub fn opens_beside(&self) -> bool {
        self.tab.pinned || self.tab.terminal.is_some()
    }

    /// Whether a tab was closed that `workspace.reopenClosedTab` can bring back.
    pub fn has_closed_tab(&self) -> bool {
        !self.tabs.closed.is_empty()
    }

    /// The place of the tab showing `path`, if one does.
    pub(crate) fn tab_with(&self, path: &Path) -> Option<usize> {
        self.tabs().iter().position(|t| t.path.as_deref() == Some(path))
    }

    /// A new tab's id ([`crate::windows`]).
    pub(crate) fn fresh_tab_id(&mut self) -> u64 {
        self.fresh_id()
    }

    /// A new, empty tab `id`, parked (a window left with no tab gets one).
    pub(crate) fn park_new_tab(&mut self, id: u64) {
        self.tabs.others.push(Tab::with_id(id));
    }

    fn fresh_id(&mut self) -> u64 {
        self.tabs.next_id = self.tabs.next_id.wrapping_add(1);
        self.tabs.next_id
    }

    /// Take the active tab out of the session, leaving an empty one in its place.
    fn park(&mut self) -> Tab {
        let mut parked = std::mem::take(&mut self.tab);
        parked.mode = Some(self.appearance.mode);
        parked
    }

    fn unpark(&mut self, t: Tab) {
        self.appearance.mode = t.mode.unwrap_or_else(|| self.new_tab_mode());
        self.tab = t;
        self.tab.doc.ensure_nonempty();
        self.clamp_selection();
    }

    /// How a new tab shows its note (Settings › Editor › Default view for new tabs): in Reading
    /// view, or in the editing view the window has (Live Preview when it shows Reading view).
    pub fn new_tab_mode(&self) -> pyrite_render::Mode {
        use pyrite_render::Mode;
        match (self.options.new_tab_mode, self.appearance.mode) {
            (crate::options::NewTabMode::Reading, _) => Mode::Reading,
            (_, Mode::Reading) => Mode::LivePreview,
            (_, editing) => editing,
        }
    }

    /// Take the parked tab `id` out of the others.
    fn take_parked(&mut self, id: u64) -> Option<Tab> {
        let i = self.tabs.others.iter().position(|t| t.id == id)?;
        Some(self.tabs.others.remove(i))
    }

    /// Make tab `to` (its place in [`Session::tabs`]) the active one, and its pane the focused
    /// one. The caller saved the active note first.
    pub(crate) fn switch_tab(&mut self, to: usize) -> bool {
        let Some(id) = self.tab_order().get(to).copied() else { return false };
        if id == self.tab.id {
            return true;
        }
        let Some(next) = self.take_parked(id) else { return false };
        let live = self.park();
        self.tabs.others.push(live);
        self.enter_window_of(id);
        self.tabs.layout.show(id);
        self.unpark(next);
        true
    }

    /// Open a new, empty tab after the active one, in its pane, and make it active. The caller
    /// saved the active note first.
    pub(crate) fn push_tab(&mut self) -> bool {
        if self.tab_count() >= MAX_TABS {
            return false;
        }
        let live = self.park();
        self.tabs.others.push(live);
        let id = self.fresh_id();
        self.tabs.layout.open(id);
        self.unpark(Tab::with_id(id));
        true
    }

    /// Split the focused pane: a new pane beside it (`vertical`) or under it, with a new, empty
    /// tab, active. The caller saved the active note first; `false` at the most tabs or panes.
    pub(crate) fn split_pane(&mut self, vertical: bool) -> bool {
        if self.tab_count() >= MAX_TABS || self.tabs.layout.pane_count() >= crate::panes::MAX_PANES {
            return false;
        }
        let id = self.fresh_id();
        if !self.tabs.layout.split(vertical, id) {
            return false;
        }
        let live = self.park();
        self.tabs.others.push(live);
        self.unpark(Tab::with_id(id));
        true
    }

    /// The active tab goes to place `at` (default: the end) of pane `to`, with the focus.
    pub(crate) fn move_active_tab(&mut self, to: u64, at: Option<usize>) -> bool {
        self.tabs.layout.move_tab(self.tab.id, to, at)
    }

    /// The active tab goes into a new pane on `side` of pane `to`, with the focus.
    pub(crate) fn split_off_active_tab(&mut self, to: u64, side: crate::panes::Side) -> bool {
        self.tabs.layout.split_off(self.tab.id, to, side)
    }

    /// Pin or unpin the tab at `index` (in [`Session::tabs`]).
    pub(crate) fn toggle_pin(&mut self, index: usize) {
        let Some(id) = self.tab_order().get(index).copied() else { return };
        if id == self.tab.id {
            self.tab.pinned = !self.tab.pinned;
        } else if let Some(t) = self.tabs.others.iter_mut().find(|t| t.id == id) {
            t.pinned = !t.pinned;
        }
    }

    /// Whether the focused pane stacks its tabs now it was changed.
    pub(crate) fn toggle_stacked(&mut self) -> bool {
        self.tabs.layout.toggle_stacked()
    }

    /// One pane again, with every tab; the active tab stays.
    pub(crate) fn merge_panes(&mut self) {
        self.gather_windows();
        self.tabs.layout.merge();
    }

    /// Close the active tab: the one on its right in its pane becomes active, else the one on
    /// its left; a pane left with no tab closes and the pane before it gets the focus; the last
    /// tab becomes a new, empty one. The caller saved or gave up the note first.
    pub(crate) fn drop_active_tab(&mut self) {
        let closed = self.park();
        let mut next = self.tabs.layout.remove(closed.id);
        self.remember_closed(closed.path);
        // The last tab of another window: the window goes, the main one takes the focus.
        if next.is_none() && self.tabs.window != crate::windows::MAIN {
            next = self.leave_empty_window();
        }
        match next.and_then(|id| self.take_parked(id)) {
            Some(t) => self.unpark(t),
            None => {
                let id = self.fresh_id();
                self.tabs.layout.open(id);
                self.unpark(Tab::with_id(id));
            }
        }
    }

    /// Close the parked tab at `index` (in [`Session::tabs`]); `false` if it is the active one
    /// or there is none.
    pub(crate) fn drop_parked_tab(&mut self, index: usize) -> bool {
        let Some(id) = self.tab_order().get(index).copied().filter(|id| *id != self.tab.id) else { return false };
        let Some(p) = self.take_parked(id) else { return false };
        self.remove_from_windows(id);
        self.remember_closed(p.path);
        true
    }

    /// Parked tabs that hold unsaved notes without a file (closing them loses those notes).
    pub(crate) fn unsaved_parked(&self) -> usize {
        self.tabs.others.iter().filter(|p| p.dirty && p.path.is_none()).count()
    }

    /// Close every parked tab but the pinned ones: with none, one pane again with the active
    /// tab.
    pub(crate) fn drop_parked_tabs(&mut self) {
        self.gather_windows();
        let (kept, closed): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs.others).into_iter().partition(|p| p.pinned);
        self.tabs.others = kept;
        for p in closed {
            self.remember_closed(p.path);
        }
        let mut stay: Vec<u64> = self.tabs.others.iter().map(|p| p.id).collect();
        stay.push(self.tab.id);
        self.tabs.layout.retain(|t| stay.contains(&t));
    }

    /// Put the panes a vault saved in place, with the tabs that opened (`ids`, by place in the
    /// saved list); open tabs it doesn't name join the focused pane. The active tab stays.
    pub(crate) fn set_saved_panes(&mut self, saved: &crate::panes::SavedPanes, ids: &[Option<u64>]) {
        self.gather_windows();
        let Some(mut layout) = crate::panes::Layout::from_saved(saved, ids) else { return };
        let open: Vec<u64> = std::iter::once(self.tab.id).chain(self.tabs.others.iter().map(|t| t.id)).collect();
        let named = layout.order();
        if named.iter().any(|t| !open.contains(t)) {
            return;
        }
        for t in open.into_iter().filter(|t| !named.contains(t)) {
            layout.open(t);
        }
        layout.show(self.tab.id);
        self.tabs.layout = layout;
    }

    /// Close every tab, active included, and forget the closed ones: one pane with one new,
    /// empty tab (another vault opens). The caller saved or gave up the notes first.
    pub(crate) fn close_all_tabs(&mut self) {
        self.tabs.others.clear();
        let id = self.fresh_id();
        self.tabs.windows.clear();
        self.tabs.window = crate::windows::MAIN;
        self.tabs.layout = crate::panes::Layout::default();
        self.tabs.layout.open(id);
        self.tabs.closed.clear();
        self.unpark(Tab::with_id(id));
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
        self.tab.visits.moved(from, to);
        for p in &mut self.tabs.others {
            p.visits.moved(from, to);
            if let Some(new) = p.path.as_deref().and_then(|cur| moved_path(cur, from, to)) {
                p.path = Some(new);
            }
            if let Some(c) = p.canvas.as_mut()
                && let Some(new) = moved_path(&c.path, from, to)
            {
                c.path = new;
            }
            if let Some(b) = p.base.as_mut()
                && let Some(new) = moved_path(&b.path, from, to)
            {
                b.path = new;
            }
            if let Some(m) = p.media.as_mut()
                && let Some(new) = moved_path(&m.path, from, to)
            {
                m.path = new;
            }
        }
        if let Some(c) = self.tab.canvas.as_mut()
            && let Some(new) = moved_path(&c.path, from, to)
        {
            c.path = new;
        }
        if let Some(b) = self.tab.base.as_mut()
            && let Some(new) = moved_path(&b.path, from, to)
        {
            b.path = new;
        }
        if let Some(m) = self.tab.media.as_mut()
            && let Some(new) = moved_path(&m.path, from, to)
        {
            m.path = new;
        }
        for c in &mut self.tabs.closed {
            if let Some(new) = moved_path(c, from, to) {
                *c = new;
            }
        }
    }

    /// Whether tab `id`'s properties are folded (`props.toggleFold`).
    pub fn props_folded(&self, id: u64) -> bool {
        if self.tab.id == id {
            self.tab.props_folded
        } else {
            self.tabs.others.iter().any(|p| p.id == id && p.props_folded)
        }
    }

    /// The terminal of a tab other than the active one, if it shows one.
    pub(crate) fn parked_terminal(&self, id: u64) -> Option<&crate::terminal::TerminalTab> {
        self.tabs.others.iter().find(|p| p.id == id)?.terminal.as_ref()
    }

    /// The file of a tab other than the active one.
    pub fn parked_path(&self, id: u64) -> Option<&std::path::Path> {
        self.tabs.others.iter().find(|p| p.id == id)?.path.as_deref()
    }

    /// What a tab other than the active one shows: its note and selection, or what it is
    /// instead of a note (`"graph"`, `"canvas"`, `"base"`, `"media"`, `"terminal"`, `"empty"`); the second pane of a split paints it.
    pub fn parked_view(&self, id: u64) -> Option<(&Document, Selection, Option<&'static str>)> {
        let p = self.tabs.others.iter().find(|p| p.id == id)?;
        let other = if p.graph_view.is_some() {
            Some("graph")
        } else if p.canvas.is_some() {
            Some("canvas")
        } else if p.base.is_some() {
            Some("base")
        } else if p.media.is_some() {
            Some("media")
        } else if p.terminal.is_some() {
            Some("terminal")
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
        self.tabs
            .others
            .iter()
            .filter(|p| p.canvas.is_none() && p.base.is_none() && p.media.is_none() && p.terminal.is_none() && !p.dirty)
            .filter_map(|p| p.path.clone())
            .collect()
    }

    /// A file or folder was deleted: the parked tabs showing it (or a note inside it) close.
    pub(crate) fn tabs_removed(&mut self, gone: &Path) {
        let hit = |p: &Tab| p.view_file().or(p.path.as_ref()).is_some_and(|p| p.starts_with(gone));
        let ids: Vec<u64> = self.tabs.others.iter().filter(|p| hit(p)).map(|p| p.id).collect();
        for id in ids {
            self.take_parked(id);
            self.remove_from_windows(id);
        }
        // The active tab's pane keeps the focus (it may only have lost other tabs).
        self.tabs.layout.show(self.tab.id);
        self.tabs.closed.retain(|c| !c.starts_with(gone));
    }
}

/// The open tabs of a vault, saved in `<vault>/.pyrite/workspace.json` by the sessions that
/// keep it ([`Session::remember_workspace`]: the desktop app) and reopened by `vault.open`
/// (the "Reopen tabs" setting) or `workspace.restoreTabs`.
pub mod saved {

    use serde::{Deserialize, Serialize};
    use serde_json::{Value, json};

    use super::MAX_TABS;
    use crate::{CmdError, Selection, Session, io};

    const FILE: &str = "workspace.json";
    const MAX_BYTES: usize = 256 * 1024;

    /// One saved tab: a note (vault path), a graph (`"global"`, or `"local"` around its note).
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct SavedTab {
        /// Its file, from the vault's folder when it is inside.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub path: Option<String>,
        /// The graph it shows, instead of a file.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub graph: Option<String>,
        /// The note's caret and selection when the window closed.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub caret: Option<Selection>,
        /// See [`Tab`](super::Tab).
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        pub pinned: bool,
    }

    /// The tabs, in order.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct SavedTabs {
        /// From left to right.
        pub tabs: Vec<SavedTab>,
        /// The active one's place.
        pub active: usize,
        /// The panes, holding the tabs by their place in `tabs` (none: one pane, as a file
        /// from before panes were kept).
        #[serde(skip_serializing_if = "Option::is_none")]
        pub panes: Option<crate::panes::SavedPanes>,
    }

    /// The session's tabs as they would be saved: notes of the vault and graphs (new tabs and
    /// notes outside the vault are left out), their panes, with their carets and the panes'
    /// sizes when `detail` (these two alone don't make a save).
    pub fn current(s: &Session, detail: bool) -> SavedTabs {
        let mut out = SavedTabs::default();
        let active = s.active_tab();
        let mut places = Vec::new();
        for (i, t) in s.tabs().iter().enumerate() {
            let path = t.path.as_deref().and_then(|p| crate::vault::note_path(s, p)).map(|n| n.as_str().to_string());
            let graph = t.graph.map(str::to_string);
            if path.is_none() && graph.as_deref() != Some("global") {
                continue;
            }
            if i == active {
                out.active = out.tabs.len();
            }
            let caret = (detail && path.is_some() && t.sel != Selection::default()).then_some(t.sel);
            places.push(t.id);
            out.tabs.push(SavedTab { path, graph, caret, pinned: t.pinned });
        }
        let mut layout = s.window_panes(crate::windows::MAIN).cloned().unwrap_or_default();
        if !detail {
            layout.forget_sizes();
        }
        out.panes = layout.saved(&|t| places.iter().position(|p| *p == t));
        // The saved tabs whose notes couldn't be opened yet stay saved, after the others.
        out.tabs.extend(s.unopened_tabs.iter().cloned());
        out.tabs.truncate(MAX_TABS);
        out
    }

    /// Whether a saved tab that didn't open may open later: its note is there but couldn't be
    /// read (Android's storage before the access to all files), or the system won't say.
    /// A note that is gone is let go.
    fn still_there(s: &Session, t: &SavedTab) -> bool {
        let (Some(root), Some(path)) = (s.vault_root.as_ref(), t.path.as_deref()) else { return false };
        !matches!(io::is_there(&s.access, &root.join(path)), Ok(false))
    }

    /// The vault's saved tabs' file, in its settings folder (a temporary vault has none).
    fn file(s: &Session) -> Option<std::path::PathBuf> {
        s.settings_dir().map(|d| d.join(FILE))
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
        write(s, key);
    }

    /// Save the tabs with their carets now (the window closes).
    pub fn save(s: &mut Session) {
        let Some(root) = s.vault_root.clone() else { return };
        let key = (root.clone(), current(s, false));
        write(s, key);
    }

    fn write(s: &mut Session, key: (std::path::PathBuf, SavedTabs)) {
        let Some(f) = file(s) else { return };
        // Only a file this session read, or made: one it couldn't read (Android's storage before
        // the access to all files), or that came since it looked (a sync), holds tabs it never
        // saw, which an empty window would replace.
        let ours = match s.tabs_file {
            TabsFile::Seen => true,
            TabsFile::Absent => matches!(io::is_there(&s.access, &f), Ok(false)),
            TabsFile::Unread => false,
        };
        if !ours {
            crate::log::debug(&format!("{} left as it is: this session hasn't read it", f.display()));
            return;
        }
        if io::write_json::<SavedTabs>(&s.access, &f, MAX_BYTES, &current(s, true)).is_ok() {
            s.saved_tabs = Some(key);
            s.tabs_file = TabsFile::Seen;
        }
    }

    /// What the session knows of the vault's saved tabs' file, which says whether it may write
    /// it.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TabsFile {
        /// Not read: it may hold tabs this session never saw.
        #[default]
        Unread,
        /// There was none when the vault opened.
        Absent,
        /// Read, or written by this session.
        Seen,
    }

    /// The vault's saved tabs (none when there is no file), and what the session now knows of
    /// the file.
    pub fn read(s: &mut Session) -> Result<SavedTabs, CmdError> {
        if s.vault_root.is_none() {
            return Err(CmdError::Disabled("no vault is open".into()));
        }
        let Some(f) = file(s) else { return Ok(SavedTabs::default()) };
        let read = io::is_there(&s.access, &f)
            .and_then(|there| if there { io::read_text(&s.access, &f, MAX_BYTES).map(Some) } else { Ok(None) });
        // A file read that isn't tabs is seen all the same: writing sets it aside first.
        let text = match read {
            Ok(Some(text)) => {
                s.tabs_file = TabsFile::Seen;
                text
            }
            Ok(None) => {
                s.tabs_file = TabsFile::Absent;
                return Ok(SavedTabs::default());
            }
            Err(e) => {
                s.tabs_file = TabsFile::Unread;
                return Err(e);
            }
        };
        let mut saved: SavedTabs =
            serde_json::from_str(&text).map_err(|e| CmdError::Failed(format!("{}: {e}", f.display())))?;
        saved.tabs.truncate(MAX_TABS);
        Ok(saved)
    }

    /// Open the saved tabs after the active one (the first in the active tab when it is empty),
    /// then make the saved active tab active. Notes that are gone are skipped.
    pub fn restore(s: &mut Session, saved: &SavedTabs) -> Value {
        s.unopened_tabs.clear();
        // A note that won't open says so in the report, not in the status bar.
        let (status, error) = (s.status.clone(), s.status_error.clone());
        let mut opened = 0usize;
        let mut skipped = Vec::new();
        let mut active_id = None;
        let mut ids = vec![None; saved.tabs.len()];
        for (i, t) in saved.tabs.iter().enumerate() {
            let fresh = s.tab_is_empty() && !s.tab.dirty;
            let new_tab = !fresh;
            let ok = match (&t.path, t.graph.as_deref()) {
                (Some(path), graph) => {
                    let ok = s.run("file.open", &json!({"path": path, "newTab": new_tab})).is_ok();
                    if ok && let Some(c) = t.caret {
                        // The note may have changed since: the caret stays inside it.
                        s.tab.sel = Selection { anchor: s.tab.doc.clamp(c.anchor), focus: s.tab.doc.clamp(c.focus) };
                    }
                    ok && (graph != Some("local") || s.run("graph.openLocal", &json!({})).is_ok())
                }
                (None, Some("global")) => s.run("graph.openGlobal", &json!({"newTab": new_tab})).is_ok(),
                _ => false,
            };
            if ok {
                opened = opened.saturating_add(1);
                s.tab.pinned = t.pinned;
                if let Some(slot) = ids.get_mut(i) {
                    *slot = Some(s.tab_id());
                }
                if i == saved.active {
                    active_id = Some(s.tab_id());
                }
            } else {
                skipped.push(t.path.clone().unwrap_or_default());
                if still_there(s, t) {
                    s.unopened_tabs.push(t.clone());
                }
            }
        }
        (s.status, s.status_error) = (status, error);
        if let Some(panes) = &saved.panes {
            s.set_saved_panes(panes, &ids);
        }
        if let Some(i) = active_id.and_then(|id| s.tab_index(id)) {
            let _ = s.run("workspace.goToTab", &json!({"index": i}));
        }
        json!({"opened": opened, "skipped": skipped})
    }
}
