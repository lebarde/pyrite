//! Caret movement and selection. Pure: they never change the document.

use serde_json::{Value, json};

use crate::cmd::parse_pos;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    let ext = r#"{"extend"?: bool}"#;
    vec![
        CommandSpec::new("caret.left", "Move Left", "Keyboard", left).key("Left").params(ext).pure(),
        CommandSpec::new("caret.right", "Move Right", "Keyboard", right).key("Right").params(ext).pure(),
        CommandSpec::new("caret.up", "Move Up", "Keyboard", up).key("Up").params(ext).pure(),
        CommandSpec::new("caret.down", "Move Down", "Keyboard", down).key("Down").params(ext).pure(),
        CommandSpec::new("caret.lineStart", "Start of Paragraph", "Keyboard", home).key("Home").params(ext).pure(),
        CommandSpec::new("caret.lineEnd", "End of Paragraph", "Keyboard", end).key("End").params(ext).pure(),
        CommandSpec::new("caret.docStart", "Start of Document", "Keyboard", doc_start)
            .key("Mod+Home")
            .params(ext)
            .pure(),
        CommandSpec::new("caret.docEnd", "End of Document", "Keyboard", doc_end).key("Mod+End").params(ext).pure(),
        CommandSpec::new("select.all", "Select All", "Edit › Selection", all).key("Mod+A").pure(),
        CommandSpec::new("select.set", "Set Selection", "Agents", set)
            .params(r#"{"anchor": {"block": n, "off": n}, "focus"?: {"block": n, "off": n}}"#)
            .example(r#"{"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 4}}"#)
            .pure(),
        CommandSpec::new("select.text", "Select Text", "Agents", select_text)
            .params(r#"{"text": string, "occurrence"?: n (1-based)}"#)
            .example(r#"{"text": "command"}"#)
            .pure(),
    ]
}

fn place(s: &mut Session, v: &Value, to: pyrite_model::Pos) -> CmdResult {
    let extend = p::bool(v, "extend").unwrap_or(false);
    s.sel = if extend { Selection { anchor: s.sel.anchor, focus: to } } else { Selection::caret(to) };
    Ok(json!({"selection": s.sel}))
}

fn left(s: &mut Session, v: &Value) -> CmdResult {
    let to = if !s.sel.is_collapsed() && !p::bool(v, "extend").unwrap_or(false) {
        s.sel.ordered().0
    } else {
        s.doc.prev(s.sel.focus).unwrap_or(s.sel.focus)
    };
    place(s, v, to)
}

fn right(s: &mut Session, v: &Value) -> CmdResult {
    let to = if !s.sel.is_collapsed() && !p::bool(v, "extend").unwrap_or(false) {
        s.sel.ordered().1
    } else {
        s.doc.next(s.sel.focus).unwrap_or(s.sel.focus)
    };
    place(s, v, to)
}

/// The same character column one paragraph up or down (clamped to its length). The desktop
/// editor moves by *visual* rows instead, from its layout, through `select.set`.
fn vertical(s: &mut Session, v: &Value, down: bool) -> CmdResult {
    let f = s.sel.focus;
    let target = if down { f.block.checked_add(1).filter(|b| *b < s.doc.blocks.len()) } else { f.block.checked_sub(1) };
    let to = match target {
        None if down => s.doc.end(),
        None => s.doc.start(),
        Some(b) => {
            let column = s.doc.block(f.block).and_then(|x| x.text.get(..f.off)).map_or(0, |t| t.chars().count());
            let text = s.doc.block(b).map_or("", |x| x.text.as_str());
            let off = text.char_indices().nth(column).map_or(text.len(), |(i, _)| i);
            pyrite_model::Pos::new(b, off)
        }
    };
    place(s, v, to)
}

fn up(s: &mut Session, v: &Value) -> CmdResult {
    vertical(s, v, false)
}

fn down(s: &mut Session, v: &Value) -> CmdResult {
    vertical(s, v, true)
}

fn home(s: &mut Session, v: &Value) -> CmdResult {
    let to = pyrite_model::Pos::new(s.sel.focus.block, 0);
    place(s, v, to)
}

fn end(s: &mut Session, v: &Value) -> CmdResult {
    let b = s.sel.focus.block;
    let to = pyrite_model::Pos::new(b, s.doc.block(b).map_or(0, |x| x.text.len()));
    place(s, v, to)
}

fn doc_start(s: &mut Session, v: &Value) -> CmdResult {
    let to = s.doc.start();
    place(s, v, to)
}

fn doc_end(s: &mut Session, v: &Value) -> CmdResult {
    let to = s.doc.end();
    place(s, v, to)
}

fn all(s: &mut Session, _: &Value) -> CmdResult {
    s.sel = Selection { anchor: s.doc.start(), focus: s.doc.end() };
    Ok(json!({"selection": s.sel}))
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let anchor = parse_pos(s, v.get("anchor"))?.ok_or_else(|| CmdError::Params("`anchor` is required".into()))?;
    let focus = parse_pos(s, v.get("focus"))?.unwrap_or(anchor);
    s.sel = Selection { anchor, focus };
    Ok(json!({"selection": s.sel}))
}

fn select_text(s: &mut Session, v: &Value) -> CmdResult {
    let needle = p::req_str(v, "text")?;
    if needle.is_empty() || needle.contains('\n') {
        return Err(CmdError::Params("`text` must be non-empty and on one line".into()));
    }
    let wanted = p::usize(v, "occurrence").unwrap_or(1).max(1);
    let mut seen = 0usize;
    for (i, b) in s.doc.blocks.iter().enumerate() {
        for (off, _) in b.text.match_indices(needle) {
            seen += 1;
            if seen == wanted {
                let a = pyrite_model::Pos::new(i, off);
                let f = pyrite_model::Pos::new(i, off + needle.len());
                s.sel = Selection { anchor: a, focus: f };
                return Ok(json!({"selection": s.sel}));
            }
        }
    }
    Err(CmdError::Failed(format!(
        "`{}` found {seen} time(s), not {wanted}",
        needle.chars().take(40).collect::<String>()
    )))
}
