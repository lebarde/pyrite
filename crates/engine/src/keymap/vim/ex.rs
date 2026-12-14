//! Vim's command line (`:`): a range of lines, then a command (`:help cmdline-ranges`). The
//! commands of a note editor are here: `:w`, `:q`, `:wq` (`:x`), `:{n}`, `:s`, `:d`, `:y`,
//! `:noh`. Anything else is refused with its name, as Vim does.

use pyrite_model::Pos;
use serde_json::json;

use super::super::edit;
use super::super::motion::{first_non_blank, line, line_len};
use super::super::{Span, State};
use super::pattern;
use super::{STEP, Search};
use crate::{CmdError, Selection, Session};

/// The longest command line taken, in bytes.
pub const MAX_LINE: usize = pattern::MAX_PATTERN * 3;

fn failed(why: impl Into<String>) -> CmdError {
    CmdError::Failed(why.into())
}

/// Run the command line `text` (what was typed after `:`).
pub(super) fn run(s: &mut Session, st: &mut State, text: &str) -> Result<(), CmdError> {
    if text.len() > MAX_LINE {
        return Err(failed(format!("a command line is at most {MAX_LINE} bytes")));
    }
    let mut rest = text.trim_start();
    let range = range(s, st, &mut rest)?;
    let rest = rest.trim_start();
    let name: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
    let args = rest.get(name.len()..).unwrap_or("");
    let args = args.strip_prefix('!').unwrap_or(args).trim_start();
    let caret = s.tab.sel.focus.block;
    let (first, last) = range.unwrap_or((caret, caret));
    match name.as_str() {
        // `:5`: to that line.
        "" if range.is_some() => {
            s.tab.sel = Selection::caret(first_non_blank(&s.tab.doc, last));
            Ok(())
        }
        "" => Ok(()),
        "w" | "write" => s.run("file.save", &json!({})).map(|_| ()),
        // `!` changes nothing: Pyrite keeps the note whatever closes it.
        "q" | "quit" | "clo" | "close" => close(s),
        "wq" | "x" | "xit" | "exit" => {
            s.run("file.save", &json!({}))?;
            close(s)
        }
        "s" | "substitute" => substitute(s, st, (first, last), args),
        "d" | "delete" | "y" | "yank" => {
            let span = Span { start: Pos::new(first, 0), end: Pos::new(last, 0), lines: true };
            let taken = edit::text_of(&s.tab.doc, span)?;
            let register = args.chars().next().filter(|c| super::super::registers::is_name(*c));
            let yank = name.starts_with('y');
            st.registers.store(register, taken, yank);
            if !yank {
                s.one_step(STEP, |s| {
                    let at = edit::delete(&mut s.tab.doc, span)?;
                    s.tab.sel = Selection::caret(at);
                    Ok(())
                })?;
            }
            Ok(())
        }
        // The matches aren't highlighted until the next search (or `n`).
        "noh" | "nohlsearch" => {
            st.vim.highlighted = None;
            Ok(())
        }
        "let" => st.vim.maps.let_(args).map_err(failed),
        other => match st.vim.maps.command(other, args) {
            Ok(true) => Ok(()),
            Ok(false) => Err(failed(format!("not an editor command: {}", other.chars().take(40).collect::<String>()))),
            Err(e) => Err(failed(e)),
        },
    }
}

/// A line of a `.vimrc`: a mapping command or `let mapleader`.
pub(super) fn mapping(st: &mut State, line: &str) -> Result<(), String> {
    let name: String = line.chars().take_while(char::is_ascii_alphabetic).collect();
    let after = line.get(name.len()..).unwrap_or_default();
    let args = after.strip_prefix('!').unwrap_or(after).trim_start();
    if name == "let" {
        return st.vim.maps.let_(args);
    }
    st.vim.maps.command(&name, args).and_then(|ok| if ok { Ok(()) } else { Err("not a mapping".into()) })
}

/// `:q`: the tab closes.
fn close(s: &mut Session) -> Result<(), CmdError> {
    s.run("workspace.closeTab", &json!({})).map(|_| ())
}

/// The range at the start of `rest` (`%`, `5`, `.,$`, `'<,'>`, `'a,+2`), taken from it, as the
/// first and last lines, in order. `None` when there is none.
fn range(s: &Session, st: &State, rest: &mut &str) -> Result<Option<(usize, usize)>, CmdError> {
    let last = s.tab.doc.blocks.len().saturating_sub(1);
    if let Some(after) = rest.strip_prefix('%') {
        *rest = after;
        return Ok(Some((0, last)));
    }
    let Some(a) = address(s, st, rest)? else { return Ok(None) };
    let b = match rest.strip_prefix(',') {
        Some(after) => {
            *rest = after;
            address(s, st, rest)?.unwrap_or(a)
        }
        None => a,
    };
    Ok(Some((a.min(b).min(last), a.max(b).min(last))))
}

