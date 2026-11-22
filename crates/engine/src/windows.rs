//! Windows of their own (Obsidian's "Open in new window", "Move current tab to new window"):
//! besides the main window, each window holds panes of tabs, as the main one does. The
//! window of the active tab has its panes in `Tabs::layout`, where every pane command works
//! on them; the others' are kept aside, by window, and change places when a tab of theirs
//! becomes active (`Session::switch_tab`). A window whose last tab closes goes; closing a
//! window brings its tabs back to the main one (nothing is lost).

use crate::Session;
use crate::panes::Layout;

/// The main window's id.
pub const MAIN: u64 = 0;
/// Most windows besides the main one.
pub const MAX_WINDOWS: usize = 16;
/// A window's panes are numbered from its id times this (never those of another window).
const PANE_IDS: u64 = 1_000_000;

impl Session {
    /// Every window with its panes, the main one first, then by id.
    pub fn window_layouts(&self) -> Vec<(u64, &Layout)> {
        let mut all: Vec<(u64, &Layout)> = self.tabs.windows.iter().map(|(w, l)| (*w, l)).collect();
        all.push((self.tabs.window, &self.tabs.layout));
        all.sort_by_key(|(w, _)| *w);
        all
    }

    /// The windows besides the main one.
    pub fn other_windows(&self) -> Vec<u64> {
        self.window_layouts().into_iter().map(|(w, _)| w).filter(|w| *w != MAIN).collect()
    }

    /// The panes of window `window`.
    pub fn window_panes(&self, window: u64) -> Option<&Layout> {
        if window == self.tabs.window {
            return Some(&self.tabs.layout);
        }
        self.tabs.windows.iter().find(|(w, _)| *w == window).map(|(_, l)| l)
    }

    /// The window holding the active tab.
    pub fn active_window(&self) -> u64 {
        self.tabs.window
    }

    /// The window holding tab `id`.
    pub fn window_of(&self, id: u64) -> Option<u64> {
        self.window_layouts().into_iter().find(|(_, l)| l.pane_of(id).is_some()).map(|(w, _)| w)
    }

    /// Make the window holding tab `id` the current one: its panes come into `Tabs::layout`,
    /// the current one's go aside.
    pub(crate) fn enter_window_of(&mut self, id: u64) {
        let Some(at) = self.tabs.windows.iter().position(|(_, l)| l.pane_of(id).is_some()) else { return };
        let (window, layout) = self.tabs.windows.remove(at);
        let left = std::mem::replace(&mut self.tabs.layout, layout);
        self.tabs.windows.push((self.tabs.window, left));
        self.tabs.window = window;
    }

    /// The current window lost its last tab: it goes, the main window becomes current. The tab
    /// its focused pane shows, to make active.
    pub(crate) fn leave_empty_window(&mut self) -> Option<u64> {
        let at = self.tabs.windows.iter().position(|(w, _)| *w == MAIN)?;
        let (_, main) = self.tabs.windows.remove(at);
        self.tabs.layout = main;
        self.tabs.window = MAIN;
        self.tabs.layout.focused().map(|p| p.shown)
    }

    /// Take tab `id` out of whichever window holds it; a window other than the current one
    /// left with no tab goes.
    pub(crate) fn remove_from_windows(&mut self, id: u64) {
        if self.tabs.layout.pane_of(id).is_some() {
            self.tabs.layout.remove(id);
            return;
        }
        for (_, layout) in &mut self.tabs.windows {
            if layout.pane_of(id).is_some() {
                layout.remove(id);
            }
        }
        self.tabs.windows.retain(|(w, l)| *w == MAIN || !l.order().is_empty());
    }

    /// Every window's tabs back in the main window, which becomes current (before what works
    /// on all the tabs at once: merging the panes, closing them, a saved layout).
    pub(crate) fn gather_windows(&mut self) {
        if self.tabs.windows.iter().all(|(w, _)| *w == MAIN) && self.tabs.window == MAIN {
            return;
        }
        let mut moved: Vec<u64> = Vec::new();
        let current = std::mem::take(&mut self.tabs.layout);
        for (w, l) in std::mem::take(&mut self.tabs.windows).into_iter().chain([(self.tabs.window, current)]) {
            if w == MAIN {
                self.tabs.layout = l;
            } else {
                moved.extend(l.order());
            }
        }
        self.tabs.window = MAIN;
        for id in moved {
            self.tabs.layout.open(id);
        }
        self.tabs.layout.show(self.tab.id);
    }

    /// The active tab moves to a new window of its own (a window left with no tab gets a new,
    /// empty one). The new window's id.
    pub(crate) fn move_active_to_new_window(&mut self) -> Option<u64> {
        if self.tabs.windows.len() > MAX_WINDOWS {
            return None;
        }
        let id = self.tab.id;
        if self.tabs.layout.remove(id).is_none() {
            if self.tabs.window == MAIN {
                // The main window keeps a tab: a new, empty one.
                let fresh = self.fresh_tab_id();
                self.tabs.layout = Layout::new(fresh);
                self.park_new_tab(fresh);
            } else {
                // The window held this tab alone: it is the window already.
                self.tabs.layout = Layout::numbered_from(id, self.tabs.window.saturating_mul(PANE_IDS));
                return Some(self.tabs.window);
            }
        }
        self.tabs.next_window = self.tabs.next_window.saturating_add(1);
        let window = self.tabs.next_window;
        let layout = Layout::numbered_from(id, window.saturating_mul(PANE_IDS));
        let left = std::mem::replace(&mut self.tabs.layout, layout);
        self.tabs.windows.push((self.tabs.window, left));
        self.tabs.window = window;
        Some(window)
    }

    /// Window `window`'s tabs go back to the main window, after its focused pane's tabs; the
    /// window goes. The active tab stays active.
    pub(crate) fn close_window(&mut self, window: u64) -> bool {
        if window == MAIN || self.window_panes(window).is_none() {
            return false;
        }
        let ids: Vec<u64> = self.window_panes(window).map(Layout::order).unwrap_or_default();
        if self.tabs.window == window {
            if let Some(at) = self.tabs.windows.iter().position(|(w, _)| *w == MAIN) {
                let (_, main) = self.tabs.windows.remove(at);
                self.tabs.layout = main;
                self.tabs.window = MAIN;
            }
        } else {
            self.tabs.windows.retain(|(w, _)| *w != window);
            let main = if self.tabs.window == MAIN {
                Some(&mut self.tabs.layout)
            } else {
                self.tabs.windows.iter_mut().find(|(w, _)| *w == MAIN).map(|(_, l)| l)
            };
            if let Some(main) = main {
                // `open` adds to the focused pane and shows the tab: the pane keeps showing
                // what it showed.
                let shown = main.focused().map(|p| p.shown);
                ids.iter().for_each(|id| main.open(*id));
                if let Some(t) = shown {
                    main.show(t);
                }
            }
            return true;
        }
        for id in ids {
            self.tabs.layout.open(id);
        }
        self.tabs.layout.show(self.tab.id);
        true
    }
}
