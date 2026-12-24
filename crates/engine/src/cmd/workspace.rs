//! What is around the note: tabs, panes, side panels, Focus Mode, the palette's list, the help.
//! They are commands too, kept in the session rather than in the window, so that an agent can tell
//! what the person sees, and tests can check it without a window.
//!
//! A tab is left through one door, `leave`, which saves its note first: a tab that waits never has
//! changes its file lacks, so nothing is lost if Pyrite stops, and a file changed meanwhile by
//! another program can be read again. What only the system can do (minimize, full screen) is left as
//! a request, which the window takes at its next frame ([`crate::window::Request`]).

use crate::shows::Shows;
use serde_json::{Value, json};

use crate::panes::Side;
use crate::params::{NoParams, Toggle};
use crate::{Binding, CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct Query {
        /// Fuzzy text over labels and ids.
        query: Option<String>,
    }
}

params! {
    pub struct Search {
        /// What the search pane looks for (default: the selected text, else what it had).
        query: Option<String>,
    }
}

params! {
    pub struct CloseTab {
        /// The tab, from 0 (default: the active tab).
        index: Option<usize>,
        /// Drop unsaved new notes, and end the programs of terminals.
        discard: Option<bool>,
    }
}

params! {
    pub struct GoToTab {
        /// The tab, from 0.
        index: Option<usize>,
        /// The last tab instead.
        last: Option<bool>,
    }
}

params! {
    pub struct PinTab {
        /// The tab's place in `workspace.tabs` (default: the active tab).
        index: Option<usize>,
    }
}

crate::choice! {
    pub enum PaneSide {
        /// a new pane on its left
        Left = "left",
        /// a new pane on its right
        Right = "right",
        /// a new pane above it
        Up = "up",
        /// a new pane under it
        Down = "down",
    }
}

params! {
    pub struct MoveTab {
        /// The tab's place in `workspace.tabs` (default: the active tab).
        index: Option<usize>,
        /// The pane's id.
        pane: u64,
        /// Its place among that pane's tabs (default: the end).
        at: Option<usize>,
        /// Beside the pane rather than in it.
        side: Option<PaneSide>,
    }
}