/// One line's address: a number, `.`, `$`, a mark (`'a`, `'<`), with `+n` or `-n` after it.
fn address(s: &Session, st: &State, rest: &mut &str) -> Result<Option<usize>, CmdError> {
    let caret = s.tab.sel.focus.block;
    let last = s.tab.doc.blocks.len().saturating_sub(1);
    let digits = |t: &str| t.chars().take_while(char::is_ascii_digit).count();
    let mut base = if let Some(after) = rest.strip_prefix('.') {
        *rest = after;
        Some(caret)
    } else if let Some(after) = rest.strip_prefix('$') {
        *rest = after;
        Some(last)
    } else if let Some(after) = rest.strip_prefix('\'') {
        let mark = after.chars().next().ok_or_else(|| failed("a mark's name is missing after '"))?;
        *rest = after.get(mark.len_utf8()..).unwrap_or("");
        Some(st.vim.mark(s, mark).ok_or_else(|| failed(format!("no mark {mark}")))?.block)
    } else {
        let n = digits(rest);
        if n > 0 {
            let number: usize = rest.get(..n).and_then(|d| d.parse().ok()).unwrap_or(usize::MAX);
            *rest = rest.get(n..).unwrap_or("");
            Some(number.saturating_sub(1))
        } else {
            None
        }
    };
    // `+2`, `-1` after an address, or alone (from the caret's line).
    while let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-') {
        let after = rest.get(1..).unwrap_or("");
        let n = digits(after);
        let step: usize = if n == 0 { 1 } else { after.get(..n).and_then(|d| d.parse().ok()).unwrap_or(usize::MAX) };
        *rest = after.get(n..).unwrap_or("");
        let from = base.unwrap_or(caret);
        base = Some(if sign == '+' { from.saturating_add(step) } else { from.saturating_sub(step) });
    }
    Ok(base.map(|b| b.min(last)))
}

/// The parts of `:s/pattern/replacement/flags`, split on the delimiter (the character after
/// `s`); a backslash before it keeps it in the part.
fn parts(args: &str) -> Option<(String, String, String)> {
    let mut chars = args.chars();
    let delim = chars.next().filter(|c| !c.is_alphanumeric() && *c != '\\' && *c != '"' && !c.is_whitespace())?;
    let mut parts = vec![String::new()];
    while let Some(c) = chars.next() {
        if c == delim && parts.len() < 3 {
            parts.push(String::new());
            continue;
        }
        let part = parts.last_mut()?;
        if c == '\\' {
            match chars.next() {
                Some(n) if n == delim => part.push(n),
                Some(n) => {
                    part.push('\\');
                    part.push(n);
                }
                None => part.push('\\'),
            }
        } else {
            part.push(c);
        }
    }
    let mut it = parts.into_iter();
    Some((it.next().unwrap_or_default(), it.next().unwrap_or_default(), it.next().unwrap_or_default()))
}

/// Vim's replacement in the `regex` crate's: `&` the match, `\1`…`\9` the groups, `\r` and
/// `\n` a line break, `\&` a `&`.
fn replacement(vim: &str) -> String {
    let mut out = String::new();
    let mut chars = vim.chars();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("${0}"),
            '$' => out.push_str("$$"),
            '\\' => match chars.next() {
                Some(d @ '0'..='9') => {
                    out.push_str("${");
                    out.push(d);
                    out.push('}');
                }
                Some('r' | 'n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('$') => out.push_str("$$"),
                Some(other) => out.push(other),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

/// `:s/pattern/replacement/[g][i]` on the lines `first..=last`: the first match of each line
/// (every one with `g`). An empty pattern is the last search's. One step of undo; the caret on
/// the last line changed.
fn substitute(s: &mut Session, st: &mut State, (first, last): (usize, usize), args: &str) -> Result<(), CmdError> {
    let (pattern, with, flags) = parts(args).ok_or_else(|| failed("write :s/pattern/replacement/"))?;
    let pattern = if pattern.is_empty() {
        st.vim.last_search.as_ref().map(|l| l.pattern.clone()).ok_or_else(|| failed("no pattern searched before"))?
    } else {
        pattern
    };
    let flagged = if flags.contains('i') { format!(r"{pattern}\c") } else { pattern.clone() };
    let re = pattern::compile(&flagged).map_err(|e| failed(e.0))?;
    st.vim.searched(Search { pattern, forward: true });
    let with = replacement(&with);
    let all = flags.contains('g');
    let mut changed = None;
    s.one_step(STEP, |s| {
        // From the bottom up: a replacement with line breaks adds lines under the one it is in.
        for b in (first..=last.min(s.tab.doc.blocks.len().saturating_sub(1))).rev() {
            let text = line(&s.tab.doc, b);
            let new = if all { re.replace_all(text, with.as_str()) } else { re.replace(text, with.as_str()) };
            if new != text {
                let new = new.into_owned();
                s.tab.doc.delete_range(Pos::new(b, 0), Pos::new(b, line_len(&s.tab.doc, b)))?;
                s.tab.doc.insert_text(Pos::new(b, 0), &new)?;
                changed = Some(changed.map_or(b, |c: usize| c.max(b)));
            }
        }
        if let Some(b) = changed {
            s.tab.sel = Selection::caret(first_non_blank(&s.tab.doc, b));
        }
        Ok(())
    })?;
    match changed {
        Some(_) => Ok(()),
        None => Err(failed("pattern not found")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitute_parts_and_replacements() {
        assert_eq!(parts("/a\\/b/c/g"), Some(("a/b".into(), "c".into(), "g".into())));
        assert_eq!(parts("#x#y"), Some(("x".into(), "y".into(), "".into())));
        assert_eq!(parts("abc"), None, "a letter is no delimiter");
        assert_eq!(replacement(r"[&] \1 \& $"), "[${0}] ${1} & $$");
        assert_eq!(replacement(r"a\rb"), "a\nb");
    }
}
