//! Auto-pairing: what a typed character does besides appearing. An opening bracket writes its
//! closing one, a closing one steps over the one already there, a selection gets wrapped.
//! Only typing in the window asks for it (`text.insert`'s `autoPair`): an agent's text is
//! written as given.

use pyrite_model::{BlockKind, Pos, line};
use serde_json::{Value, json};

use crate::{CmdError, Selection, Session};

const BRACKETS: [(&str, &str); 4] = [("(", ")"), ("[", "]"), ("{", "}"), ("\"", "\"")];
/// The marks that go around a selection when typed over it (`$` a formula, `%` a comment).
const MARKDOWN_WRAPS: [&str; 7] = ["*", "_", "`", "~", "=", "$", "%"];
/// The pairs Backspace takes away together when nothing was written between them.
const EMPTY_PAIRS: [(&str, &str); 6] = [("(", ")"), ("[", "]"), ("{", "}"), ("\"", "\""), ("`", "`"), ("*", "*")];

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    /// Only what was typed.
    Literal,
    /// What was typed and this after the caret.
    Close(&'static str),
    /// The last `` ` `` of a code block's opening fence: its closing one goes on the line after.
    Fence,
    /// The selection between the two.
    Wrap(&'static str, &'static str),
    /// The caret goes over what was typed, already there.
    StepOver,
}

#[derive(Clone, Copy)]
struct Setting {
    brackets: bool,
    markdown: bool,
}

