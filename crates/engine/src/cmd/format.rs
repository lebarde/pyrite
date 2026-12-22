//! Inline formatting and paragraph kinds. Behaviour follows docs/behavior-parity.md: inline
//! styles insert Markdown markers (`**bold**`, `*italic*`, `==highlight==`…) around the
//! selection, like Obsidian; reapplying the style on wrapped text removes the markers.
//! Block commands (heading, quote, lists, code block) change the kind of every paragraph the
//! selection touches; a list command toggles: applying it again to paragraphs that are all of
//! that kind removes it.

use std::sync::Arc;

use pyrite_model::{Block, BlockKind, Pos, line};
use serde_json::{Value, json};

use crate::params::{NoParams, Schema, Toggle};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

/// A heading level: 0 (a paragraph), 1 to 6, or "quote".
#[derive(Debug, Clone, Copy)]
pub struct Level(BlockKind);

impl<'de> serde::Deserialize<'de> for Level {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let kind = match Value::deserialize(d)? {
            Value::String(q) if q == "quote" => BlockKind::Quote,
            l => match l.as_u64() {
                Some(0) => BlockKind::Normal,
                Some(1) => BlockKind::Heading1,
                Some(2) => BlockKind::Heading2,
                Some(3) => BlockKind::Heading3,
                Some(4) => BlockKind::Heading4,
                Some(5) => BlockKind::Heading5,
                Some(6) => BlockKind::Heading6,
                _ => return Err(serde::de::Error::custom("`level` is 0 to 6 or \"quote\"")),
            },
        };
        Ok(Level(kind))
    }
}

impl Schema for Level {
    fn schema() -> Value {
        json!({"anyOf": [{"type": "integer", "minimum": 0, "maximum": 6}, {"const": "quote"}]})
    }
}

params! {
    pub struct Heading {
        /// 0: a paragraph again.
        level: Level,
    }
}

params! {
    pub struct CalloutFold {
        /// A line of the callout (default: the caret's).
        block: Option<usize>,
        /// Folded (default: toggle).
        value: Option<bool>,
    }
}

