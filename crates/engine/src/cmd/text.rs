//! Typing: insert, Enter, Backspace, Delete. Behaviour follows docs/behavior-parity.md.

use pyrite_model::BlockKind;
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("text.insert", "Type Text", "Keyboard", insert)
            .params(r#"{"text": string}"#)
            .example(r#"{"text": "Hello"}"#),
        CommandSpec::new("text.enter", "New Paragraph", "Keyboard", enter).key("Enter"),
        CommandSpec::new("text.backspace", "Delete Backward", "Keyboard", backspace).key("Backspace"),
        CommandSpec::new("text.delete", "Delete Forward", "Keyboard", delete).key("Delete"),
    ]
}

/// Replace the selection (if any) and return where the caret lands.
fn delete_selection(s: &mut Session) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let at = s.doc.delete_range(a, b)?;
    s.sel = Selection::caret(at);
    Ok(json!({}))
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?;
    delete_selection(s)?;
    let end = s.doc.insert_text(s.sel.focus, text)?;
    s.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}

fn enter(s: &mut Session, _: &Value) -> CmdResult {
    delete_selection(s)?;
    let at = s.sel.focus;
    let block = s.doc.block(at.block).cloned().unwrap_or_default();
    let at_end = at.off == block.text.len();
    let end = s.doc.insert_text(at, "\n")?;
    // As in the reference application: Enter at the end of a heading starts a Normal paragraph.
    if at_end && block.kind != BlockKind::Normal {
        s.doc.update_blocks(end, end, |b| b.kind = BlockKind::Normal)?;
    }
    s.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}

fn backspace(s: &mut Session, _: &Value) -> CmdResult {
    if !s.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(prev) = s.doc.prev(s.sel.focus) else { return Ok(json!({"changed": false})) };
    let at = s.doc.delete_range(prev, s.sel.focus)?;
    s.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

fn delete(s: &mut Session, _: &Value) -> CmdResult {
    if !s.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(next) = s.doc.next(s.sel.focus) else { return Ok(json!({"changed": false})) };
    let at = s.doc.delete_range(s.sel.focus, next)?;
    s.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}
