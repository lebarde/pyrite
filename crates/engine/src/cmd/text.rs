//! Typing: text inserted, letters and words deleted, lines moved (Enter is in `newline`). Behaviour
//! follows docs/behavior-parity.md.
//!
//! A person's keys and an agent's text come by the same command. One parameter tells them apart,
//! `autoPair`: closing a bracket helps who types it, and would spoil a text given whole
//! (`an_agents_text_is_written_as_given_and_the_settings_turn_pairing_off`).

use pyrite_model::{BlockKind, Pos};
use serde_json::json;

use crate::params::NoParams;
use crate::{CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct Text {
        /// What to type (it replaces the selection).
        text: String,
        /// Follow the auto-pairing settings, as typing in the window does (default: no; the
        /// text is written as given).
        auto_pair: Option<bool>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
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
        CommandSpec::new("text.backspace", "Delete Backward", "Keyboard", backspace)
            .at_each_cursor()
            .key("Backspace")
            .when(deletes),
        CommandSpec::new("text.delete", "Delete Forward", "Keyboard", delete_forward)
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
    delete(s, a, b)?;
    Ok(json!({}))
}

/// Delete from `a` to `b`, the caret left there. Lines joined or gone from a numbered list: it
/// counts again.
fn delete(s: &mut Session, a: Pos, b: Pos) -> CmdResult {
    let at = s.tab.doc.delete_range(a, b)?;
    s.tab.sel = Selection::caret(at);
    if a.block != b.block {
        let next = at.block.saturating_add(1);
        s.tab.doc.reclassify_range(at.block..next.saturating_add(1));
        let item = crate::cmd::smart_lists::number_of(&s.tab.doc, at.block).is_some();
        crate::cmd::smart_lists::renumber(s, if item { at.block } else { next }, None)?;
    }
    Ok(json!({"caret": s.tab.sel.focus}))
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

fn backspace(s: &mut Session, _: NoParams) -> CmdResult {
    if crate::cmd::pairing::delete_empty_pair(s)? {
        return Ok(json!({"caret": s.tab.sel.focus}));
    }
    if !s.tab.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(prev) = s.tab.doc.prev(s.tab.sel.focus) else { return Ok(json!({"changed": false})) };
    let caret = s.tab.sel.focus;
    delete(s, prev, caret)
}

fn delete_forward(s: &mut Session, _: NoParams) -> CmdResult {
    if !s.tab.sel.is_collapsed() {
        return delete_selection(s);
    }
    let Some(next) = s.tab.doc.next(s.tab.sel.focus) else { return Ok(json!({"changed": false})) };
    let caret = s.tab.sel.focus;
    delete(s, caret, next)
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
