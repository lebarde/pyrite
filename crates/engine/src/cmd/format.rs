//! Inline formatting and paragraph kinds. Behaviour follows docs/behavior-parity.md: inline
//! styles insert Markdown markers (`**bold**`, `*italic*`, `==highlight==`…) around the
//! selection, like Obsidian; reapplying the style on wrapped text removes the markers.
//! Block commands (heading, quote, lists, code block) change the kind of every paragraph the
//! selection touches; a list command toggles: applying it again to paragraphs that are all of
//! that kind removes it.

use std::sync::Arc;

use pyrite_model::{Block, BlockKind, Pos};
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
            .params(r#"{"level": 0 | 1..6 | "quote"}"#)
            .example(r#"{"level": 1}"#),
        CommandSpec::new("format.blockquote", "Quote", "Home › Styles", blockquote)
            .key("Mod+Shift+'")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.codeBlock", "Code Block", "Home › Styles", code_block)
            .key("Mod+Shift+C")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.bulletList", "Bulleted List", "Home › Insert", bullet_list)
            .key("Mod+Shift+8")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.numberedList", "Numbered List", "Home › Insert", numbered_list)
            .key("Mod+Shift+7")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.taskList", "To-do List", "Home › Insert", task_list)
            .key("Mod+Shift+9")
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.toggleTask", "Toggle Checkable Item", "Home › Editing", toggle_task)
            .key("Mod+Shift+Enter")
            .when(|s| if caret_is_a_task(s) { None } else { Some("the caret is not on a to-do list item") })
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{}"#),
        CommandSpec::new("format.toggleFold", "Toggle Fold", "View › Folding", toggle_fold)
            .key("Mod+Up")
            .params(r#"{"value"?: bool (default: toggle), "block"?: usize}"#)
            .example(r#"{}"#),
        CommandSpec::new("format.foldAll", "Fold All", "View › Folding", fold_all).params(r#"{}"#).example(r#"{}"#),
        CommandSpec::new("format.unfoldAll", "Unfold All", "View › Folding", unfold_all)
            .params(r#"{}"#)
            .example(r#"{}"#),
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
            Some(3) => BlockKind::Heading3,
            Some(4) => BlockKind::Heading4,
            Some(5) => BlockKind::Heading5,
            Some(6) => BlockKind::Heading6,
            _ => return Err(CmdError::Params("`level` is 0 to 6 or \"quote\"".into())),
        },
        None => return Err(CmdError::Params("`level` is required".into())),
    };
    let (a, b) = s.sel.ordered();
    // Only the paragraphs the selection touches change kind (Obsidian: Select All + Heading).
    s.doc.update_blocks(a, b, |blk| blk.kind = kind)?;
    Ok(json!({"kind": kind}))
}

/// The exact Markdown prefix of each block kind (`None`: no line prefix, a code fence).
fn block_prefix(kind: BlockKind) -> Option<&'static str> {
    Some(match kind {
        BlockKind::Normal => "",
        BlockKind::Heading1 => "# ",
        BlockKind::Heading2 => "## ",
        BlockKind::Heading3 => "### ",
        BlockKind::Heading4 => "#### ",
        BlockKind::Heading5 => "##### ",
        BlockKind::Heading6 => "###### ",
        BlockKind::Quote => "> ",
        BlockKind::ListBullet => "- ",
        BlockKind::ListNumbered => "1. ",
        BlockKind::ListTask { checked: false } => "- [ ] ",
        BlockKind::ListTask { checked: true } => "- [x] ",
        BlockKind::CodeBlock => return None,
    })
}

fn detect_prefix(text: &str) -> Option<(&'static str, BlockKind)> {
    if text.starts_with("- [ ] ") {
        Some(("- [ ] ", BlockKind::ListTask { checked: false }))
    } else if text.starts_with("- [x] ") || text.starts_with("- [X] ") {
        Some(("- [x] ", BlockKind::ListTask { checked: true }))
    } else if text.starts_with("- ") {
        Some(("- ", BlockKind::ListBullet))
    } else if text.starts_with("* ") {
        Some(("* ", BlockKind::ListBullet))
    } else if text.starts_with("> ") {
        Some(("> ", BlockKind::Quote))
    } else if text.starts_with("1. ") {
        Some(("1. ", BlockKind::ListNumbered))
    } else if text.starts_with("###### ") {
        Some(("###### ", BlockKind::Heading6))
    } else if text.starts_with("##### ") {
        Some(("##### ", BlockKind::Heading5))
    } else if text.starts_with("#### ") {
        Some(("#### ", BlockKind::Heading4))
    } else if text.starts_with("### ") {
        Some(("### ", BlockKind::Heading3))
    } else if text.starts_with("## ") {
        Some(("## ", BlockKind::Heading2))
    } else if text.starts_with("# ") {
        Some(("# ", BlockKind::Heading1))
    } else {
        None
    }
}

fn effective_kind(blk: &Block) -> BlockKind {
    if let Some((_, k)) = detect_prefix(&blk.text) { k } else { blk.kind }
}

/// The paragraph's content: the text minus its kind's prefix.
fn content_of(blk: &Block) -> &str {
    if let Some((p, _)) = detect_prefix(&blk.text) {
        blk.text.get(p.len()..).unwrap_or(&blk.text)
    } else if let Some(p) = block_prefix(blk.kind) {
        if blk.text.starts_with(p) { blk.text.get(p.len()..).unwrap_or(&blk.text) } else { &blk.text }
    } else {
        &blk.text
    }
}

/// The whole Markdown line of `kind` with its content.
fn prefixed(kind: BlockKind, content: &str) -> String {
    match block_prefix(kind) {
        Some(p) => format!("{p}{content}"),
        None => content.to_string(),
    }
}

/// `true` when every touched block is already exactly one of `candidates` (toggle off).
fn all_of(s: &Session, lo: usize, hi: usize, candidates: &[BlockKind]) -> bool {
    let first = match s.doc.block(lo) {
        Some(b) => {
            let k = effective_kind(b);
            if candidates.contains(&k) {
                k
            } else {
                return false;
            }
        }
        _ => return false,
    };
    (lo.saturating_add(1)..=hi).all(|i| s.doc.block(i).is_some_and(|b| effective_kind(b) == first))
}

/// Turn every touched paragraph into `kind`: strip the prefix of its current kind, add the new
/// one. Offsets are block-local and never move: a bound inside a paragraph keeps pointing at the
/// same characters (Obsidian: Select All + Bulleted List keeps the selection on the words).
fn set_block_kind(s: &mut Session, lo: usize, hi: usize, kind: BlockKind) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let is_backward = s.sel.anchor > s.sel.focus;

    // Validate the whole range before touching the document: a failed command changes nothing.
    let mut new_texts: Vec<String> = Vec::with_capacity(hi.saturating_sub(lo).saturating_add(1));
    let mut old_prefixes: Vec<&'static str> = Vec::with_capacity(new_texts.capacity());

    for i in lo..=hi {
        let blk = s.doc.block(i).ok_or_else(|| CmdError::Params("the selection is outside the document".into()))?;
        if blk.kind == BlockKind::CodeBlock && blk.text.starts_with("```") {
            return Err(CmdError::Params("the selection touches a code block".into()));
        }
        let old_p = detect_prefix(&blk.text).map(|(p, _)| p).unwrap_or("");
        old_prefixes.push(old_p);
        let content = content_of(blk);
        let new_text = prefixed(kind, content);
        new_texts.push(new_text);
    }

    let new_p = block_prefix(kind).unwrap_or("");

    for (i, new_text) in (lo..=hi).zip(new_texts) {
        s.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |blk| {
            blk.text = new_text.clone();
            blk.kind = kind;
        })?;
    }

    let old_lo_p = old_prefixes.first().copied().unwrap_or("");
    let old_hi_p = old_prefixes.last().copied().unwrap_or("");

    let whole_start = a.off == 0;
    let new_a_off = if whole_start {
        0
    } else if a.off >= old_lo_p.len() {
        a.off.saturating_sub(old_lo_p.len()).saturating_add(new_p.len())
    } else {
        new_p.len()
    };

    let hi_len = s.doc.block(hi).map_or(0, |blk| blk.text.len());
    let new_b_off = if b.off >= old_hi_p.len() {
        b.off.saturating_sub(old_hi_p.len()).saturating_add(new_p.len()).min(hi_len)
    } else {
        new_p.len().min(hi_len)
    };

    let new_a = Pos::new(a.block, new_a_off);
    let new_b = Pos::new(b.block, new_b_off);

    s.sel =
        if is_backward { Selection { anchor: new_b, focus: new_a } } else { Selection { anchor: new_a, focus: new_b } };

    Ok(json!({"kind": kind}))
}

fn block_toggle(s: &mut Session, v: &Value, on: BlockKind) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    let target = match p::bool(v, "value") {
        Some(true) => on,
        Some(false) => BlockKind::Normal,
        None if all_of(s, lo, hi, &[on]) => BlockKind::Normal,
        None => on,
    };
    set_block_kind(s, lo, hi, target)
}