/// The tabs' keys, as in Obsidian: Mod+1 to Mod+8 go to a tab, Mod+9 to the last.
const TAB_KEYS: &[Binding] = &[
    Binding::new("Mod+1", r#"{"index": 0}"#),
    Binding::new("Mod+2", r#"{"index": 1}"#),
    Binding::new("Mod+3", r#"{"index": 2}"#),
    Binding::new("Mod+4", r#"{"index": 3}"#),
    Binding::new("Mod+5", r#"{"index": 4}"#),
    Binding::new("Mod+6", r#"{"index": 5}"#),
    Binding::new("Mod+7", r#"{"index": 6}"#),
    Binding::new("Mod+8", r#"{"index": 7}"#),
    Binding::new("Mod+9", r#"{"last": true}"#),
];

/// Escape leaves Focus Mode (and only does that there).
const LEAVE_FOCUS_KEYS: &[Binding] = &[Binding::only("Escape", r#"{"value": false}"#, in_focus_mode)];

fn in_focus_mode(s: &Session) -> Option<&'static str> {
    if s.focus_mode() { None } else { Some("Focus Mode is off") }
}

#[allow(clippy::too_many_lines, reason = "a list: one entry per command")]
pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.commandPalette", "Open Command Palette", "View › Command Palette", command_palette)
            .shows(Shows::Palette)
            .key("Mod+P")
            .also_keys(&["Mod+Shift+P"])
            .example(r#"{"query": ""}"#)
            .keeps_document(),
        CommandSpec::new("workspace.hints", "Shortcut Hints", "Agents", hints)
            .note("the shortcuts useful where the user is (the status bar shows them), and that place")
            .example("{}")
            .keeps_document(),
        CommandSpec::new("workspace.toggleLeftSidebar", "Toggle Left Sidebar", "View › Sidebars", toggle_left)
            .keeps_document(),
        CommandSpec::new("workspace.toggleRightSidebar", "Toggle Right Sidebar", "View › Sidebars", toggle_right)
            .keeps_document(),
        CommandSpec::new("workspace.openHelp", "Open Help", "View › Help", open_help)
            .shows(Shows::Help)
            .keeps_document(),
        CommandSpec::new("window.minimize", "Minimize Window", "View › Window", |s, _: NoParams| {
            window(s, crate::window::Request::Minimize)
        })
        .keeps_document(),
        CommandSpec::new("window.toggleMaximize", "Maximize or Restore Window", "View › Window", |s, _: NoParams| {
            window(s, crate::window::Request::ToggleMaximize)
        })
        .keeps_document(),
        CommandSpec::new("window.close", "Close Window", "View › Window", |s, _: NoParams| {
            window(s, crate::window::Request::Close)
        })
        .note("the open note is saved first")
        .keeps_document(),
        CommandSpec::new("window.toggleAlwaysOnTop", "Keep the Window on Top", "View › Window", toggle_on_top)
            .note("above the other programs' windows, even without the focus")
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new("workspace.toggleFullscreen", "Toggle Full Screen", "View › Full Screen", toggle_fullscreen)
            .key("F11")
            .note("the whole window; leaving it leaves Focus Mode too")
            .example(r#"{"value": false}"#)
            .keeps_document(),
        CommandSpec::new("workspace.toggleFocusMode", "Toggle Focus Mode", "View › Full Screen", toggle_focus_mode)
            .key("Mod+F11")
            .also_keys(&["Shift+F11", "Mod+Shift+F11"])
            .bindings(LEAVE_FOCUS_KEYS)
            .note("full screen with only the note, as Settings › Full screen says; leaving it leaves full screen")
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new(
            "focus.setDimParagraphs",
            "Focus Mode: Dim Other Paragraphs",
            "Settings › Full screen",
            set_focus_dim,
        )
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new(
            "focus.setAllowDelete",
            "Focus Mode: Allow Deleting",
            "Settings › Full screen",
            set_focus_allow_delete,
        )
        .note("off: Backspace, Delete, Cut and Undo do nothing; typing over a selection adds after it")
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new(
            "focus.setTypewriter",
            "Focus Mode: Keep the Line Centred",
            "Settings › Full screen",
            set_focus_typewriter,
        )
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new("workspace.showFiles", "Show File Explorer", "View › Sidebars", show_files).keeps_document(),
        CommandSpec::new("workspace.showSearch", "Search in All Files", "View › Sidebars", show_search)
            .shows(Shows::SearchField)
            .key("Mod+Shift+F")
            .example(r#"{"query": "tag:#project"}"#)
            .keeps_document(),
        CommandSpec::new("workspace.showTags", "Show Tags", "View › Sidebars", show_tags).keeps_document(),
        CommandSpec::new("workspace.showBacklinks", "Show Backlinks", "View › Sidebars", show_backlinks)
            .keeps_document(),
        CommandSpec::new("workspace.showOutline", "Show Outline", "View › Sidebars", show_outline).keeps_document(),
        CommandSpec::new("workspace.showProperties", "Show File Properties", "View › Sidebars", show_properties)
            .keeps_document(),
        CommandSpec::new("workspace.showLocalGraph", "Show Local Graph", "View › Sidebars", show_local_graph)
            .keeps_document(),
        CommandSpec::new("editor.contextMenu", "Open the Context Menu", "Edit", |_: &mut Session, _: NoParams| {
            Ok(json!({}))
        })
        .note("the menu a right click opens, at the caret, for the keyboard")
        .shows(Shows::CaretMenu)
        .when(shows_a_note)
        .keeps_document(),
        CommandSpec::new("workspace.showFootnotes", "Show Footnotes", "View › Sidebars", show_footnotes)
            .note("the open note's footnotes in the right panel, numbered as Reading view numbers them; a click goes to one")
            .keeps_document(),
        CommandSpec::new("workspace.showChat", "Show Chat", "View › Sidebars", show_chat)
            .note("the chat with the assistant, in the right panel")
            .shows(Shows::ChatField)
            .when(super::chat::available)
            .keeps_document(),
        CommandSpec::new("workspace.splitVertical", "Split Vertically", "View › Panes", split_vertical)
            .note("a new pane beside the focused one, with a new tab; at most 16 panes")
            .keeps_document(),
        CommandSpec::new("workspace.splitHorizontal", "Split Horizontally", "View › Panes", split_horizontal)
            .note("a new pane under the focused one, with a new tab; at most 16 panes")
            .keeps_document(),
        CommandSpec::new("workspace.focusEditor", "Focus on Editor", "View › Panes", nothing)
            .shows(Shows::Editor)
            .note("the open note takes the keyboard from a panel's field or a list; on a phone, its keyboard shows")
            .keeps_document(),
        CommandSpec::new("workspace.toggleKeyboard", "Toggle Keyboard", "View › Panes", nothing)
            .shows(Shows::Keyboard)
            .note("on a phone: the system's keyboard shows over the note, or hides")
            .keeps_document(),
        CommandSpec::new("workspace.changeKeyboard", "Change Keyboard", "View › Panes", nothing)
            .shows(Shows::KeyboardChooser)
            .note(
                "on Android: the system's list of keyboards, to pick the one that types (one made for terminals, \
                 with Ctrl, Esc and the arrows, in a terminal); an app can't change it alone",
            )
            .keeps_document(),
        CommandSpec::new("workspace.focusOtherPane", "Focus Next Pane", "View › Panes", focus_other_pane)
            .key("Mod+Alt+P")
            .note("the pane after the focused one; after the last: the first")
            .when(split_open)
            .keeps_document(),
        CommandSpec::new("workspace.focusGroup", "Focus Neighbouring Pane", "View › Panes", focus_group)
            .note("the pane on that side of the focused one: the nearest, then the one facing it most")
            .example(r#"{"side": "right"}"#)
            .when(split_open)
            .keeps_document(),
        CommandSpec::new("workspace.unsplit", "Close Split", "View › Panes", unsplit)
            .note("one pane again: every tab in it, the active tab shown")
            .when(split_open)
            .keeps_document(),
        CommandSpec::new("workspace.newTab", "New Tab", "View › Tabs", new_tab).key("Mod+T").keeps_document(),
        CommandSpec::new("workspace.closeTab", "Close Active Tab", "View › Tabs", close_tab)
            .key("Mod+W")
            .keeps_document(),
        CommandSpec::new("workspace.closeOtherTabs", "Close Other Tabs", "View › Tabs", close_other_tabs)
            .note("`index`: the tab to keep (default: the active tab); `discard`: drop unsaved new notes in the others")
            .keeps_document(),
        CommandSpec::new("workspace.togglePin", "Toggle Pin", "View › Tabs", toggle_pin)
            .note("`index`: the tab (default: the active tab). A pinned tab isn't closed, and what opens from it opens in a new tab")
            .keeps_document(),
        CommandSpec::new("workspace.toggleStacked", "Toggle Stacked Tabs", "View › Tabs", toggle_stacked)
            .note("the focused pane shows its tabs as strips on either side of the one it shows")
            .keeps_document(),
        CommandSpec::new("workspace.moveTab", "Move Tab", "View › Tabs", move_tab)
            .not_in_palette()
            .example(r#"{"index": 0, "pane": 1, "at": 0}"#)
            .note("into a pane (`workspace.tabs` lists them), or beside it with `side`; the tab becomes active; a pane left empty closes")
            .keeps_document(),
        CommandSpec::new("workspace.nextTab", "Next Tab", "View › Tabs", next_tab).key("Mod+PageDown").keeps_document(),
        CommandSpec::new("workspace.prevTab", "Previous Tab", "View › Tabs", prev_tab)
            .key("Mod+PageUp")
            .keeps_document(),
        CommandSpec::new("workspace.goToTab", "Go to Tab", "View › Tabs", go_to_tab)
            .note("Mod+1 to Mod+8 go to the first eight tabs, Mod+9 to the last")
            .bindings(TAB_KEYS)
            .example(r#"{"index": 0}"#)
            .keeps_document(),
        CommandSpec::new("workspace.reopenClosedTab", "Reopen Closed Tab", "View › Tabs", reopen_closed_tab)
            .key("Mod+Shift+T")
            .when(|s| if s.has_closed_tab() { None } else { Some("no tab was closed") })
            .keeps_document(),
        CommandSpec::new("workspace.tabs", "List Tabs", "View › Tabs", list_tabs)
            .note("every tab, pane after pane; `panes`: the panes' tree, each pane's tab ids and the one it shows")
            .keeps_document(),
        CommandSpec::new("workspace.restoreTabs", "Reopen Saved Tabs", "View › Tabs", restore_tabs)
            .when(|s| if s.vault_root.is_some() { None } else { Some("open a vault first") })
            .note("the tabs open when the vault was last left, after the active one")
            .keeps_document(),
        CommandSpec::new("workspace.setRestoreTabs", "Reopen Tabs at Startup", "Settings › General", set_restore_tabs)
            .example(r#"{"value": true}"#)
            .keeps_document(),
    ]
}

const UNSAVED: &str =
    "the tab has a new note with unsaved changes and no file: save it first, or pass \"discard\": true";
/// Closing a terminal ends its program: the window asks first, others say so.
const RUNNING: &str =
    "a program runs in this tab's terminal: closing ends it; pass \"discard\": true to close it anyway";

/// The commands for the palette, best fuzzy match of the label (or id) first.
fn command_palette(s: &mut Session, v: Query) -> CmdResult {
    let q = v.query.as_deref().unwrap_or("").trim().to_string();
    let mut found: Vec<(i32, &crate::CommandSpec)> = s
        .registry()
        .all()
        .iter()
        .filter_map(|spec| {
            let by_label = crate::fuzzy::score(&q, spec.label).map(|m| m.score.saturating_add(10));
            let by_id = crate::fuzzy::score(&q, spec.id).map(|m| m.score);
            by_label.max(by_id).map(|sc| (sc, spec))
        })
        .collect();
    if !q.is_empty() {
        found.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    let commands: Vec<Value> = found
        .into_iter()
        .map(|(_, spec)| {
            json!({
                "id": spec.id,
                "label": spec.label,
                "location": spec.location,
                "shortcut": s.shortcut(spec),
                "icon": spec.icon,
                "enabled": s.why_off(spec).is_none(),
            })
        })
        .collect();

    Ok(json!({
        "query": q,
        "count": commands.len(),
        "commands": commands,
    }))
}

fn toggle_left(s: &mut Session, v: Toggle) -> CmdResult {
    s.workspace.left_sidebar = v.value.unwrap_or(!s.workspace.left_sidebar);
    Ok(json!({"workspace": s.workspace}))
}

fn toggle_right(s: &mut Session, v: Toggle) -> CmdResult {
    s.workspace.right_sidebar = v.value.unwrap_or(!s.workspace.right_sidebar);
    Ok(json!({"workspace": s.workspace}))
}

/// The commands the help names first, with their shortcuts.
const HELP: &[&str] = &[
    "workspace.commandPalette",
    "nav.quickSwitcher",
    "file.new",
    "tools.openDailyNote",
    "workspace.showSearch",
    "graph.open",
    "canvas.new",
    "workspace.togglePreviewMode",
    "workspace.toggleLeftSidebar",
    "workspace.toggleRightSidebar",
    "workspace.openSettings",
];

/// What the help window shows: the version, the main commands and their shortcuts, and how
/// to find the others.
fn open_help(s: &mut Session, _: NoParams) -> CmdResult {
    let commands: Vec<Value> = HELP
        .iter()
        .filter_map(|id| s.registry().get(id))
        .map(|c| json!({"id": c.id, "label": c.label, "shortcut": s.shortcut(c)}))
        .collect();
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "build": super::about::build(),
        "commands": commands,
        "more": "Every command is in the command palette (Mod+P), with its shortcut.",
    }))
}

/// Ask the desktop window to do something (it does it on its next frame).
fn window(s: &mut Session, r: crate::window::Request) -> CmdResult {
    s.window_request = Some(r);
    Ok(json!({"window": r}))
}

/// Before every tab closes (another vault, a layout loaded): the open note's changes are
/// saved (parked notes with a file never have any); a new note with unsaved changes and no
/// file stops it, unless `discard` gives it up.
pub(crate) fn ready_to_close_all(s: &mut Session, discard: bool) -> Result<(), CmdError> {
    let unsaved = s.tabs().iter().filter(|t| t.dirty && t.path.is_none()).count();
    if unsaved > 0 && !discard {
        return Err(CmdError::Params(format!(
            "{unsaved} tab(s) have new notes with unsaved changes and no file: save them first, or pass \"discard\": true"
        )));
    }
    leave(s).map(|_| ())
}

/// Save the active note before another tab becomes active (a parked tab with a file is never
/// dirty). Whether it was saved.
pub(crate) fn leave(s: &mut Session) -> Result<bool, CmdError> {
    if s.tab.dirty && s.tab.path.is_some() {
        s.run("file.save", &json!({}))?;
        return Ok(true);
    }
    Ok(false)
}

/// The tab for a view of the file at `path` (a canvas, a base, a medium): `Some(i)`, the one
/// showing it already, shown now; else `None`, the active tab made ready for it: a new one when
/// asked (or when what this one holds has no file yet), else this one, its note left.
pub(crate) fn tab_for_view(s: &mut Session, path: &std::path::Path, new_tab: bool) -> Result<Option<usize>, CmdError> {
    if let Some(i) = s.tab_with(path) {
        leave(s)?;
        s.switch_tab(i);
        return Ok(Some(i));
    }
    if new_tab || s.opens_beside() || (s.tab.dirty && s.tab.path.is_none()) {
        if s.tab_count() >= crate::tabs::MAX_TABS {
            return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
        }
        leave(s)?;
        s.push_tab();
    } else {
        leave(s)?;
        s.tab.doc = pyrite_model::Document::new();
        s.tab.sel = crate::Selection::default();
        s.tab.path = None;
        s.tab.dirty = false;
        s.tab.history.clear();
        s.tab.redo.clear();
        // A new view in this tab, not an edit of its note.
        s.loaded = true;
    }
    s.tab.graph_view = None;
    s.tab.canvas = None;
    s.tab.base = None;
    s.tab.media = None;
    Ok(None)
}

fn tabs_json(s: &Session) -> Value {
    json!({"tabs": s.tabs(), "active": s.active_tab(), "panes": s.panes()})
}

fn hints(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"context": crate::hints::context(s), "hints": crate::hints::hints(s)}))
}

fn new_tab(s: &mut Session, _: NoParams) -> CmdResult {
    if s.tab_count() >= crate::tabs::MAX_TABS {
        return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
    }
    leave(s)?;
    s.push_tab();
    Ok(tabs_json(s))
}

/// Close a tab: its note is saved first; an unsaved new note needs `discard`.
fn close_tab(s: &mut Session, v: CloseTab) -> CmdResult {
    let discard = v.discard == Some(true);
    let active = s.active_tab();
    let index = match v.index {
        None => active,
        Some(i) => Some(i)
            .filter(|i| *i < s.tab_count())
            .ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", s.tab_count() - 1)))?,
    };
    if s.tabs().get(index).is_some_and(|t| t.pinned) {
        return Err(CmdError::Disabled("this tab is pinned: unpin it to close it".into()));
    }
    if s.tabs().get(index).is_some_and(|t| t.running) && !discard {
        return Err(CmdError::Params(RUNNING.into()));
    }
    if index == active {
        if s.tab.dirty && s.tab.path.is_none() && !discard {
            return Err(CmdError::Params(UNSAVED.into()));
        }
        leave(s)?;
        s.drop_active_tab();
    } else {
        let unsaved = s.tabs().get(index).is_some_and(|t| t.dirty && t.path.is_none());
        if unsaved && !discard {
            return Err(CmdError::Params(UNSAVED.into()));
        }
        s.drop_parked_tab(index);
    }
    Ok(tabs_json(s))
}

fn toggle_pin(s: &mut Session, v: PinTab) -> CmdResult {
    let index = tab_or_active(s, v.index)?;
    s.toggle_pin(index);
    Ok(tabs_json(s))
}

fn tab_or_active(s: &Session, index: Option<usize>) -> Result<usize, CmdError> {
    match index {
        None => Ok(s.active_tab()),
        Some(i) => Some(i)
            .filter(|i| *i < s.tab_count())
            .ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", s.tab_count() - 1))),
    }
}

fn toggle_stacked(s: &mut Session, _: NoParams) -> CmdResult {
    let stacked = s.toggle_stacked();
    let mut out = panes_json(s);
    if let Some(o) = out.as_object_mut() {
        o.insert("stacked".into(), json!(stacked));
    }
    Ok(out)
}

fn move_tab(s: &mut Session, v: MoveTab) -> CmdResult {
    let index = tab_or_active(s, v.index)?;
    if !s.panes().panes().iter().any(|p| p.id == v.pane) {
        return Err(CmdError::Params(format!("no pane {} (see `workspace.tabs`)", v.pane)));
    }
    let side = v.side.map(|d| match d {
        PaneSide::Left => Side { vertical: true, before: true },
        PaneSide::Right => Side { vertical: true, before: false },
        PaneSide::Up => Side { vertical: false, before: true },
        PaneSide::Down => Side { vertical: false, before: false },
    });
    // Checked before the tab changes: a refused move leaves the active tab where it was.
    let id = s.tabs().get(index).map_or(0, |t| t.id);
    if let Some(side) = side {
        let mut trial = s.panes().clone();
        if !trial.split_off(id, v.pane, side) {
            return Err(CmdError::Failed(
                "the tab can't go there (it is alone in that pane, or the window is full)".into(),
            ));
        }
    }
    switch(s, index)?;
    match side {
        Some(side) => s.split_off_active_tab(v.pane, side),
        None => s.move_active_tab(v.pane, v.at),
    };
    Ok(tabs_json(s))
}

fn close_other_tabs(s: &mut Session, v: CloseTab) -> CmdResult {
    if let Some(keep) = v.index {
        let n = s.tab_count();
        let keep = Some(keep)
            .filter(|i| *i < n)
            .ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", n - 1)))?;
        // The kept tab becomes active first: the others are then the parked ones.
        let unsaved = s.tabs().iter().enumerate().filter(|(i, t)| *i != keep && t.dirty && t.path.is_none()).count();
        let running = s.tabs().iter().enumerate().filter(|(i, t)| *i != keep && t.running && !t.pinned).count();
        if running > 0 && v.discard != Some(true) {
            return Err(CmdError::Params(running_others(running)));
        }
        if unsaved > 0 && v.discard != Some(true) {
            return Err(CmdError::Params(format!(
                "{unsaved} other tab(s) have new notes with unsaved changes and no file: save them first, or pass \"discard\": true"
            )));
        }
        switch(s, keep)?;
    }
    let running = s.tabs().iter().filter(|t| !t.active && t.running && !t.pinned).count();
    if running > 0 && v.discard != Some(true) {
        return Err(CmdError::Params(running_others(running)));
    }
    let unsaved = s.unsaved_parked();
    if unsaved > 0 && v.discard != Some(true) {
        return Err(CmdError::Params(format!(
            "{unsaved} other tab(s) have new notes with unsaved changes and no file: save them first, or pass \"discard\": true"
        )));
    }
    s.drop_parked_tabs();
    Ok(tabs_json(s))
}

fn running_others(n: usize) -> String {
    format!(
        "programs run in the terminals of {n} other tab(s): closing ends them; pass \"discard\": true to close them anyway"
    )
}

fn switch(s: &mut Session, to: usize) -> CmdResult {
    if to != s.active_tab() {
        leave(s)?;
        s.switch_tab(to);
    }
    Ok(tabs_json(s))
}

/// The tab after (`forward`) or before the active one in its pane, around the ends, as its
/// place in [`Session::tabs`].
fn pane_neighbour(s: &Session, forward: bool) -> usize {
    let ids = s.panes().pane_of(s.tab_id()).map(|p| p.tabs.clone()).unwrap_or_default();
    let n = ids.len().max(1);
    let at = ids.iter().position(|id| *id == s.tab_id()).unwrap_or(0);
    let to = if forward { at.saturating_add(1) % n } else { at.checked_sub(1).unwrap_or(n - 1) };
    ids.get(to).and_then(|id| s.tab_index(*id)).unwrap_or_else(|| s.active_tab())
}

/// The next tab of the focused pane (Obsidian cycles in the pane).
fn next_tab(s: &mut Session, _: NoParams) -> CmdResult {
    let to = pane_neighbour(s, true);
    switch(s, to)
}

fn prev_tab(s: &mut Session, _: NoParams) -> CmdResult {
    let to = pane_neighbour(s, false);
    switch(s, to)
}

fn go_to_tab(s: &mut Session, v: GoToTab) -> CmdResult {
    let n = s.tab_count();
    let to = if v.last == Some(true) {
        n - 1
    } else {
        v.index.filter(|i| *i < n).ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", n - 1)))?
    };
    switch(s, to)
}

/// Open the last closed tab's note again, in a new tab.
fn reopen_closed_tab(s: &mut Session, _: NoParams) -> CmdResult {
    let path = s.pop_closed().ok_or_else(|| CmdError::Disabled("no tab was closed".into()))?;
    s.run("file.open", &json!({"path": path, "newTab": true}))?;
    Ok(tabs_json(s))
}

fn list_tabs(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(tabs_json(s))
}

fn restore_tabs(s: &mut Session, _: NoParams) -> CmdResult {
    let saved = crate::tabs::saved::read(s)?;
    let report = crate::tabs::saved::restore(s, &saved);
    Ok(json!({"restored": report, "tabs": s.tabs(), "active": s.active_tab()}))
}

fn set_restore_tabs(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.restore_tabs = v.value.unwrap_or(!s.options.restore_tabs);
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"restoreTabs": s.options.restore_tabs, "settings": report}))
}

fn toggle_fullscreen(s: &mut Session, v: Toggle) -> CmdResult {
    s.workspace.fullscreen = v.value.unwrap_or(!s.workspace.fullscreen);
    // Focus Mode is a kind of full screen: it never outlives it, and this never starts it.
    s.workspace.focus &= s.workspace.fullscreen;
    Ok(json!({"workspace": s.workspace, "focus": s.focus_mode()}))
}

fn toggle_on_top(s: &mut Session, v: Toggle) -> CmdResult {
    s.workspace.on_top = v.value.unwrap_or(!s.workspace.on_top);
    Ok(json!({"onTop": s.workspace.on_top}))
}

fn toggle_focus_mode(s: &mut Session, v: Toggle) -> CmdResult {
    s.workspace.focus = v.value.unwrap_or(!s.workspace.focus);
    s.workspace.fullscreen = s.workspace.focus;
    Ok(json!({"workspace": s.workspace, "focus": s.focus_mode()}))
}

/// Save the vault's options; the command's answer with the report.
fn option_set(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

fn set_focus_dim(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.focus_dim = v.value.unwrap_or(!s.options.focus_dim);
    option_set(s, json!({"dimParagraphs": s.options.focus_dim}))
}

fn set_focus_allow_delete(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.focus_allow_delete = v.value.unwrap_or(!s.options.focus_allow_delete);
    option_set(s, json!({"allowDelete": s.options.focus_allow_delete}))
}

fn set_focus_typewriter(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.focus_typewriter = v.value.unwrap_or(!s.options.focus_typewriter);
    option_set(s, json!({"typewriter": s.options.focus_typewriter}))
}

fn left(s: &mut Session, view: crate::LeftView) -> CmdResult {
    s.workspace.left_view = view;
    s.workspace.left_sidebar = true;
    Ok(json!({"workspace": s.workspace}))
}

fn right(s: &mut Session, view: crate::RightView) -> CmdResult {
    s.workspace.right_view = view;
    s.workspace.right_sidebar = true;
    Ok(json!({"workspace": s.workspace}))
}

fn show_files(s: &mut Session, _: NoParams) -> CmdResult {
    left(s, crate::LeftView::Files)
}

fn show_search(s: &mut Session, v: Search) -> CmdResult {
    let selected = s.selected_text();
    if let Some(q) = v.query.as_deref() {
        s.search_query = q.chars().take(1000).collect();
    } else if !selected.is_empty() && !selected.contains('\n') {
        s.search_query = selected.chars().take(1000).collect();
    }
    // Mod+Shift+F searches the whole vault (Mod+F, the open note: `find.find`).
    s.search_file = None;
    let mut r = left(s, crate::LeftView::Search)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("query".into(), json!(s.search_query));
    }
    Ok(r)
}

fn show_tags(s: &mut Session, _: NoParams) -> CmdResult {
    left(s, crate::LeftView::Tags)
}

fn show_backlinks(s: &mut Session, _: NoParams) -> CmdResult {
    right(s, crate::RightView::Backlinks)
}

fn show_outline(s: &mut Session, _: NoParams) -> CmdResult {
    right(s, crate::RightView::Outline)
}

fn show_chat(s: &mut Session, _: NoParams) -> CmdResult {
    right(s, crate::RightView::Chat)
}

fn show_properties(s: &mut Session, _: NoParams) -> CmdResult {
    right(s, crate::RightView::Properties)
}

fn show_local_graph(s: &mut Session, _: NoParams) -> CmdResult {
    right(s, crate::RightView::LocalGraph)
}

/// The active tab shows a note's text (not a graph, a canvas, a base or a medium).
pub(crate) fn shows_a_note(s: &Session) -> Option<&'static str> {
    let t = &s.tab;
    if t.graph_view.is_some() || t.canvas.is_some() || t.base.is_some() || t.media.is_some() {
        Some("the tab shows no note")
    } else {
        None
    }
}

fn show_footnotes(s: &mut Session, _: NoParams) -> CmdResult {
    let mut r = right(s, crate::RightView::Footnotes)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("footnotes".into(), json!(super::document::footnotes(&s.tab.doc)));
    }
    Ok(r)
}

fn split_open(s: &Session) -> Option<&'static str> {
    if s.panes().pane_count() > 1 { None } else { Some("the window has one pane") }
}

fn panes_json(s: &Session) -> Value {
    json!({"panes": s.panes(), "tabs": s.tabs(), "active": s.active_tab()})
}

/// Split the focused pane: a new pane beside it (or under it) with a new tab, focused.
fn split(s: &mut Session, vertical: bool) -> CmdResult {
    if s.tab_count() >= crate::tabs::MAX_TABS {
        return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
    }
    if s.panes().pane_count() >= crate::panes::MAX_PANES {
        return Err(CmdError::Failed(format!("at most {} panes are open at once", crate::panes::MAX_PANES)));
    }
    leave(s)?;
    s.split_pane(vertical);
    Ok(panes_json(s))
}

fn split_vertical(s: &mut Session, _: NoParams) -> CmdResult {
    split(s, true)
}

fn split_horizontal(s: &mut Session, _: NoParams) -> CmdResult {
    split(s, false)
}

/// A command the window does alone ([`Shows::Editor`], [`Shows::Keyboard`],
/// [`Shows::KeyboardChooser`]).
fn nothing(_: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({}))
}

fn focus_other_pane(s: &mut Session, _: NoParams) -> CmdResult {
    let next = s.panes().next_pane().ok_or_else(|| CmdError::Disabled("the window has one pane".into()))?;
    let i = s.tab_index(next).ok_or_else(|| CmdError::Failed("the other pane's tab is gone".into()))?;
    switch(s, i)?;
    Ok(panes_json(s))
}

params! {
    pub struct Neighbour {
        /// Which side of the focused pane.
        side: PaneSide,
    }
}

/// Focus the pane on a side of the focused one (Obsidian 1.15.1's Focus on Tab Group to the
/// Left, Right, Above, Below).
fn focus_group(s: &mut Session, v: Neighbour) -> CmdResult {
    let way = match v.side {
        PaneSide::Left => crate::panes::Toward::Left,
        PaneSide::Right => crate::panes::Toward::Right,
        PaneSide::Up => crate::panes::Toward::Up,
        PaneSide::Down => crate::panes::Toward::Down,
    };
    let tab = s.panes().neighbour(way).ok_or_else(|| CmdError::Disabled("no pane on that side".into()))?;
    let i = s.tab_index(tab).ok_or_else(|| CmdError::Failed("that pane's tab is gone".into()))?;
    switch(s, i)?;
    Ok(panes_json(s))
}

fn unsplit(s: &mut Session, _: NoParams) -> CmdResult {
    s.merge_panes();
    Ok(panes_json(s))
}
