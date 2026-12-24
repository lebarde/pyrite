//! Windows of their own ([`crate::windows`]): a tab moved to a new window, a note opened in
//! one, a window closed (its tabs come back to the main one), the windows listed.

use serde_json::{Value, json};

use crate::params::{FilePath, NoParams};
use crate::shows::{List, Shows};
use crate::windows::MAIN;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct OpenIn {
        /// A note or another file (in the vault when relative); without it, the vault's files
        /// to choose from.
        path: Option<FilePath>,
    }
}

params! {
    pub struct Window {
        /// A window's id (`workspace.windows`); default: the active tab's.
        window: Option<u64>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let loc = "View › Panes";
    vec![
        CommandSpec::new("workspace.moveToWindow", "Move Current Tab to New Window", loc, move_to_window)
            .note("the active tab goes to a window of its own, with its panes as the main window has them; answers the new window's id")
            .keeps_document(),
        CommandSpec::new("workspace.openInWindow", "Open in New Window", loc, open_in_window)
            .shows(Shows::Picks("path", List::Files))
            .note("the file opens in a tab of a new window")
            .example(r#"{"path": "My Note.md"}"#)
            .loads(),
        CommandSpec::new("workspace.closeWindow", "Close Window", loc, close_window)
            .note("a window other than the main one closes; its tabs come back to the main window")
            .example(r#"{"window": 1}"#)
            .when(|s| if s.other_windows().is_empty() { Some("no other window is open") } else { None })
            .keeps_document(),
        CommandSpec::new("workspace.windows", "Windows", loc, windows).not_in_palette().keeps_document(),
    ]
}

fn moved(s: &mut Session) -> CmdResult {
    let window = s
        .move_active_to_new_window()
        .ok_or_else(|| CmdError::Failed(format!("at most {} windows are open at once", crate::windows::MAX_WINDOWS)))?;
    Ok(json!({"window": window, "tab": s.tab_id()}))
}

fn move_to_window(s: &mut Session, _: NoParams) -> CmdResult {
    moved(s)
}

fn open_in_window(s: &mut Session, v: OpenIn) -> CmdResult {
    let Some(path) = v.path else { return super::file::files_to_choose(s, |_| true) };
    let opened = s.run("file.open", &json!({"path": &*path, "newTab": true}))?;
    let mut answer = moved(s)?;
    if let (Some(o), Some(title)) = (answer.as_object_mut(), opened.get("title")) {
        o.insert("title".into(), title.clone());
    }
    Ok(answer)
}

fn close_window(s: &mut Session, v: Window) -> CmdResult {
    let window = v.window.unwrap_or_else(|| s.active_window());
    if window == MAIN {
        return Err(CmdError::Params("the main window stays: close another one".into()));
    }
    if !s.close_window(window) {
        return Err(CmdError::Params(format!("no window {window}")));
    }
    Ok(json!({"closed": window}))
}

fn windows(s: &mut Session, _: NoParams) -> CmdResult {
    let active = s.active_window();
    let list: Vec<Value> = s
        .window_layouts()
        .into_iter()
        .map(|(w, l)| json!({"window": w, "main": w == MAIN, "active": w == active, "tabs": l.order()}))
        .collect();
    Ok(json!({"windows": list}))
}