fn caret_is_a_task(s: &Session) -> bool {
    matches!(s.doc.block(s.sel.focus.block).map(effective_kind), Some(BlockKind::ListTask { .. }))
}

fn blockquote(s: &mut Session, v: &Value) -> CmdResult {
    block_toggle(s, v, BlockKind::Quote)
}

fn bullet_list(s: &mut Session, v: &Value) -> CmdResult {
    block_toggle(s, v, BlockKind::ListBullet)
}

fn numbered_list(s: &mut Session, v: &Value) -> CmdResult {
    block_toggle(s, v, BlockKind::ListNumbered)
}

fn task_list(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    let is_task = |k: BlockKind| matches!(k, BlockKind::ListTask { .. });
    let all_tasks = (lo..=hi).all(|i| s.doc.block(i).is_some_and(|blk| is_task(effective_kind(blk))));
    let target = match p::bool(v, "value") {
        Some(true) => BlockKind::ListTask { checked: false },
        Some(false) => BlockKind::Normal,
        None if all_tasks => BlockKind::Normal,
        None => BlockKind::ListTask { checked: false },
    };
    set_block_kind(s, lo, hi, target)
}

/// Flip the checkbox of every to-do item the selection touches (`- [ ]` and `- [x]` are the
/// same length, so offsets never move).
fn flip_tasks(s: &mut Session, lo: usize, hi: usize) -> CmdResult {
    let flags: Vec<Option<bool>> = (0..=hi)
        .map(|i| match s.doc.block(i) {
            Some(b) => match effective_kind(b) {
                BlockKind::ListTask { checked } => Some(checked),
                _ => None,
            },
            None => None,
        })
        .collect();
    let mut touched = 0usize;
    for i in lo..=hi {
        let Some(checked) = flags.get(i).copied().flatten() else { continue };
        let kind = BlockKind::ListTask { checked: !checked };
        set_block_kind(s, i, i, kind)?;
        touched = touched.saturating_add(1);
    }
    if touched == 0 {
        return Err(CmdError::Disabled("the selection touches no to-do list item".into()));
    }
    Ok(json!({"toggled": touched}))
}