fn word_char(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// As many openers as closers on the line: a closer after the caret was meant for one of them.
fn balanced(line: (&str, &str), open: &str, close: &str) -> bool {
    let count = |t: &str| line.0.matches(t).count().saturating_add(line.1.matches(t).count());
    count(open) == count(close)
}

fn plan_bracket(typed: &str, before: &str, after: &str, selected: bool) -> Option<Plan> {
    let (prev, next) = (before.chars().next_back(), after.chars().next());
    // Alone, `'` is an apostrophe in most languages.
    if typed == "'" && selected {
        return Some(Plan::Wrap("'", "'"));
    }
    for (open, close) in BRACKETS {
        if typed == open {
            let quote = open == close;
            return Some(if selected {
                Plan::Wrap(open, close)
            } else if quote && after.starts_with(close) {
                Plan::StepOver
            } else if word_char(next) || (quote && word_char(prev)) {
                Plan::Literal
            } else {
                Plan::Close(close)
            });
        }
        if typed == close && !selected && after.starts_with(close) && balanced((before, after), open, close) {
            return Some(Plan::StepOver);
        }
    }
    None
}

/// Two backticks and nothing before them but the marks of a quote or an item.
fn opens_fence(before: &str) -> bool {
    before.get(line::text_start(before)..) == Some("``")
}

fn plan_markdown(typed: &str, before: &str, after: &str, selected: bool) -> Option<Plan> {
    let mark = MARKDOWN_WRAPS.into_iter().find(|m| *m == typed)?;
    let (prev, next) = (before.chars().next_back(), after.chars().next());
    if selected {
        return Some(Plan::Wrap(mark, mark));
    }
    Some(match mark {
        "`" | "*" if after.starts_with(mark) && before.contains(mark) => Plan::StepOver,
        "`" if before.ends_with("``") => {
            if opens_fence(before) && after.is_empty() {
                Plan::Fence
            } else {
                Plan::Literal
            }
        }
        "`" if !word_char(prev) && !word_char(next) => Plan::Close("`"),
        "*" if before.ends_with('*') && !before.ends_with("**") && next != Some('*') => Plan::Close("**"),
        _ => Plan::Literal,
    })
}

fn plan(typed: &str, before: &str, after: &str, selected: bool, on: Setting) -> Plan {
    let bracket = on.brackets.then(|| plan_bracket(typed, before, after, selected)).flatten();
    let markdown = || on.markdown.then(|| plan_markdown(typed, before, after, selected)).flatten();
    bracket.or_else(markdown).unwrap_or(Plan::Literal)
}

/// Apply auto-pairing to `text`, just typed. `None`: nothing special, it is typed as usual.
pub(crate) fn typed(s: &mut Session, text: &str) -> Result<Option<Value>, CmdError> {
    let (a, b) = s.tab.sel.ordered();
    if a.block != b.block {
        return Ok(None);
    }
    let Some(block) = s.tab.doc.block(a.block) else { return Ok(None) };
    let (Some(before), Some(after)) = (block.text.get(..a.off), block.text.get(b.off..)) else { return Ok(None) };
    let in_code = block.kind == BlockKind::CodeBlock;
    let on = Setting { brackets: s.options.auto_pair_brackets, markdown: s.options.auto_pair_markdown && !in_code };
    let at = |off: usize| Pos::new(a.block, off);
    let inner = a.off.saturating_add(text.len());
    match plan(text, before, after, a != b, on) {
        Plan::Literal => return Ok(None),
        Plan::Close(close) => {
            s.tab.doc.insert_text(a, &format!("{text}{close}"))?;
            s.tab.sel = Selection::caret(at(inner));
            s.tab.paired = Some(at(inner));
        }
        Plan::Fence => {
            let indent = crate::cmd::newline::under_the_text(before, before.len());
            s.tab.doc.insert_text(a, &format!("{text}\n{indent}```"))?;
            s.tab.sel = Selection::caret(at(inner));
        }
        Plan::Wrap(open, close) => {
            s.tab.doc.insert_text(b, close)?;
            s.tab.doc.insert_text(a, open)?;
            let shift = |p: Pos| Pos { off: p.off.saturating_add(open.len()), ..p };
            s.tab.sel = Selection { anchor: shift(s.tab.sel.anchor), focus: shift(s.tab.sel.focus) };
        }
        Plan::StepOver => s.tab.sel = Selection::caret(at(inner)),
    }
    Ok(Some(json!({"caret": s.tab.sel.focus})))
}

/// Backspace just after a pair was opened takes the closing character with the opening one.
pub(crate) fn delete_empty_pair(s: &mut Session) -> Result<bool, CmdError> {
    let caret = s.tab.sel.focus;
    if !s.tab.sel.is_collapsed() || s.tab.paired.take() != Some(caret) {
        return Ok(false);
    }
    let Some(line) = s.tab.doc.block(caret.block).map(|b| b.text.as_str()) else { return Ok(false) };
    let (Some(before), Some(after)) = (line.get(..caret.off), line.get(caret.off..)) else { return Ok(false) };
    let Some((open, close)) = EMPTY_PAIRS.into_iter().find(|(o, c)| before.ends_with(o) && after.starts_with(c)) else {
        return Ok(false);
    };
    let from = Pos { off: caret.off.saturating_sub(open.len()), ..caret };
    let to = Pos { off: caret.off.saturating_add(close.len()), ..caret };
    s.tab.doc.delete_range(from, to)?;
    s.tab.sel = Selection::caret(from);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Setting = Setting { brackets: true, markdown: true };

    #[test]
    fn brackets_close_except_before_a_word() {
        assert_eq!(plan("(", "a ", "", false, ON), Plan::Close(")"));
        assert_eq!(plan("(", "", "word", false, ON), Plan::Literal);
        assert_eq!(plan("(", "", " word", false, ON), Plan::Close(")"));
    }

    #[test]
    fn a_quote_after_a_word_is_an_apostrophe_or_a_closer() {
        assert_eq!(plan("\"", "said ", "", false, ON), Plan::Close("\""));
        assert_eq!(plan("\"", "said", "", false, ON), Plan::Literal);
        assert_eq!(plan("\"", "\"a", "\"", false, ON), Plan::StepOver);
    }

    #[test]
    fn a_closer_steps_over_only_a_closer_it_balances() {
        assert_eq!(plan(")", "(a", ")", false, ON), Plan::StepOver);
        assert_eq!(plan(")", "a", ")", false, ON), Plan::Literal, "that one closes nothing typed");
    }

    #[test]
    fn a_selection_is_wrapped() {
        assert_eq!(plan("[", "", "", true, ON), Plan::Wrap("[", "]"));
        assert_eq!(plan("*", "", "", true, ON), Plan::Wrap("*", "*"));
        assert_eq!(plan("=", "", "", true, ON), Plan::Wrap("=", "="));
    }

    #[test]
    fn markdown_closes_a_double_star_and_a_backtick() {
        assert_eq!(plan("*", "a *", "", false, ON), Plan::Close("**"));
        assert_eq!(plan("*", "a ", "", false, ON), Plan::Literal, "one star may be a bullet or a product");
        assert_eq!(plan("*", "**b", "**", false, ON), Plan::StepOver);
        assert_eq!(plan("`", "a ", "", false, ON), Plan::Close("`"));
        assert_eq!(plan("`", "a`b", "`", false, ON), Plan::StepOver);
        assert_eq!(plan("=", "a =", "", false, ON), Plan::Literal, "`a == b` is prose");
        assert_eq!(plan("`", "- ``", "", false, ON), Plan::Fence);
        assert_eq!(plan("`", "a ``", "", false, ON), Plan::Literal, "no fence starts in a line");
        assert_eq!(plan("`", "```", "", false, ON), Plan::Literal, "a longer fence");
    }

    #[test]
    fn each_setting_answers_for_its_own_characters() {
        let brackets = Setting { brackets: true, markdown: false };
        let markdown = Setting { brackets: false, markdown: true };
        assert_eq!(plan("`", "", "", false, brackets), Plan::Literal);
        assert_eq!(plan("(", "", "", false, markdown), Plan::Literal);
    }
}
