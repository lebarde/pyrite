//! Whole-document queries and edits, mostly for agents: they can check their work through
//! `document.inspect` without a screenshot.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("document.getText", "Get Text", "Agents", get_text).pure(),
        CommandSpec::new("document.inspect", "Inspect Document", "Agents", inspect).pure(),
        CommandSpec::new("document.setText", "Set Text", "Agents", set_text)
            .params(r#"{"text": string}"#)
            .example(r#"{"text": "One\nTwo"}"#),
        CommandSpec::new("document.setTitle", "Set Title", "File › Properties", set_title)
            .params(r#"{"title": string}"#)
            .example(r#"{"title": "Notes"}"#),
    ]
}

fn get_text(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"text": s.doc.plain_text()}))
}

fn inspect(s: &mut Session, _: &Value) -> CmdResult {
    let blocks: Vec<Value> = s
        .doc
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| json!({"index": i, "text": b.text, "kind": b.kind, "bold": b.bold}))
        .collect();
    Ok(json!({
        "title": s.doc.title,
        "blocks": blocks,
        "selection": s.sel,
        "selectedText": s.selected_text(),
        "words": s.doc.word_count(),
        "dirty": s.dirty,
        "path": s.path,
        "undo": s.undo_labels(),
    }))
}

fn set_text(s: &mut Session, v: &Value) -> CmdResult {
    s.doc.set_text(p::req_str(v, "text")?)?;
    s.sel = Selection::caret(s.doc.end());
    Ok(json!({"blocks": s.doc.blocks.len()}))
}

fn set_title(s: &mut Session, v: &Value) -> CmdResult {
    let t = p::req_str(v, "title")?;
    if t.chars().count() > 1000 {
        return Err(CmdError::Params("`title` is limited to 1000 characters".into()));
    }
    s.doc.title = t.to_string();
    Ok(json!({"title": t}))
}