params! {
    pub struct BlockToggle {
        /// On or off (default: toggle).
        value: Option<bool>,
        /// That block only, from 0; the selection stays (default: the caret's).
        block: Option<usize>,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.bold", "Bold", "Home › Font", bold)
            .at_each_cursor()
            .key("Mod+B")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.italic", "Italic", "Home › Font", italic)
            .at_each_cursor()
            .key("Mod+I")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.strikethrough", "Strikethrough", "Home › Font", strikethrough)
            .at_each_cursor()
            .key("Mod+Shift+X")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.highlight", "Highlight", "Home › Font", highlight)
            .at_each_cursor()
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.code", "Inline Code", "Home › Font", code)
            .at_each_cursor()
            .key("Mod+Shift+`")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.inlineMath", "Inline Math", "Home › Font", inline_math)
            .at_each_cursor()
            .key("Mod+Shift+M")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.heading", "Heading", "Home › Styles", heading).example(r#"{"level": 1}"#),
        CommandSpec::new("format.blockquote", "Quote", "Home › Styles", blockquote)
            .key("Mod+Shift+'")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.codeBlock", "Code Block", "Home › Styles", code_block)
            .key("Mod+Shift+C")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.bulletList", "Bulleted List", "Home › Insert", bullet_list)
            .key("Mod+Shift+8")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.numberedList", "Numbered List", "Home › Insert", numbered_list)
            .key("Mod+Shift+7")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.taskList", "To-do List", "Home › Insert", task_list)
            .key("Mod+Shift+9")
            .example(r#"{"value": true}"#),
        CommandSpec::new("format.toggleTask", "Toggle Checkable Item", "Home › Editing", toggle_task)
            .key("Mod+Shift+Enter"),
        CommandSpec::new("format.cycleList", "Cycle List Item", "Home › Insert", cycle_list)
            .note("a line becomes a list item, a list item a to-do, a to-do done, a done one a list item again")
            .key("Mod+Shift+0"),
        CommandSpec::new("format.toggleFold", "Toggle Fold", "View › Folding", toggle_fold),
        CommandSpec::new("format.foldMore", "Fold More", "View › Folding", fold_more)
            .note("folds the innermost open heading or list item around the caret: one level more at each press"),
        CommandSpec::new("format.foldLess", "Fold Less", "View › Folding", fold_less)
            .note("unfolds the outermost folded heading or list item around the caret"),
        CommandSpec::new("format.toggleCalloutFold", "Toggle Callout Fold", "View › Folding", toggle_callout_fold)
            .example(r#"{"block": 0}"#)
            .keeps_document(),
        CommandSpec::new("format.foldAll", "Fold All", "View › Folding", fold_all),
        CommandSpec::new("format.unfoldAll", "Unfold All", "View › Folding", unfold_all),
        CommandSpec::new("format.state", "Formatting State", "Agents", state).keeps_document(),
    ]
}

/// The exact Markdown markers of each inline style.
const BOLD: (bool, &str, &str) = (true, "**", "**");
const ITALIC: (bool, &str, &str) = (false, "*", "*");
const STRIKETHROUGH: (bool, &str, &str) = (true, "~~", "~~");
const HIGHLIGHT: (bool, &str, &str) = (true, "==", "==");
const CODE: (bool, &str, &str) = (false, "`", "`");
const MATH: (bool, &str, &str) = (false, "$", "$");

fn label_of(open: &str) -> &'static str {
    match open {
        "**" => "bold",
        "*" => "italic",
        "==" => "highlight",
        "~~" => "strikethrough",
        "`" => "code",
        "$" => "math",
        _ => "inline",
    }
}

/// A character of a word, for a style toggled at a caret: a letter, a digit or `_` (Obsidian
/// 1.15.1: `b_c` is one word, an apostrophe or a hyphen ends one).
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word the caret at `c` is in or against, as a byte range of `text`; none between spaces
/// or punctuation.
pub(super) fn word_at(text: &str, c: usize) -> Option<(usize, usize)> {
    let before = text.get(..c)?;
    let after = text.get(c..)?;
    let back: usize = before.chars().rev().take_while(|ch| is_word_char(*ch)).map(char::len_utf8).sum();
    let ahead: usize = after.chars().take_while(|ch| is_word_char(*ch)).map(char::len_utf8).sum();
    let (start, end) = (c.saturating_sub(back), c.saturating_add(ahead));
    (start < end).then_some((start, end))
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
pub(super) fn enclosing_pair(text: &str, a: usize, b: usize, marker: &str) -> Option<(usize, usize)> {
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
pub(super) fn wrapped_exact(text: &str, a: usize, b: usize, marker: &str) -> bool {
    let inner = match text.get(a..b) {
        Some(t) => t,
        None => return false,
    };
    inner.len() >= marker.len().saturating_mul(2) && inner.starts_with(marker) && inner.ends_with(marker)
}

fn wrap(s: &mut Session, bold_first: bool, open: &str, close: &str, value: bool) -> CmdResult {
    let (a, b) = s.tab.sel.ordered();
    if a.block != b.block {
        return Err(CmdError::Params("inline formatting works inside one paragraph".into()));
    }
    let text = s.tab.doc.block(a.block).map(|blk| blk.text.clone()).unwrap_or_default();
    if !text.is_char_boundary(a.off) || !text.is_char_boundary(b.off) {
        return Err(CmdError::Params("the selection is inside a character".into()));
    }

    if value {
        if a == b {
            // Empty selection: insert the markers, the caret goes between them.
            s.tab.doc.insert_text(a, &format!("{open}{close}"))?;
            s.tab.sel = Selection::caret(Pos::new(a.block, a.off.saturating_add(open.len())));
            return Ok(json!({"formatted": label_of(open), "value": true}));
        }
        // Wrap from the deepest style outwards: `**bold *and italic***`.
        let (lo, hi) = if bold_first {
            enclosing_pair(&text, a.off, b.off, close)
                .map_or((a.off, b.off), |(o, c)| (o, c.saturating_add(close.len())))
        } else {
            enclosing_pair(&text, a.off, b.off, open).map_or((a.off, b.off), |(o, c)| (o, c.saturating_add(open.len())))
        };
        s.tab.doc.insert_text(Pos::new(a.block, lo), open)?;
        s.tab.doc.insert_text(Pos::new(b.block, hi.saturating_add(open.len())), close)?;
        // Obsidian keeps the selection on the content, markers included: typing replaces them.
        let end = hi.saturating_add(open.len()).saturating_add(close.len());
        s.tab.sel = Selection { anchor: Pos::new(a.block, lo), focus: Pos::new(b.block, end) };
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
    s.tab.doc.delete_range(Pos::new(a.block, close_at), Pos::new(a.block, close_at.saturating_add(close.len())))?;
    s.tab.doc.delete_range(Pos::new(a.block, open_at), Pos::new(a.block, content))?;
    let start = open_at;
    let end = close_at.saturating_sub(open.len());
    s.tab.sel = Selection { anchor: Pos::new(a.block, start), focus: Pos::new(a.block, end) };
    Ok(json!({"formatted": label_of(open), "value": false}))
}

/// A style toggled at a caret (Obsidian 1.15.1, observed): inside formatted text it comes off,
/// at that text's end the caret steps out of it, in or against a word it wraps the word, and
/// elsewhere the markers go in with the caret between them.
fn toggle_at_caret(s: &mut Session, value: Option<bool>, style: (bool, &str, &str)) -> CmdResult {
    let (bold_first, open, close) = style;
    let caret = s.tab.sel.focus;
    let text = s.tab.doc.block(caret.block).map(|blk| blk.text.clone()).unwrap_or_default();
    if !text.is_char_boundary(caret.off) {
        return Err(CmdError::Params("the caret is inside a character".into()));
    }
    let label = label_of(open);
    let inside = enclosing_pair(&text, caret.off, caret.off, open)
        .filter(|(o, c)| o.saturating_add(open.len()) <= caret.off && caret.off <= *c);
    if let Some((open_at, close_at)) = inside {
        if value == Some(true) {
            return Ok(json!({"formatted": label, "value": true}));
        }
        if caret.off == close_at {
            // At the end of the formatted text: step over its closing marker, as typing would.
            s.tab.sel = Selection::caret(Pos::new(caret.block, close_at.saturating_add(close.len())));
            return Ok(json!({"formatted": label, "value": true}));
        }
        // The closing marker goes first: deleting it moves nothing on its left.
        s.tab.doc.delete_range(
            Pos::new(caret.block, close_at),
            Pos::new(caret.block, close_at.saturating_add(close.len())),
        )?;
        s.tab
            .doc
            .delete_range(Pos::new(caret.block, open_at), Pos::new(caret.block, open_at.saturating_add(open.len())))?;
        s.tab.sel = Selection::caret(Pos::new(caret.block, caret.off.saturating_sub(open.len())));
        return Ok(json!({"formatted": label, "value": false}));
    }
    if value == Some(false) {
        return Err(CmdError::Disabled("the caret is not in formatted text".into()));
    }
    let Some((start, end)) = word_at(&text, caret.off) else {
        return wrap(s, bold_first, open, close, true);
    };
    s.tab.doc.insert_text(Pos::new(caret.block, start), open)?;
    s.tab.doc.insert_text(Pos::new(caret.block, end.saturating_add(open.len())), close)?;
    // At the word's end the caret goes after the closing marker, else it stays on its letter.
    let off = if caret.off == end {
        end.saturating_add(open.len()).saturating_add(close.len())
    } else {
        caret.off.saturating_add(open.len())
    };
    s.tab.sel = Selection::caret(Pos::new(caret.block, off));
    Ok(json!({"formatted": label, "value": true}))
}

fn toggle(s: &mut Session, v: Toggle, style: (bool, &str, &str)) -> CmdResult {
    let (bold_first, open, close) = style;
    let (a, b) = s.tab.sel.ordered();
    if a == b {
        return toggle_at_caret(s, v.value, style);
    }
    if a.block != b.block {
        return Err(CmdError::Params("inline formatting works inside one paragraph".into()));
    }
    let text = s.tab.doc.block(a.block).map(|blk| blk.text.clone()).unwrap_or_default();
    let wrapped = wrapped_exact(&text, a.off, b.off, open);
    let value = v.value.unwrap_or(!wrapped);
    wrap(s, bold_first, open, close, value)
}

fn bold(s: &mut Session, v: Toggle) -> CmdResult {
    toggle(s, v, BOLD)
}

fn italic(s: &mut Session, v: Toggle) -> CmdResult {
    toggle(s, v, ITALIC)
}

fn strikethrough(s: &mut Session, v: Toggle) -> CmdResult {
    toggle(s, v, STRIKETHROUGH)
}

fn highlight(s: &mut Session, v: Toggle) -> CmdResult {
    toggle(s, v, HIGHLIGHT)
}

fn code(s: &mut Session, v: Toggle) -> CmdResult {
    toggle(s, v, CODE)
}

fn inline_math(s: &mut Session, v: Toggle) -> CmdResult {
    toggle(s, v, MATH)
}

fn heading(s: &mut Session, v: Heading) -> CmdResult {
    let kind = v.level.0;
    let (a, b) = s.tab.sel.ordered();
    // Only the paragraphs the selection touches change kind (Obsidian: Select All + Heading).
    set_block_kind(s, a.block, b.block, kind)
}

/// A line's prefix length and content, from the model's Markdown classification (indent,
/// `-`/`*`/`+` and `1.`/`1)` markers, checkboxes, heading hashes, quote marks).
fn prefix_len(blk: &Block) -> usize {
    blk.content_start()
}

/// The line of `kind` for `blk`'s content: a list keeps the line's indent (nesting); the
/// prefix is the canonical one (`- `, `1. `, `- [ ] `, `# `, `> `).
fn prefixed(kind: BlockKind, blk: &Block) -> String {
    let indent = blk.text.get(..line::classify(&blk.text).indent).unwrap_or("");
    let keep_indent = matches!(kind, BlockKind::ListBullet | BlockKind::ListNumbered | BlockKind::ListTask { .. });
    let prefix = line::canonical_prefix(kind).unwrap_or("");
    format!("{}{prefix}{}", if keep_indent { indent } else { "" }, blk.content())
}

/// `true` when every touched block is already exactly one of `candidates` (toggle off).
fn all_of(s: &Session, lo: usize, hi: usize, candidates: &[BlockKind]) -> bool {
    let first = match s.tab.doc.block(lo) {
        Some(b) => {
            let k = b.kind;
            if candidates.contains(&k) {
                k
            } else {
                return false;
            }
        }
        _ => return false,
    };
    (lo.saturating_add(1)..=hi).all(|i| s.tab.doc.block(i).is_some_and(|b| b.kind == first))
}

/// Turn every touched paragraph into `kind`: strip the prefix of its current kind, add the new
/// one. Offsets are block-local and never move: a bound inside a paragraph keeps pointing at the
/// same characters (Obsidian: Select All + Bulleted List keeps the selection on the words).
fn set_block_kind(s: &mut Session, lo: usize, hi: usize, kind: BlockKind) -> CmdResult {
    let (a, b) = s.tab.sel.ordered();
    let is_backward = s.tab.sel.anchor > s.tab.sel.focus;

    // Validate the whole range before touching the document: a failed command changes nothing.
    // Per line: (old prefix length, new prefix length, new text).
    let mut lines: Vec<(usize, usize, String)> = Vec::with_capacity(hi.saturating_sub(lo).saturating_add(1));
    for i in lo..=hi {
        let blk = s.tab.doc.block(i).ok_or_else(|| CmdError::Params("the selection is outside the document".into()))?;
        if blk.kind == BlockKind::CodeBlock {
            return Err(CmdError::Params("the selection touches a code block".into()));
        }
        let new_text = prefixed(kind, blk);
        let content_len = blk.text.len().saturating_sub(prefix_len(blk));
        lines.push((prefix_len(blk), new_text.len().saturating_sub(content_len), new_text));
    }
    let (old_lo_p, new_lo_p) = lines.first().map_or((0, 0), |l| (l.0, l.1));
    let (old_hi_p, new_hi_p) = lines.last().map_or((0, 0), |l| (l.0, l.1));

    for (i, (_, _, new_text)) in (lo..=hi).zip(lines) {
        s.tab.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |blk| {
            blk.text = new_text.clone();
            blk.kind = kind;
        })?;
    }

    let whole_start = a.off == 0;
    let new_a_off = if whole_start {
        0
    } else if a.off >= old_lo_p {
        a.off.saturating_sub(old_lo_p).saturating_add(new_lo_p)
    } else {
        new_lo_p
    };

    let hi_len = s.tab.doc.block(hi).map_or(0, |blk| blk.text.len());
    let new_b_off = if b.off >= old_hi_p {
        b.off.saturating_sub(old_hi_p).saturating_add(new_hi_p).min(hi_len)
    } else {
        new_hi_p.min(hi_len)
    };

    let new_a = Pos::new(a.block, new_a_off);
    let new_b = Pos::new(b.block, new_b_off);

    s.tab.sel =
        if is_backward { Selection { anchor: new_b, focus: new_a } } else { Selection { anchor: new_a, focus: new_b } };

    Ok(json!({"kind": kind}))
}

fn block_toggle(s: &mut Session, v: Toggle, on: BlockKind) -> CmdResult {
    let (a, b) = s.tab.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    let target = match v.value {
        Some(true) => on,
        Some(false) => BlockKind::Normal,
        None if all_of(s, lo, hi, &[on]) => BlockKind::Normal,
        None => on,
    };
    set_block_kind(s, lo, hi, target)
}

fn caret_is_a_task(s: &Session) -> bool {
    matches!(s.tab.doc.block(s.tab.sel.focus.block).map(|b| b.kind), Some(BlockKind::ListTask { .. }))
}

fn blockquote(s: &mut Session, v: Toggle) -> CmdResult {
    block_toggle(s, v, BlockKind::Quote)
}

fn bullet_list(s: &mut Session, v: Toggle) -> CmdResult {
    block_toggle(s, v, BlockKind::ListBullet)
}

fn numbered_list(s: &mut Session, v: Toggle) -> CmdResult {
    block_toggle(s, v, BlockKind::ListNumbered)
}

fn task_list(s: &mut Session, v: Toggle) -> CmdResult {
    let (a, b) = s.tab.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    let is_task = |k: BlockKind| matches!(k, BlockKind::ListTask { .. });
    let all_tasks = (lo..=hi).all(|i| s.tab.doc.block(i).is_some_and(|blk| is_task(blk.kind)));
    let target = match v.value {
        Some(true) => BlockKind::ListTask { checked: false },
        Some(false) => BlockKind::Normal,
        None if all_tasks => BlockKind::Normal,
        None => BlockKind::ListTask { checked: false },
    };
    set_block_kind(s, lo, hi, target)
}

/// Check or uncheck one to-do item by replacing only the mark inside its `[ ]`: the list
/// marker (`-`, `*`, `1.`), the indent and every offset stay as they are.
fn set_checkbox(s: &mut Session, i: usize, checked: bool) -> CmdResult {
    let blk = s.tab.doc.block(i).ok_or_else(|| CmdError::Params(format!("no block {i}")))?;
    let info = line::classify(&blk.text);
    if !matches!(info.kind, BlockKind::ListTask { .. }) {
        return Err(CmdError::Disabled(format!("block {i} is not a to-do list item")));
    }
    let open = blk
        .text
        .get(..info.prefix_len)
        .and_then(|p| p.rfind('['))
        .ok_or_else(|| CmdError::Failed("a to-do item without its box".into()))?;
    let mark = open.saturating_add(1);
    let new_mark = if checked { "x" } else { " " };
    let mut text = blk.text.clone();
    if text.get(mark..mark.saturating_add(1)).is_none() {
        return Err(CmdError::Failed("a to-do item without its box".into()));
    }
    text.replace_range(mark..mark.saturating_add(1), new_mark);
    s.tab.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |b| {
        b.text = text.clone();
        b.kind = BlockKind::ListTask { checked };
    })?;
    Ok(json!({"block": i, "value": checked}))
}

/// Flip the checkbox of every to-do item the selection touches (`- [ ]` and `- [x]` are the
/// same length, so offsets never move).
fn flip_tasks(s: &mut Session, lo: usize, hi: usize) -> CmdResult {
    let flags: Vec<Option<bool>> = (0..=hi)
        .map(|i| match s.tab.doc.block(i) {
            Some(b) => match b.kind {
                BlockKind::ListTask { checked } => Some(checked),
                _ => None,
            },
            None => None,
        })
        .collect();
    let mut touched = 0usize;
    for i in lo..=hi {
        let Some(checked) = flags.get(i).copied().flatten() else { continue };
        set_checkbox(s, i, !checked)?;
        touched = touched.saturating_add(1);
    }
    if touched == 0 {
        return Err(CmdError::Disabled("the selection touches no to-do list item".into()));
    }
    Ok(json!({"toggled": touched}))
}

fn toggle_task(s: &mut Session, v: BlockToggle) -> CmdResult {
    if let Some(i) = v.block {
        // A click on a checkbox: that item, the caret doesn't move.
        let Some(BlockKind::ListTask { checked }) = s.tab.doc.block(i).map(|b| b.kind) else {
            return Err(CmdError::Disabled(format!("block {i} is not a to-do list item")));
        };
        let value = v.value.unwrap_or(!checked);
        set_checkbox(s, i, value)?;
        return Ok(json!({"toggled": 1, "value": value}));
    }
    if !caret_is_a_task(s) {
        return Err(CmdError::Disabled("the caret is not on a to-do list item".into()));
    }
    let (a, b) = s.tab.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    match v.value {
        Some(checked) => {
            // Only the to-do items are touched; other paragraphs keep their kind.
            let kinds: Vec<BlockKind> =
                (lo..=hi).map(|i| s.tab.doc.block(i).map_or(BlockKind::Normal, |b| b.kind)).collect();
            let mut touched = 0usize;
            for (idx, i) in (lo..=hi).enumerate() {
                if matches!(kinds.get(idx), Some(BlockKind::ListTask { .. })) {
                    set_checkbox(s, i, checked)?;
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
fn code_block(s: &mut Session, v: Toggle) -> CmdResult {
    let (a, b) = s.tab.sel.ordered();
    let (lo, hi) = (a.block, b.block);
    let n = s.tab.doc.blocks.len();
    let is_fence = |i: usize| {
        s.tab.doc.block(i).is_some_and(|blk| blk.kind == BlockKind::CodeBlock && line::fence_open(&blk.text).is_some())
    };
    let starts_open = lo > 0 && is_fence(lo.saturating_sub(1));
    let ends_closed = hi.saturating_add(1) < n && is_fence(hi.saturating_add(1));

    let all_code = (lo..=hi).all(|i| s.tab.doc.block(i).is_some_and(|blk| blk.kind == BlockKind::CodeBlock));
    let is_currently_fenced = all_code && (starts_open || ends_closed);
    let value = v.value.unwrap_or(!is_currently_fenced);

    if !value {
        if !is_currently_fenced {
            return Err(CmdError::Disabled("the selection is not inside a code block".into()));
        }
        let splice_start = if starts_open { lo.saturating_sub(1) } else { lo };
        let splice_end = if ends_closed { hi.saturating_add(2).min(n) } else { hi.saturating_add(1).min(n) };

        let mut new: Vec<Arc<Block>> = Vec::new();
        for i in lo..=hi {
            if let Some(blk) = s.tab.doc.block(i)
                && !is_fence(i)
            {
                new.push(Arc::new(Block::new(blk.content())));
            }
        }
        let new_count = new.len();
        s.tab.doc.blocks.splice(splice_start..splice_end, new);
        s.tab.doc.ensure_nonempty();

        let sel_end_block = splice_start.saturating_add(new_count.saturating_sub(1));
        let last_len = s.tab.doc.block(sel_end_block).map_or(0, |blk| blk.text.len());
        s.tab.sel = Selection { anchor: Pos::new(splice_start, 0), focus: Pos::new(sel_end_block, last_len) };
        return Ok(json!({"kind": BlockKind::Normal, "value": false}));
    }

    // A caret stays where it was in the text, which loses its line's marks.
    let marks = s.tab.doc.block(lo).map_or(0, |b| b.text.len().saturating_sub(b.content().len()));
    let caret_in_content = a.off.saturating_sub(marks);
    let mut new: Vec<Arc<Block>> = Vec::new();
    if !starts_open {
        new.push(Arc::new(Block::with_kind("```", BlockKind::CodeBlock)));
    }
    for i in lo..=hi {
        match s.tab.doc.block(i) {
            Some(blk) => new.push(Arc::new(Block::with_kind(blk.content(), BlockKind::CodeBlock))),
            None => return Err(CmdError::Params("the selection is outside the document".into())),
        }
    }
    if !ends_closed {
        new.push(Arc::new(Block::with_kind("```", BlockKind::CodeBlock)));
    }

    let content_first = if starts_open { lo } else { lo.saturating_add(1) };
    let content_last = content_first.saturating_add(hi.saturating_sub(lo));
    let end = hi.saturating_add(1).min(n);
    s.tab.doc.blocks.splice(lo..end, new);
    s.tab.doc.ensure_nonempty();
    let last = s.tab.doc.blocks.len().saturating_sub(1).min(content_last);
    let last_len = s.tab.doc.block(last).map_or(0, |blk| blk.text.len());
    s.tab.sel = if a == b {
        Selection::caret(Pos::new(content_first, caret_in_content))
    } else {
        Selection { anchor: Pos::new(content_first, 0), focus: Pos::new(last, last_len) }
    };
    Ok(json!({"kind": BlockKind::CodeBlock, "value": true}))
}

/// A line with something deeper right under it.
/// One line's change for [`cycle_list`]: `removed` bytes at `at` give way to `insert`.
struct LineEdit {
    block: usize,
    at: usize,
    removed: usize,
    insert: String,
}

/// Where an offset of the edited line goes: before the change it stays, in the removed bytes
/// it lands after the inserted ones, after them it moves by the difference.
fn shifted(off: usize, e: &LineEdit) -> usize {
    if off < e.at {
        off
    } else if off < e.at.saturating_add(e.removed) {
        e.at.saturating_add(e.insert.len())
    } else {
        off.saturating_sub(e.removed).saturating_add(e.insert.len())
    }
}

/// What the next press of Cycle List Item makes of a line, given the first line's kind.
fn cycle_edit(kind_of_first: BlockKind, i: usize, blk: &Block) -> Option<LineEdit> {
    let info = line::classify(&blk.text);
    let indent = blk.text.get(..info.indent).unwrap_or("");
    // A paragraph keeps its indent and gains the marker after it; a heading's or a quote's
    // prefix gives way to the marker.
    let lead = blk.text.len().saturating_sub(blk.text.trim_start_matches([' ', '\t']).len());
    let whole_prefix = |marker: &str| match info.kind {
        BlockKind::Normal => LineEdit { block: i, at: lead, removed: 0, insert: marker.to_string() },
        _ => LineEdit { block: i, at: 0, removed: info.prefix_len, insert: format!("{indent}{marker}") },
    };
    match (kind_of_first, info.kind) {
        (_, BlockKind::CodeBlock) => None,
        // A line that isn't in a list yet becomes a list item.
        (k, own) if !k.is_list_item() => (!own.is_list_item()).then(|| whole_prefix("- ")),
        // A list item gains an empty box after its marker (`1. ` stays `1. `).
        (BlockKind::ListBullet | BlockKind::ListNumbered, BlockKind::ListBullet | BlockKind::ListNumbered) => {
            Some(LineEdit { block: i, at: info.prefix_len, removed: 0, insert: "[ ] ".into() })
        }
        (BlockKind::ListBullet | BlockKind::ListNumbered, own) if !own.is_list_item() => Some(whole_prefix("- [ ] ")),
        // An open to-do is done: its mark becomes `x`, nothing moves.
        (BlockKind::ListTask { checked: false }, BlockKind::ListTask { checked: false }) => {
            let open = blk.text.get(..info.prefix_len)?.rfind('[')?;
            Some(LineEdit { block: i, at: open.saturating_add(1), removed: 1, insert: "x".into() })
        }
        // A done to-do loses its box: a list item again.
        (BlockKind::ListTask { checked: true }, BlockKind::ListTask { checked: true }) => {
            let open = blk.text.get(..info.prefix_len)?.rfind('[')?;
            Some(LineEdit { block: i, at: open, removed: info.prefix_len.saturating_sub(open), insert: String::new() })
        }
        _ => None,
    }
}

/// Cycle List Item (Obsidian 1.15.1's `Cycle bullet/checkbox`, observed): a line becomes a
/// list item, a list item a to-do, a to-do done, a done to-do a list item again. Every line the
/// selection touches takes the step the first one takes; a line already past it stays.
fn cycle_list(s: &mut Session, _: NoParams) -> CmdResult {
    let (a, b) = s.tab.sel.ordered();
    let first = s.tab.doc.block(a.block).ok_or_else(|| CmdError::Params("the caret is outside the document".into()))?;
    if first.kind == BlockKind::CodeBlock {
        return Err(CmdError::Disabled("the caret is in a code block".into()));
    }
    let kind_of_first = line::classify(&first.text).kind;
    let edits: Vec<LineEdit> = (a.block..=b.block)
        .filter_map(|i| s.tab.doc.block(i).and_then(|blk| cycle_edit(kind_of_first, i, blk)))
        .collect();
    for e in &edits {
        let Some(text) = s.tab.doc.block(e.block).map(|blk| blk.text.clone()) else { continue };
        let (Some(head), Some(tail)) = (text.get(..e.at), text.get(e.at.saturating_add(e.removed)..)) else {
            return Err(CmdError::Failed("a list line changed under the command".into()));
        };
        let new_text = format!("{head}{}{tail}", e.insert);
        let kind = line::classify(&new_text).kind;
        s.tab.doc.update_blocks(Pos::new(e.block, 0), Pos::new(e.block, 0), |blk| {
            blk.text = new_text.clone();
            blk.kind = kind;
        })?;
    }
    let mut sel = s.tab.sel;
    for p in [&mut sel.anchor, &mut sel.focus] {
        if let Some(e) = edits.iter().find(|e| e.block == p.block) {
            p.off = shifted(p.off, e);
        }
    }
    s.tab.sel = sel;
    let kind = s.tab.doc.block(a.block).map_or(BlockKind::Normal, |blk| blk.kind);
    Ok(json!({"kind": kind, "lines": edits.len()}))
}

/// The headings and list items that hold the caret's line and can fold, innermost first: its
/// list item and the items it is nested in, then its heading and the headings above it.
fn folds_around_caret(s: &Session) -> Vec<usize> {
    let doc = &s.tab.doc;
    let caret = s.tab.sel.focus.block;
    let mut chain = Vec::new();
    if let Some(item) = doc.block(caret).filter(|b| b.kind.is_list_item()) {
        let mut indent = line::indent_columns(&item.text);
        if foldable(s, caret) {
            chain.push(caret);
        }
        for i in (0..caret).rev() {
            let Some(blk) = doc.block(i) else { break };
            let own = line::indent_columns(&blk.text);
            if !blk.kind.is_list_item() || indent == 0 {
                break;
            }
            if own < indent {
                indent = own;
                if foldable(s, i) {
                    chain.push(i);
                }
            }
        }
    }
    let mut level = u8::MAX;
    for i in (0..=caret).rev() {
        let Some(l) = doc.block(i).and_then(|b| b.kind.heading_level()) else { continue };
        if l < level {
            level = l;
            if foldable(s, i) {
                chain.push(i);
            }
        }
    }
    chain
}

fn set_folded(s: &mut Session, i: usize, folded: bool) -> CmdResult {
    s.tab.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |b| b.folded = folded)?;
    Ok(json!({"block": i, "folded": folded}))
}

/// Fold More (Obsidian 1.15.1, observed): the innermost heading or list item around the caret
/// still open folds; pressed again, the one around it.
fn fold_more(s: &mut Session, _: NoParams) -> CmdResult {
    let open = folds_around_caret(s).into_iter().find(|i| s.tab.doc.block(*i).is_some_and(|b| !b.folded));
    let i = open.ok_or_else(|| CmdError::Disabled("everything around the caret is folded".into()))?;
    set_folded(s, i, true)
}

/// Fold Less: the outermost folded heading or list item around the caret opens, so that Fold
/// More's folds come off in the opposite order.
fn fold_less(s: &mut Session, _: NoParams) -> CmdResult {
    let folded = folds_around_caret(s).into_iter().rev().find(|i| s.tab.doc.block(*i).is_some_and(|b| b.folded));
    let i = folded.ok_or_else(|| CmdError::Disabled("nothing around the caret is folded".into()))?;
    set_folded(s, i, false)
}

fn has_nested(doc: &pyrite_model::Document, i: usize) -> bool {
    let indent = |b: &pyrite_model::Block| line::indent_columns(&b.text);
    match (doc.block(i), doc.block(i.saturating_add(1))) {
        (Some(this), Some(next)) => !next.text.trim().is_empty() && indent(next) > indent(this),
        _ => false,
    }
}

/// Whether line `i` can fold under the settings.
fn foldable(s: &Session, i: usize) -> bool {
    folds(&s.tab.doc, &s.options, i)
}

/// Whether line `i` of `doc` folds under `options` (Settings › Editor › Fold headings, Fold
/// indent): a heading, or a list item with something nested under it. The window shows its
/// arrow in the margin by the same rule.
pub fn folds(doc: &pyrite_model::Document, options: &crate::options::Options, i: usize) -> bool {
    doc.block(i).is_some_and(|b| {
        (options.fold_headings && b.kind.heading_level().is_some())
            || (options.fold_lists && b.kind.is_list_item() && has_nested(doc, i))
    })
}

/// The line a fold at the caret takes: its list item with something under it, else the heading
/// at or above it.
fn fold_target(s: &Session) -> Result<usize, CmdError> {
    let caret = s.tab.sel.focus.block;
    let is_list = s.tab.doc.block(caret).is_some_and(|b| b.kind.is_list_item());
    if is_list && foldable(s, caret) {
        return Ok(caret);
    }
    let heading = (0..=caret).rev().find(|i| s.tab.doc.block(*i).is_some_and(|b| b.kind.heading_level().is_some()));
    heading
        .filter(|i| foldable(s, *i))
        .ok_or_else(|| CmdError::Disabled("no heading or list item to fold at the caret".into()))
}

fn toggle_fold(s: &mut Session, v: BlockToggle) -> CmdResult {
    let target_block = match v.block {
        Some(i) if foldable(s, i) => i,
        Some(i) if i < s.tab.doc.blocks.len() => return Err(CmdError::Disabled("that line doesn't fold".into())),
        Some(_) => return Err(CmdError::Params("block index out of bounds".into())),
        None => fold_target(s)?,
    };
    let blk = s.tab.doc.block(target_block).ok_or_else(|| CmdError::Params("block index out of bounds".into()))?;

    let current_folded = blk.folded;
    let new_val = v.value.unwrap_or(!current_folded);

    s.tab.doc.update_blocks(Pos::new(target_block, 0), Pos::new(target_block, 0), |b| {
        b.folded = new_val;
    })?;

    Ok(json!({"block": target_block, "folded": new_val}))
}

/// Fold or unfold a foldable callout (`> [!type]-` folded, `> [!type]+` open) in the view, as a
/// click on its title does: the note's text doesn't change (the first line's `folded` flag
/// records that the reader flipped what the source asks for).
fn toggle_callout_fold(s: &mut Session, v: CalloutFold) -> CmdResult {
    let n = s.tab.doc.blocks.len();
    let at = match v.block {
        Some(b) if b >= n => return Err(CmdError::Params(format!("no block {b} (the document has {n})"))),
        Some(b) => b,
        None => s.tab.sel.focus.block,
    };
    let c = pyrite_render::callout::callouts(&s.tab.doc)
        .into_iter()
        .find(|c| c.blocks.contains(&at))
        .ok_or_else(|| CmdError::Disabled(format!("line {at} is not in a callout")))?;
    let Some(sign) = c.fold else {
        return Err(CmdError::Disabled("this callout doesn't fold (write `[!type]-` or `[!type]+`)".into()));
    };
    let head = c.blocks.start;
    let by_source = sign == '-';
    let flipped = s.tab.doc.block(head).is_some_and(|b| b.folded);
    let want = v.value.unwrap_or(by_source == flipped);
    s.tab.doc.update_blocks(Pos::new(head, 0), Pos::new(head, 0), |b| b.folded = want != by_source)?;
    Ok(json!({"block": head, "folded": want}))
}

fn fold_all(s: &mut Session, _: NoParams) -> CmdResult {
    let mut folded_count = 0usize;
    for i in 0..s.tab.doc.blocks.len() {
        if foldable(s, i) {
            s.tab.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |b| {
                b.folded = true;
            })?;
            folded_count = folded_count.saturating_add(1);
        }
    }
    Ok(json!({"folded": folded_count}))
}

fn unfold_all(s: &mut Session, _: NoParams) -> CmdResult {
    let mut unfolded_count = 0usize;
    for i in 0..s.tab.doc.blocks.len() {
        if let Some(blk) = s.tab.doc.block(i)
            && (blk.kind.heading_level().is_some() || blk.kind.is_list_item())
            && blk.folded
        {
            s.tab.doc.update_blocks(Pos::new(i, 0), Pos::new(i, 0), |b| {
                b.folded = false;
            })?;
            unfolded_count = unfolded_count.saturating_add(1);
        }
    }
    Ok(json!({"unfolded": unfolded_count}))
}

fn state(s: &mut Session, _: NoParams) -> CmdResult {
    let caret = s.tab.sel.focus;
    let text = s.tab.doc.block(caret.block).map(|blk| blk.text.as_str()).unwrap_or("");
    let (a, b) = s.tab.sel.ordered();
    Ok(json!({
        "kind": s.tab.doc.block(caret.block).map_or(BlockKind::Normal, |blk| blk.kind),
        "bold": enclosing_pair(text, a.off, b.off, "**").is_some(),
        "italic": enclosing_pair(text, a.off, b.off, "*").is_some(),
        "strikethrough": enclosing_pair(text, a.off, b.off, "~~").is_some(),
        "highlight": enclosing_pair(text, a.off, b.off, "==").is_some(),
        "code": enclosing_pair(text, a.off, b.off, "`").is_some(),
    }))
}
