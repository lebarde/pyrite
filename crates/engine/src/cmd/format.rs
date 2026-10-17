//! Character and paragraph formatting.

use pyrite_model::BlockKind;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.bold", "Bold", "Home › Font", bold)
            .key("Mod+B")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.heading", "Heading", "Home › Styles", heading)
            .params(r#"{"level": 0 | 1 | 2 | "quote"}"#)
            .example(r#"{"level": 1}"#),
        CommandSpec::new("format.state", "Formatting State", "Agents", state).pure(),
    ]
}

fn bold(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let current = s.doc.block(a.block).is_some_and(|x| x.bold);
    let value = p::bool(v, "value").unwrap_or(!current);
    s.doc.update_blocks(a, b, |blk| blk.bold = value)?;
    Ok(json!({"bold": value}))
}

fn heading(s: &mut Session, v: &Value) -> CmdResult {
    let kind = match v.get("level") {
        Some(Value::String(q)) if q == "quote" => BlockKind::Quote,
        Some(l) => match l.as_u64() {
            Some(0) => BlockKind::Normal,
            Some(1) => BlockKind::Heading1,
            Some(2) => BlockKind::Heading2,
            _ => return Err(CmdError::Params("`level` is 0, 1, 2 or \"quote\"".into())),
        },
        None => return Err(CmdError::Params("`level` is required".into())),
    };
    let (a, b) = s.sel.ordered();
    s.doc.update_blocks(a, b, |blk| blk.kind = kind)?;
    Ok(json!({"kind": kind}))
}

fn state(s: &mut Session, _: &Value) -> CmdResult {
    let b = s.doc.block(s.sel.focus.block).cloned().unwrap_or_default();
    Ok(json!({"bold": b.bold, "kind": b.kind}))
}
