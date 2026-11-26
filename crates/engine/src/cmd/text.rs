//! Typing: insert, Enter, Backspace, Delete. Behaviour follows docs/behavior-parity.md.

use pyrite_model::{BlockKind, Pos, line};
use serde_json::json;

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct Text {
        /// What to type (it replaces the selection).
        text: String,
        /// Follow the auto-pairing settings, as typing in the window does (default: no; the
        /// text is written as given).
        auto_pair: Option<bool>,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("text.insert", "Type Text", "Keyboard", insert)
            .not_in_palette()
            .at_each_cursor()
            .typing()
            .example(r#"{"text": "Hello"}"#),
        CommandSpec::new("edit.moveLineUp", "Move Line Up", "Edit › Lines", |s, _: NoParams| move_lines(s, false))
            .key("Alt+Up")
            .note("the caret's line, or the lines of the selection"),
        CommandSpec::new("edit.moveLineDown", "Move Line Down", "Edit › Lines", |s, _: NoParams| move_lines(s, true))
            .key("Alt+Down")
            .note("the caret's line, or the lines of the selection"),
        CommandSpec::new("text.enter", "New Paragraph", "Keyboard", enter).at_each_cursor().key("Enter"),
        CommandSpec::new("text.backspace", "Delete Backward", "Keyboard", backspace)
            .at_each_cursor()
            .key("Backspace")
            .when(deletes),
        CommandSpec::new("text.delete", "Delete Forward", "Keyboard", delete)
            .at_each_cursor()
            .key("Delete")
            .when(deletes),
        CommandSpec::new("text.deleteWordBackward", "Delete Previous Word", "Keyboard", delete_word_backward)
            .at_each_cursor()
            .key("Mod+Backspace")
            .when(deletes),
        CommandSpec::new("text.deleteWordForward", "Delete Next Word", "Keyboard", delete_word_forward)
            .at_each_cursor()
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
        let (_, b) = s.tab.sel.ordered();
        s.tab.sel = Selection::caret(b);
        return Ok(json!({}));
    }
    let (a, b) = s.tab.sel.ordered();
    let at = s.tab.doc.delete_range(a, b)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({}))
}

fn insert(s: &mut Session, a: Text) -> CmdResult {
    let text = a.text.as_str();
    if a.auto_pair == Some(true)
        && let Some(done) = crate::cmd::pairing::typed(s, text)?
    {
        return Ok(done);
    }
    delete_selection(s)?;
    let end = s.tab.doc.insert_text(s.tab.sel.focus, text)?;
    s.tab.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}

/// Enter splits the line. The new line continues the old one's Markdown: a list item starts
/// the next item (`- `, `2. `, `- [ ] `), a quote stays a quote, a heading split in the middle
/// stays a heading. Enter on an empty list item or quote ends it (the marker goes).
fn enter(s: &mut Session, _: NoParams) -> CmdResult {
    delete_selection(s)?;
    let at = s.tab.sel.focus;
    let block = s.tab.doc.block(at.block).cloned().unwrap_or_default();
    let info = line::classify(&block.text);
    let markup = block.kind != BlockKind::CodeBlock && at.off >= info.prefix_len && info.prefix_len > 0;
    let listy = matches!(
        info.kind,
        BlockKind::ListBullet | BlockKind::ListNumbered | BlockKind::ListTask { .. } | BlockKind::Quote
    );
    let smart = listy && s.options.smart_lists;
    if markup && smart && block.content().trim().is_empty() {
        s.tab.doc.delete_range(Pos::new(at.block, 0), Pos::new(at.block, block.text.len()))?;
        s.tab.sel = Selection::caret(Pos::new(at.block, 0));
        return Ok(json!({"caret": s.tab.sel.focus, "ended": info.kind}));
    }
    if let Some(caret) = starts_table(s, at, &block.text)? {
        s.tab.sel = Selection::caret(caret);
        return Ok(json!({"caret": caret, "table": true}));
    }
    let mut end = s.tab.doc.insert_text(at, "\n")?;
    let carry = match info.kind {
        _ if !markup => None,
        k if k.heading_level().is_some() && at.off < block.text.len() => {
            block.text.get(..info.prefix_len).map(str::to_string)
        }
        _ if smart => line::continuation(&block.text),
        _ => None,
    };
    if let Some(prefix) = carry {
        end = s.tab.doc.insert_text(end, &prefix)?;
    }
    s.tab.sel = Selection::caret(end);
    // The selection is gone into `at`'s line, which Enter split down to `end`'s.
    s.tab.doc.reclassify_range(at.block..end.block.saturating_add(1));
    crate::cmd::smart_lists::renumber(s, end.block, false)?;
    Ok(json!({"caret": s.tab.sel.focus}))
}