fn toggle_task(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    match p::bool(v, "value") {
        Some(checked) => {
            let kind = BlockKind::ListTask { checked };
            // Only the to-do items are touched; other paragraphs keep their kind.
            let kinds: Vec<BlockKind> =
                (lo..=hi).map(|i| s.doc.block(i).map_or(BlockKind::Normal, effective_kind)).collect();
            let mut touched = 0usize;
            for (idx, i) in (lo..=hi).enumerate() {
                if matches!(kinds.get(idx), Some(BlockKind::ListTask { .. })) {
                    set_block_kind(s, i, i, kind)?;
                    touched = touched.saturating_add(1);
                }
            }
            if touched == 0 {
                return Err(CmdError::Disabled("the selection touches no to-do list item".into()));
            }
            Ok(json!({"toggled": touched, "value": checked}))
        }
        None => flip_tasks(s, lo, hi),
    }
}

/// A code block is a run of `CodeBlock` paragraphs delimited by ``` fences: fences outside the
/// selection, content inside. Toggle off removes the fences delimiting the touched range and
/// returns its paragraphs to Normal.
fn code_block(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    let n = s.doc.blocks.len();
    let is_fence =
        |i: usize| s.doc.block(i).is_some_and(|blk| blk.kind == BlockKind::CodeBlock && blk.text.starts_with("```"));
    let starts_open = lo > 0 && is_fence(lo.saturating_sub(1));
    let ends_closed = hi.saturating_add(1) < n && is_fence(hi.saturating_add(1));

    let all_code = (lo..=hi).all(|i| s.doc.block(i).is_some_and(|blk| blk.kind == BlockKind::CodeBlock));
    let is_currently_fenced = all_code && (starts_open || ends_closed);
    let value = p::bool(v, "value").unwrap_or(!is_currently_fenced);

    if !value {
        if !is_currently_fenced {
            return Err(CmdError::Disabled("the selection is not inside a code block".into()));
        }
        let splice_start = if starts_open { lo.saturating_sub(1) } else { lo };
        let splice_end = if ends_closed { hi.saturating_add(2).min(n) } else { hi.saturating_add(1).min(n) };

        let mut new: Vec<Arc<Block>> = Vec::new();
        for i in lo..=hi {
            if let Some(blk) = s.doc.block(i)
                && !is_fence(i)
            {
                new.push(Arc::new(Block::with_kind(content_of(blk), BlockKind::Normal)));
            }
        }
        let new_count = new.len();
        s.doc.blocks.splice(splice_start..splice_end, new);
        s.doc.ensure_nonempty();

        let sel_end_block = splice_start.saturating_add(new_count.saturating_sub(1));
        let last_len = s.doc.block(sel_end_block).map_or(0, |blk| blk.text.len());
        s.sel = Selection { anchor: Pos::new(splice_start, 0), focus: Pos::new(sel_end_block, last_len) };
        return Ok(json!({"kind": BlockKind::Normal, "value": false}));
    }

    let mut new: Vec<Arc<Block>> = Vec::new();
    if !starts_open {
        new.push(Arc::new(Block::with_kind("```", BlockKind::CodeBlock)));
    }
    for i in lo..=hi {
        match s.doc.block(i) {
            Some(blk) => new.push(Arc::new(Block::with_kind(content_of(blk), BlockKind::CodeBlock))),
            None => return Err(CmdError::Params("the selection is outside the document".into())),
        }
    }
    if !ends_closed {
        new.push(Arc::new(Block::with_kind("```", BlockKind::CodeBlock)));
    }

    let content_first = if starts_open { lo } else { lo.saturating_add(1) };
    let content_last = content_first.saturating_add(hi.saturating_sub(lo));
    let end = hi.saturating_add(1).min(n);
    s.doc.blocks.splice(lo..end, new);
    s.doc.ensure_nonempty();
    let last = s.doc.blocks.len().saturating_sub(1).min(content_last);
    let last_len = s.doc.block(last).map_or(0, |blk| blk.text.len());
    s.sel = Selection { anchor: Pos::new(content_first, 0), focus: Pos::new(last, last_len) };
    Ok(json!({"kind": BlockKind::CodeBlock, "value": true}))
}

