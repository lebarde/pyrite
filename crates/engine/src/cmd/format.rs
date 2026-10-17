//! Inline formatting and paragraph kinds. Behaviour follows docs/behavior-parity.md: inline
//! styles insert Markdown markers (`**bold**`, `*italic*`, `==highlight==`…) around the
//! selection, like Obsidian; reapplying the style on wrapped text removes the markers.

use pyrite_model::{BlockKind, Pos};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.bold", "Bold", "Home › Font", bold)
            .key("Mod+B")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.italic", "Italic", "Home › Font", italic)
            .key("Mod+I")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.strikethrough", "Strikethrough", "Home › Font", strikethrough)
            .key("Mod+Shift+X")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.highlight", "Highlight", "Home › Font", highlight)
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.code", "Inline Code", "Home › Font", code)
            .key("Mod+Shift+`")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.heading", "Heading", "Home › Styles", heading)
            .params(r#"{"level": 0 | 1 | 2 | "quote"}"#)
            .example(r#"{"level": 1}"#),
        CommandSpec::new("format.state", "Formatting State", "Agents", state).pure(),
    ]
}

/// The exact Markdown markers of each inline style.
const BOLD: (bool, &str, &str) = (true, "**", "**");
const ITALIC: (bool, &str, &str) = (false, "*", "*");
const STRIKETHROUGH: (bool, &str, &str) = (true, "~~", "~~");
const HIGHLIGHT: (bool, &str, &str) = (true, "==", "==");
const CODE: (bool, &str, &str) = (false, "`", "`");

fn label_of(open: &str) -> &'static str {
    match open {
        "**" => "bold",
        "*" => "italic",
        "==" => "highlight",
        "~~" => "strikethrough",
        "`" => "code",
        _ => "inline",
    }
}

/// Positions of every non-overlapping occurrence of `marker`, in order.
fn marker_positions(text: &str, marker: &str) -> Vec<usize> {
    let mut at = Vec::new();
    if marker.is_empty() {
        return at;
    }
    let mut from = 0usize;
    while let Some(i) = text.get(from..).and_then(|t| t.find(marker)) {
        at.push(from.saturating_add(i));
        from = from.saturating_add(i).saturating_add(marker.len());
    }
    at
}

/// The outermost `marker … marker` pair that fully contains `a..b`, if any.
fn enclosing_pair(text: &str, a: usize, b: usize, marker: &str) -> Option<(usize, usize)> {
    let marks = marker_positions(text, marker);
    let n = marks.len();
    for i in 0..n.saturating_sub(1) {
        let open = *marks.get(i)?;
        let close = *marks.get(i + 1)?;
        if open <= a && close >= b && (i == 0 || i + 2 == n) {
            return Some((open, close));
        }
    }
    None
}

/// Whether the selection's content is exactly `marker content marker`.
fn wrapped_exact(text: &str, a: usize, b: usize, marker: &str) -> bool {
    let inner = match text.get(a..b) {
        Some(t) => t,
        None => return false,
    };
    inner.len() >= marker.len().saturating_mul(2) && inner.starts_with(marker) && inner.ends_with(marker)
}

