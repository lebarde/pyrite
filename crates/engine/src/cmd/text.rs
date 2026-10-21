//! Typing: insert, Enter, Backspace, Delete. Behaviour follows docs/behavior-parity.md.

use pyrite_model::{BlockKind, Pos, line};
use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("text.insert", "Type Text", "Keyboard", insert)
            .typing()
            .params(r#"{"text": string}"#)
            .example(r#"{"text": "Hello"}"#),
        CommandSpec::new("text.enter", "New Paragraph", "Keyboard", enter).key("Enter"),
        CommandSpec::new("text.backspace", "Delete Backward", "Keyboard", backspace).key("Backspace").when(deletes),
        CommandSpec::new("text.delete", "Delete Forward", "Keyboard", delete).key("Delete").when(deletes),
        CommandSpec::new("text.deleteWordBackward", "Delete Previous Word", "Keyboard", delete_word_backward)
            .key("Mod+Backspace")
            .when(deletes),
        CommandSpec::new("text.deleteWordForward", "Delete Next Word", "Keyboard", delete_word_forward)
            .key("Mod+Delete")
            .when(deletes),
    ]
}

/// Deleting is off in Focus Mode when its setting says so.
pub fn deletes(s: &Session) -> Option<&'static str> {
    if s.keeps_text() { Some("Focus Mode keeps what is written (Settings › Full screen)") } else { None }
}

/// Replace the selection (if any) and return where the caret lands. When text is kept
/// (Focus Mode without deleting), the selection stays and the caret goes to its end.
pub(crate) fn delete_selection(s: &mut Session) -> CmdResult {
    if s.keeps_text() {
        let (_, b) = s.sel.ordered();
        s.sel = Selection::caret(b);
        return Ok(json!({}));
    }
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

/// Enter splits the line. The new line continues the old one's Markdown: a list item starts
/// the next item (`- `, `2. `, `- [ ] `), a quote stays a quote, a heading split in the middle
/// stays a heading. Enter on an empty list item or quote ends it (the marker goes).
fn enter(s: &mut Session, _: &Value) -> CmdResult {
    delete_selection(s)?;
    let at = s.sel.focus;
    let block = s.doc.block(at.block).cloned().unwrap_or_default();
    let info = line::classify(&block.text);
    let markup = block.kind != BlockKind::CodeBlock && at.off >= info.prefix_len && info.prefix_len > 0;
    let listy = matches!(
        info.kind,
        BlockKind::ListBullet | BlockKind::ListNumbered | BlockKind::ListTask { .. } | BlockKind::Quote
    );
    if markup && listy && block.content().trim().is_empty() {
        s.doc.delete_range(Pos::new(at.block, 0), Pos::new(at.block, block.text.len()))?;
        s.sel = Selection::caret(Pos::new(at.block, 0));
        return Ok(json!({"caret": s.sel.focus, "ended": info.kind}));
    }
    let mut end = s.doc.insert_text(at, "\n")?;
    let carry = match info.kind {
        _ if !markup => None,
        k if k.heading_level().is_some() && at.off < block.text.len() => {
            block.text.get(..info.prefix_len).map(str::to_string)
        }
        _ if listy => line::continuation(&block.text),
        _ => None,
    };
    if let Some(prefix) = carry {
        end = s.doc.insert_text(end, &prefix)?;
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

/// Delete back to the start of the word (a selection is deleted instead).
fn delete_word_backward(s: &mut Session, _: &Value) -> CmdResult {
    if !s.sel.is_collapsed() {
        return delete_selection(s);
    }
    let from = crate::cmd::caret::word_start(&s.doc, s.sel.focus);
    if from == s.sel.focus {
        return Ok(json!({"changed": false}));
    }
    let at = s.doc.delete_range(from, s.sel.focus)?;
    s.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// Delete up to the end of the word (a selection is deleted instead).
fn delete_word_forward(s: &mut Session, _: &Value) -> CmdResult {
    if !s.sel.is_collapsed() {
        return delete_selection(s);
    }
    let to = crate::cmd::caret::word_end(&s.doc, s.sel.focus);
    if to == s.sel.focus {
        return Ok(json!({"changed": false}));
    }
    let at = s.doc.delete_range(s.sel.focus, to)?;
    s.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}