fn toggle_fold(s: &mut Session, v: &Value) -> CmdResult {
    let target_block = match p::usize(v, "block") {
        Some(i) => i,
        None => {
            // Find current heading block or nearest preceding heading
            let current = s.sel.focus.block;
            let mut found = None;
            for i in (0..=current).rev() {
                if let Some(blk) = s.doc.block(i)
                    && effective_kind(blk).heading_level().is_some()
                {
                    found = Some(i);
                    break;
                }
            }
            match found {
                Some(i) => i,
                None => return Err(CmdError::Disabled("no heading found at or before caret".into())),
            }
        }
    };

    let blk = s.doc.block(target_block).ok_or_else(|| CmdError::Params("block index out of bounds".into()))?;
    if effective_kind(blk).heading_level().is_none() {
        return Err(CmdError::Disabled("block is not a heading".into()));
    }

    let current_folded = blk.folded;
    let new_val = p::bool(v, "value").unwrap_or(!current_folded);

    s.doc.update_blocks(Pos::new(target_block, 0), Pos::new(target_block, 0), |b| {
        b.folded = new_val;
    })?;

    Ok(json!({"block": target_block, "folded": new_val}))
}

fn fold_all(s: &mut Session, _: &Value) -> CmdResult {
    let mut folded_count = 0usize;
    for i in 0..s.doc.blocks.len() {
        if let Some(blk) = s.doc.block(i)
            && effective_kind(blk).heading_level().is_some()
        {
            s.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |b| {
                b.folded = true;
            })?;
            folded_count = folded_count.saturating_add(1);
        }
    }
    Ok(json!({"folded": folded_count}))
}

fn unfold_all(s: &mut Session, _: &Value) -> CmdResult {
    let mut unfolded_count = 0usize;
    for i in 0..s.doc.blocks.len() {
        if let Some(blk) = s.doc.block(i)
            && effective_kind(blk).heading_level().is_some()
        {
            s.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |b| {
                b.folded = false;
            })?;
            unfolded_count = unfolded_count.saturating_add(1);
        }
    }
    Ok(json!({"unfolded": unfolded_count}))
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