fn wrap(s: &mut Session, bold_first: bool, open: &str, close: &str, value: bool) -> CmdResult {
    let (a, b) = s.sel.ordered();
    if a.block != b.block {
        return Err(CmdError::Params("inline formatting works inside one paragraph".into()));
    }
    let text = s.doc.block(a.block).map(|blk| blk.text.clone()).unwrap_or_default();
    if !text.is_char_boundary(a.off) || !text.is_char_boundary(b.off) {
        return Err(CmdError::Params("the selection is inside a character".into()));
    }

    if value {
        if a == b {
            // Empty selection: insert the markers, the caret goes between them.
            s.doc.insert_text(a, &format!("{open}{close}"))?;
            s.sel = Selection::caret(Pos::new(a.block, a.off.saturating_add(open.len())));
            return Ok(json!({"formatted": label_of(open), "value": true}));
        }
        // Wrap from the deepest style outwards: `**bold *and italic***`.
        let (lo, hi) = if bold_first {
            enclosing_pair(&text, a.off, b.off, close)
                .map_or((a.off, b.off), |(o, c)| (o, c.saturating_add(close.len())))
        } else {
            enclosing_pair(&text, a.off, b.off, open).map_or((a.off, b.off), |(o, c)| (o, c.saturating_add(open.len())))
        };
        s.doc.insert_text(Pos::new(a.block, lo), open)?;
        s.doc.insert_text(Pos::new(b.block, hi.saturating_add(open.len())), close)?;
        // Obsidian keeps the selection on the content, markers included: typing replaces them.
        let end = hi.saturating_add(open.len()).saturating_add(close.len());
        s.sel = Selection { anchor: Pos::new(a.block, lo), focus: Pos::new(b.block, end) };
        return Ok(json!({"formatted": label_of(open), "value": true}));
    }

    // Unwrap: the selection must cover a whole pair (its own markers, or an enclosing one).
    let exact = wrapped_exact(&text, a.off, b.off, open);
    let outer = enclosing_pair(&text, a.off, b.off, open).filter(|(o, _)| *o == a.off);
    let (open_at, close_at) = match (exact, outer) {
        (true, _) => (a.off, b.off.saturating_sub(open.len())),
        (_, Some((o, c))) if o == a.off && c >= b.off => (o, c),
        _ => return Err(CmdError::Disabled("the selection is not formatted".into())),
    };
    let content = open_at.saturating_add(open.len());
    // Delete the closing marker first, then the opening one: each delete shifts only the
    // offsets to its right, so the final selection is (content, close_at - open.len()).
    s.doc.delete_range(Pos::new(a.block, close_at), Pos::new(a.block, close_at.saturating_add(close.len())))?;
    s.doc.delete_range(Pos::new(a.block, open_at), Pos::new(a.block, content))?;
    let start = open_at;
    let end = close_at.saturating_sub(open.len());
    s.sel = Selection { anchor: Pos::new(a.block, start), focus: Pos::new(a.block, end) };
    Ok(json!({"formatted": label_of(open), "value": false}))
}

fn toggle(s: &mut Session, v: &Value, style: (bool, &str, &str)) -> CmdResult {
    let (bold_first, open, close) = style;
    let (a, b) = s.sel.ordered();
    if a.block != b.block {
        return Err(CmdError::Params("inline formatting works inside one paragraph".into()));
    }
    let text = s.doc.block(a.block).map(|blk| blk.text.clone()).unwrap_or_default();
    let wrapped = wrapped_exact(&text, a.off, b.off, open);
    let value = p::bool(v, "value").unwrap_or(!wrapped);
    wrap(s, bold_first, open, close, value)
}

fn bold(s: &mut Session, v: &Value) -> CmdResult {
    toggle(s, v, BOLD)
}

fn italic(s: &mut Session, v: &Value) -> CmdResult {
    toggle(s, v, ITALIC)
}

fn strikethrough(s: &mut Session, v: &Value) -> CmdResult {
    toggle(s, v, STRIKETHROUGH)
}

fn highlight(s: &mut Session, v: &Value) -> CmdResult {
    toggle(s, v, HIGHLIGHT)
}

fn code(s: &mut Session, v: &Value) -> CmdResult {
    toggle(s, v, CODE)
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
    // Only the paragraphs the selection touches change kind (Obsidian: Select All + Heading).
    s.doc.update_blocks(a, b, |blk| blk.kind = kind)?;
    Ok(json!({"kind": kind}))
}

fn state(s: &mut Session, _: &Value) -> CmdResult {
    let caret = s.sel.focus;
    let text = s.doc.block(caret.block).map(|blk| blk.text.as_str()).unwrap_or("");
    let (a, b) = s.sel.ordered();
    Ok(json!({
        "kind": s.doc.block(caret.block).map_or(BlockKind::Normal, |blk| blk.kind),
        "bold": enclosing_pair(text, a.off, b.off, "**").is_some(),
        "italic": enclosing_pair(text, a.off, b.off, "*").is_some(),
        "strikethrough": enclosing_pair(text, a.off, b.off, "~~").is_some(),
        "highlight": enclosing_pair(text, a.off, b.off, "==").is_some(),
        "code": enclosing_pair(text, a.off, b.off, "`").is_some(),
    }))
}
