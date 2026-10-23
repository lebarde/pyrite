//! Undo, Redo, Repeat, and the clipboard. Undo and Redo manage the stacks themselves
//! (`no_history`). The clipboard is the session's (`Session::clipboard`): the window copies it
//! to and from the system clipboard; agents and the CLI use it as is.

use std::sync::Arc;

use serde_json::json;

use crate::params::NoParams;
use crate::session::Snapshot;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct Paste {
        /// What to paste (default: the session's clipboard).
        text: Option<String>,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.undo", "Undo", "Quick Access", undo)
            .key("Mod+Z")
            .no_history()
            .when(|s| if s.can_undo() { crate::cmd::text::deletes(s) } else { Some("nothing to undo") }),
        CommandSpec::new("edit.redo", "Redo", "Quick Access", redo)
            .key("Mod+Y")
            .no_history()
            .when(|s| if s.can_redo() { None } else { Some("nothing to redo") }),
        CommandSpec::new("edit.copy", "Copy", "Edit › Clipboard", copy).key("Mod+C").keeps_document(),
        CommandSpec::new("edit.cut", "Cut", "Edit › Clipboard", cut).key("Mod+X").when(crate::cmd::text::deletes),
        CommandSpec::new("edit.paste", "Paste", "Edit › Clipboard", paste)
            .key("Mod+V")
            .example(r#"{"text": "pasted"}"#),
        CommandSpec::new("edit.repeat", "Repeat", "Quick Access", repeat)
            .key("F4")
            .when(|s| if s.last_command.is_some() { None } else { Some("nothing to repeat") }),
    ]
}

fn undo(s: &mut Session, _: NoParams) -> CmdResult {
    let snap = s.tab.history.pop().ok_or_else(|| CmdError::Disabled("nothing to undo".into()))?;
    s.tab.redo.push(Arc::new(Snapshot { label: snap.label, doc: s.tab.doc.clone(), sel: s.tab.sel }));
    restore(s, &snap);
    Ok(json!({"undone": snap.label}))
}

fn redo(s: &mut Session, _: NoParams) -> CmdResult {
    let snap = s.tab.redo.pop().ok_or_else(|| CmdError::Disabled("nothing to redo".into()))?;
    s.tab.history.push(Arc::new(Snapshot { label: snap.label, doc: s.tab.doc.clone(), sel: s.tab.sel }));
    restore(s, &snap);
    Ok(json!({"redone": snap.label}))
}

/// Put a snapshot's text and selection back. A note with a file keeps its title: it is the
/// file's name (renamed since, maybe), not part of the text.
fn restore(s: &mut Session, snap: &Snapshot) {
    let title = std::mem::take(&mut s.tab.doc.title);
    s.tab.doc = snap.doc.clone();
    if s.tab.path.is_some() {
        s.tab.doc.title = title;
    }
    s.tab.sel = snap.sel;
}

fn repeat(s: &mut Session, _: NoParams) -> CmdResult {
    let (id, params) = s.last_command.clone().ok_or_else(|| CmdError::Disabled("nothing to repeat".into()))?;
    s.run(&id, &params)
}

/// The selected text goes to the clipboard (nothing selected: nothing changes).
fn copy(s: &mut Session, _: NoParams) -> CmdResult {
    let text = s.selected_text();
    if !text.is_empty() {
        s.clipboard = text.clone();
    }
    Ok(json!({"text": text}))
}

fn cut(s: &mut Session, _: NoParams) -> CmdResult {
    let text = s.selected_text();
    if text.is_empty() {
        return Err(CmdError::Disabled("nothing is selected".into()));
    }
    s.clipboard = text.clone();
    let (a, b) = s.tab.sel.ordered();
    let at = s.tab.doc.delete_range(a, b)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({"text": text}))
}

/// Insert `text` (or the clipboard) over the selection, like typing it.
fn paste(s: &mut Session, a: Paste) -> CmdResult {
    let text = a.text.unwrap_or_else(|| s.clipboard.clone());
    if text.is_empty() {
        return Err(CmdError::Disabled("the clipboard is empty".into()));
    }
    crate::cmd::text::delete_selection(s)?;
    let end = s.tab.doc.insert_text(s.tab.sel.focus, &text)?;
    s.tab.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}