/// A header row typed alone (`| a | b |`, the caret at its end, no table there yet): Enter
/// makes it a table, as Obsidian does, its delimiter row and an empty row after it, the caret
/// in that row's first cell. Where the caret lands, if it did.
fn starts_table(s: &mut Session, at: Pos, text: &str) -> Result<Option<Pos>, CmdError> {
    let row = text.trim();
    let alone =
        |b: Option<usize>| b.and_then(|b| s.tab.doc.block(b)).is_none_or(|b| !b.text.trim_start().starts_with('|'));
    let is_row = row.len() >= 2 && row.starts_with('|') && row.ends_with('|') && !row.ends_with("\\|");
    let header = is_row
        && at.off == text.len()
        && s.tab.doc.block(at.block).is_some_and(|b| b.kind == BlockKind::Normal)
        && alone(at.block.checked_sub(1))
        && alone(at.block.checked_add(1));
    if !header {
        return Ok(None);
    }
    let columns = pyrite_render::table::cells(text).len().clamp(1, pyrite_render::table::MAX_COLUMNS);
    let delimiter = format!("|{}", " --- |".repeat(columns));
    let empty = format!("|{}", "  |".repeat(columns));
    let end = s.tab.doc.insert_text(at, &format!("\n{delimiter}\n{empty}"))?;
    s.tab.doc.reclassify_range(at.block..end.block.saturating_add(1));
    Ok(Some(Pos::new(end.block, 2)))
}

fn backspace(s: &mut Session, _: NoParams) -> CmdResult {
    if crate::cmd::pairing::delete_empty_pair(s)? {
        return Ok(json!({"caret": s.tab.sel.focus}));
    }
    if !s.tab.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(prev) = s.tab.doc.prev(s.tab.sel.focus) else { return Ok(json!({"changed": false})) };
    let at = s.tab.doc.delete_range(prev, s.tab.sel.focus)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

fn delete(s: &mut Session, _: NoParams) -> CmdResult {
    if !s.tab.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(next) = s.tab.doc.next(s.tab.sel.focus) else { return Ok(json!({"changed": false})) };
    let at = s.tab.doc.delete_range(s.tab.sel.focus, next)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// Delete back to the start of the word (a selection is deleted instead).
fn delete_word_backward(s: &mut Session, _: NoParams) -> CmdResult {
    if !s.tab.sel.is_collapsed() {
        return delete_selection(s);
    }
    let from = crate::cmd::caret::word_start(&s.tab.doc, s.tab.sel.focus);
    if from == s.tab.sel.focus {
        return Ok(json!({"changed": false}));
    }
    let at = s.tab.doc.delete_range(from, s.tab.sel.focus)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// Delete up to the end of the word (a selection is deleted instead).
fn delete_word_forward(s: &mut Session, _: NoParams) -> CmdResult {
    if !s.tab.sel.is_collapsed() {
        return delete_selection(s);
    }
    let to = crate::cmd::caret::word_end(&s.tab.doc, s.tab.sel.focus);
    if to == s.tab.sel.focus {
        return Ok(json!({"changed": false}));
    }
    let at = s.tab.doc.delete_range(s.tab.sel.focus, to)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// Move the selection's lines one line up or down, the selection with them.
fn move_lines(s: &mut Session, down: bool) -> CmdResult {
    if s.tab.doc.move_lines(crate::cmd::lines::selected_lines(s), down) {
        let shift =
            |p: Pos| Pos { block: if down { p.block.saturating_add(1) } else { p.block.saturating_sub(1) }, ..p };
        s.tab.sel = Selection { anchor: shift(s.tab.sel.anchor), focus: shift(s.tab.sel.focus) };
    }
    Ok(json!({"block": s.tab.sel.focus.block}))
}

/// Most bytes typed after a `/` that can still name a command.
const MAX_SLASH_QUERY: usize = 64;

/// The slash command being typed: a `/` at the start of a word, the text since it up to the
/// caret its query. Where the `/` is, and the query. Not in code, where a `/` is code, nor when
/// what is written must stay (Focus Mode without deleting): it would have to be deleted.
pub fn typing_slash(s: &Session) -> Option<(Pos, String)> {
    if !s.tab.sel.is_collapsed() || s.keeps_text() {
        return None;
    }
    let at = s.tab.sel.focus;
    let block = s.tab.doc.block(at.block).filter(|b| b.kind != BlockKind::CodeBlock)?;
    let before = block.text.get(..at.off)?;
    let slash = before.rfind('/')?;
    let query = before.get(slash.saturating_add(1)..)?;
    let word_start = before.get(..slash)?.chars().next_back().is_none_or(char::is_whitespace);
    (word_start && !query.starts_with(' ') && query.len() <= MAX_SLASH_QUERY)
        .then(|| (Pos::new(at.block, slash), query.to_string()))
}
