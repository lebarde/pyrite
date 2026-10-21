//! Workspace and UI layout commands.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.commandPalette", "Open Command Palette", "View › Command Palette", command_palette)
            .key("Mod+Shift+P")
            .params(r#"{"query"?: string}"#)
            .example(r#"{"query": ""}"#)
            .pure(),
        CommandSpec::new("workspace.toggleLeftSidebar", "Toggle Left Sidebar", "View › Sidebars", toggle_left)
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("workspace.toggleRightSidebar", "Toggle Right Sidebar", "View › Sidebars", toggle_right)
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("workspace.toggleFullscreen", "Toggle Full Screen", "View › Full Screen", toggle_fullscreen)
            .key("F11")
            .params(r#"{"value"?: bool (default: toggle)} (Settings › Full screen: the whole window, or Focus Mode: only the note)"#)
            .example(r#"{"value": false}"#)
            .pure(),
        CommandSpec::new("workspace.setFullscreenMode", "Full Screen Mode", "Settings › Full screen", set_fullscreen_mode)
            .params(r#"{"mode": "normal" (the whole window) | "focus" (only the note)}"#)
            .example(r#"{"mode": "focus"}"#)
            .pure(),
        CommandSpec::new("focus.setDimParagraphs", "Focus Mode: Dim Other Paragraphs", "Settings › Full screen", set_focus_dim)
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#)
            .pure(),
        CommandSpec::new("focus.setAllowDelete", "Focus Mode: Allow Deleting", "Settings › Full screen", set_focus_allow_delete)
            .params(r#"{"value"?: bool (default: toggle)} (off: Backspace, Delete, Cut and Undo do nothing; typing over a selection adds after it)"#)
            .example(r#"{"value": true}"#)
            .pure(),
        CommandSpec::new("focus.setTypewriter", "Focus Mode: Keep the Line Centred", "Settings › Full screen", set_focus_typewriter)
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#)
            .pure(),
        CommandSpec::new("workspace.showFiles", "Show File Explorer", "View › Sidebars", show_files).pure(),
        CommandSpec::new("workspace.showSearch", "Search in All Files", "View › Sidebars", show_search)
            .key("Mod+Shift+F")
            .params(r#"{"query"?: string (what the search pane looks for; default: the selected text, else what it had)}"#)
            .example(r#"{"query": "tag:#project"}"#)
            .pure(),
        CommandSpec::new("workspace.showTags", "Show Tags", "View › Sidebars", show_tags).pure(),
        CommandSpec::new("workspace.showBacklinks", "Show Backlinks", "View › Sidebars", show_backlinks).pure(),
        CommandSpec::new("workspace.showOutline", "Show Outline", "View › Sidebars", show_outline).pure(),
        CommandSpec::new("workspace.showProperties", "Show File Properties", "View › Sidebars", show_properties).pure(),
        CommandSpec::new("workspace.splitVertical", "Split Vertically", "View › Panes", split_vertical)
            .params(r#"{} (a new pane beside the focused one, with a new tab; at most 16 panes)"#)
            .pure(),
        CommandSpec::new("workspace.splitHorizontal", "Split Horizontally", "View › Panes", split_horizontal)
            .params(r#"{} (a new pane under the focused one, with a new tab; at most 16 panes)"#)
            .pure(),
        CommandSpec::new("workspace.focusOtherPane", "Focus Next Pane", "View › Panes", focus_other_pane)
            .key("Mod+Alt+Right")
            .params(r#"{} (the pane after the focused one; after the last: the first)"#)
            .when(split_open)
            .pure(),
        CommandSpec::new("workspace.unsplit", "Close Split", "View › Panes", unsplit)
            .params(r#"{} (one pane again: every tab in it, the active tab shown)"#)
            .when(split_open)
            .pure(),
        CommandSpec::new("workspace.newTab", "New Tab", "View › Tabs", new_tab).key("Mod+T").pure(),
        CommandSpec::new("workspace.closeTab", "Close Active Tab", "View › Tabs", close_tab)
            .key("Mod+W")
            .params(DISCARD_INDEX)
            .pure(),
        CommandSpec::new("workspace.closeOtherTabs", "Close Other Tabs", "View › Tabs", close_other_tabs)
            .params(r#"{"index"?: n (the tab to keep, from 0; default: the active tab), "discard"?: bool (drop unsaved new notes in the others)}"#)
            .pure(),
        CommandSpec::new("workspace.nextTab", "Next Tab", "View › Tabs", next_tab).key("Mod+PageDown").pure(),
        CommandSpec::new("workspace.prevTab", "Previous Tab", "View › Tabs", prev_tab).key("Mod+PageUp").pure(),
        CommandSpec::new("workspace.goToTab", "Go to Tab", "View › Tabs", go_to_tab)
            .params(r#"{"index"?: n (from 0), "last"?: bool}"#)
            .example(r#"{"index": 0}"#)
            .pure(),
        CommandSpec::new("workspace.reopenClosedTab", "Reopen Closed Tab", "View › Tabs", reopen_closed_tab)
            .key("Mod+Shift+T")
            .when(|s| if s.has_closed_tab() { None } else { Some("no tab was closed") })
            .pure(),
        CommandSpec::new("workspace.tabs", "List Tabs", "View › Tabs", list_tabs)
            .params(r#"{} (every tab, pane after pane; `panes`: the panes' tree, each pane's tab ids and the one it shows)"#)
            .pure(),
        CommandSpec::new("workspace.restoreTabs", "Reopen Saved Tabs", "View › Tabs", restore_tabs)
            .when(|s| if s.vault_root.is_some() { None } else { Some("open a vault first") })
            .params(r#"{} (the tabs open when the vault was last left, after the active one)"#)
            .pure(),
        CommandSpec::new("workspace.setRestoreTabs", "Reopen Tabs at Startup", "Settings › General", set_restore_tabs)
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#)
            .pure(),
    ]
}

const DISCARD_INDEX: &str =
    r#"{"index"?: n (from 0; default: the active tab), "discard"?: bool (drop an unsaved new note)}"#;

const UNSAVED: &str =
    "the tab has a new note with unsaved changes and no file: save it first, or pass \"discard\": true";

/// The commands for the palette, best fuzzy match of the label (or id) first.
fn command_palette(s: &mut Session, v: &Value) -> CmdResult {
    let q = p::str(v, "query").unwrap_or("").trim().to_string();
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
                "shortcut": spec.shortcut,
                "icon": spec.icon,
                "enabled": (spec.enabled)(s).is_none(),
            })
        })
        .collect();

    Ok(json!({
        "query": q,
        "count": commands.len(),
        "commands": commands,
    }))
}

fn toggle_left(s: &mut Session, v: &Value) -> CmdResult {
    s.workspace.left_sidebar = p::bool(v, "value").unwrap_or(!s.workspace.left_sidebar);
    Ok(json!({"workspace": s.workspace}))
}

fn toggle_right(s: &mut Session, v: &Value) -> CmdResult {
    s.workspace.right_sidebar = p::bool(v, "value").unwrap_or(!s.workspace.right_sidebar);
    Ok(json!({"workspace": s.workspace}))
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

fn tabs_json(s: &Session) -> Value {
    json!({"tabs": s.tabs(), "active": s.active_tab(), "panes": s.panes()})
}

fn new_tab(s: &mut Session, _: &Value) -> CmdResult {
    if s.tab_count() >= crate::tabs::MAX_TABS {
        return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
    }
    leave(s)?;
    s.push_tab();
    Ok(tabs_json(s))
}

/// Close a tab: its note is saved first; an unsaved new note needs `discard`.
fn close_tab(s: &mut Session, v: &Value) -> CmdResult {
    let discard = p::bool(v, "discard") == Some(true);
    let active = s.active_tab();
    let index = match v.get("index") {
        None => active,
        Some(_) => p::usize(v, "index")
            .filter(|i| *i < s.tab_count())
            .ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", s.tab_count() - 1)))?,
    };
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

fn close_other_tabs(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("index").is_some() {
        let n = s.tab_count();
        let keep = p::usize(v, "index")
            .filter(|i| *i < n)
            .ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", n - 1)))?;
        // The kept tab becomes active first: the others are then the parked ones.
        let unsaved = s.tabs().iter().enumerate().filter(|(i, t)| *i != keep && t.dirty && t.path.is_none()).count();
        if unsaved > 0 && p::bool(v, "discard") != Some(true) {
            return Err(CmdError::Params(format!(
                "{unsaved} other tab(s) have new notes with unsaved changes and no file: save them first, or pass \"discard\": true"
            )));
        }
        switch(s, keep)?;
    }
    let unsaved = s.unsaved_parked();
    if unsaved > 0 && p::bool(v, "discard") != Some(true) {
        return Err(CmdError::Params(format!(
            "{unsaved} other tab(s) have new notes with unsaved changes and no file: save them first, or pass \"discard\": true"
        )));
    }
    s.drop_parked_tabs();
    Ok(tabs_json(s))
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
fn next_tab(s: &mut Session, _: &Value) -> CmdResult {
    let to = pane_neighbour(s, true);
    switch(s, to)
}

fn prev_tab(s: &mut Session, _: &Value) -> CmdResult {
    let to = pane_neighbour(s, false);
    switch(s, to)
}

fn go_to_tab(s: &mut Session, v: &Value) -> CmdResult {
    let n = s.tab_count();
    let to = if p::bool(v, "last") == Some(true) {
        n - 1
    } else {
        p::usize(v, "index")
            .filter(|i| *i < n)
            .ok_or_else(|| CmdError::Params(format!("`index` is a tab, from 0 to {}", n - 1)))?
    };
    switch(s, to)
}

/// Open the last closed tab's note again, in a new tab.
fn reopen_closed_tab(s: &mut Session, _: &Value) -> CmdResult {
    let path = s.pop_closed().ok_or_else(|| CmdError::Disabled("no tab was closed".into()))?;
    s.run("file.open", &json!({"path": path, "newTab": true}))?;
    Ok(tabs_json(s))
}

fn list_tabs(s: &mut Session, _: &Value) -> CmdResult {
    Ok(tabs_json(s))
}

fn restore_tabs(s: &mut Session, _: &Value) -> CmdResult {
    let saved = crate::tabs::saved::read(s)?;
    let report = crate::tabs::saved::restore(s, &saved);
    Ok(json!({"restored": report, "tabs": s.tabs(), "active": s.active_tab()}))
}

fn set_restore_tabs(s: &mut Session, v: &Value) -> CmdResult {
    s.options.restore_tabs = p::bool(v, "value").unwrap_or(!s.options.restore_tabs);
    let report = s.options.save(&s.access, s.vault_root.as_deref());
    Ok(json!({"restoreTabs": s.options.restore_tabs, "settings": report}))
}

fn toggle_fullscreen(s: &mut Session, v: &Value) -> CmdResult {
    s.workspace.fullscreen = p::bool(v, "value").unwrap_or(!s.workspace.fullscreen);
    Ok(json!({"workspace": s.workspace, "focus": s.focus_mode()}))
}

/// Save the vault's options; the command's answer with the report.
fn option_set(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.vault_root.as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

fn set_fullscreen_mode(s: &mut Session, v: &Value) -> CmdResult {
    s.options.fullscreen_mode = match p::req_str(v, "mode")? {
        "normal" => crate::options::FullscreenMode::Normal,
        "focus" => crate::options::FullscreenMode::Focus,
        _ => return Err(CmdError::Params("`mode` is \"normal\" or \"focus\"".into())),
    };
    option_set(s, json!({"mode": s.options.fullscreen_mode.name()}))
}

fn set_focus_dim(s: &mut Session, v: &Value) -> CmdResult {
    s.options.focus_dim = p::bool(v, "value").unwrap_or(!s.options.focus_dim);
    option_set(s, json!({"dimParagraphs": s.options.focus_dim}))
}

fn set_focus_allow_delete(s: &mut Session, v: &Value) -> CmdResult {
    s.options.focus_allow_delete = p::bool(v, "value").unwrap_or(!s.options.focus_allow_delete);
    option_set(s, json!({"allowDelete": s.options.focus_allow_delete}))
}

fn set_focus_typewriter(s: &mut Session, v: &Value) -> CmdResult {
    s.options.focus_typewriter = p::bool(v, "value").unwrap_or(!s.options.focus_typewriter);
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

fn show_files(s: &mut Session, _: &Value) -> CmdResult {
    left(s, crate::LeftView::Files)
}

fn show_search(s: &mut Session, v: &Value) -> CmdResult {
    let selected = s.selected_text();
    if let Some(q) = p::str(v, "query") {
        s.search_query = q.chars().take(1000).collect();
    } else if !selected.is_empty() && !selected.contains('\n') {
        s.search_query = selected.chars().take(1000).collect();
    }
    let mut r = left(s, crate::LeftView::Search)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("query".into(), json!(s.search_query));
    }
    Ok(r)
}

fn show_tags(s: &mut Session, _: &Value) -> CmdResult {
    left(s, crate::LeftView::Tags)
}

fn show_backlinks(s: &mut Session, _: &Value) -> CmdResult {
    right(s, crate::RightView::Backlinks)
}

fn show_outline(s: &mut Session, _: &Value) -> CmdResult {
    right(s, crate::RightView::Outline)
}

fn show_properties(s: &mut Session, _: &Value) -> CmdResult {
    right(s, crate::RightView::Properties)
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

fn split_vertical(s: &mut Session, _: &Value) -> CmdResult {
    split(s, true)
}

fn split_horizontal(s: &mut Session, _: &Value) -> CmdResult {
    split(s, false)
}

fn focus_other_pane(s: &mut Session, _: &Value) -> CmdResult {
    let next = s.panes().next_pane().ok_or_else(|| CmdError::Disabled("the window has one pane".into()))?;
    let i = s.tab_index(next).ok_or_else(|| CmdError::Failed("the other pane's tab is gone".into()))?;
    switch(s, i)?;
    Ok(panes_json(s))
}

fn unsplit(s: &mut Session, _: &Value) -> CmdResult {
    s.merge_panes();
    Ok(panes_json(s))
}
