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
