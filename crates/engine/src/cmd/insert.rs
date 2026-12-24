//! Inserting Markdown constructs at the caret: footnotes, callouts, math blocks, rules.
//!
//! Each is written so that Markdown reads what was meant, which is not always at the caret: a rule
//! keeps a blank line over it, or the text above would become a heading
//! (`a_rule_never_turns_the_text_above_into_a_heading`); a footnote's text goes to the end of the
//! note. In a code block all of them would be code, and are refused
//! (`inserts_that_would_break_a_fence_are_disabled_in_code`).

use pyrite_model::{BlockKind, Document, Pos};
use pyrite_render::footnote_def;
use serde_json::json;

use crate::cmd::lines::selected_lines;
use crate::cmd::text::delete_selection;
use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

/// A callout's type is one word of the note's source; longer is not a type anyone wrote.
const MAX_CALLOUT_TYPE: usize = 32;

params! {
    pub struct Callout {
        /// The callout's type (default: `note`).
        kind: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.insertFootnote", "Insert Footnote", "Home › Insert", insert_footnote)
            .note("the next free number at the caret, its definition at the end of the note, the caret in it"),
        CommandSpec::new("format.insertCallout", "Insert Callout", "Home › Insert", insert_callout)
            .note("the lines of the selection become the callout's")
            .example(r#"{"kind": "warning"}"#)
            .when(outside_code),
        CommandSpec::new("format.insertMath", "Insert Math Block", "Home › Insert", insert_math)
            .note("the selection becomes its content")
            .when(outside_code),
        CommandSpec::new("format.insertRule", "Insert Horizontal Rule", "Home › Insert", insert_rule)
            .when(outside_code),
    ]
}

/// A construct written inside a code block would be code, and would break a fence.
fn outside_code(s: &Session) -> Option<&'static str> {
    let in_code = s.tab.doc.block(s.tab.sel.focus.block).is_some_and(|b| b.kind == BlockKind::CodeBlock);
    in_code.then_some("the caret is in a code block")
}

/// The numbers footnotes of `line` use (`[^3]`, `[^3]: …`); named ones have none.
fn footnote_numbers(line: &str) -> impl Iterator<Item = u64> + '_ {
    line.match_indices("[^").filter_map(|(at, _)| {
        let (label, _) = line.get(at.saturating_add(2)..)?.split_once(']')?;
        label.parse().ok()
    })
}

fn next_footnote(doc: &Document) -> u64 {
    doc.blocks.iter().flat_map(|b| footnote_numbers(&b.text)).max().unwrap_or(0).saturating_add(1)
}

/// The reference after the selection, the definition on the note's last line (with the
/// definitions before it, else after a blank line), where the caret goes to write it.
fn insert_footnote(s: &mut Session, _: NoParams) -> CmdResult {
    let number = next_footnote(&s.tab.doc);
    let (_, after) = s.tab.sel.ordered();
    s.tab.doc.insert_text(after, &format!("[^{number}]"))?;
    let last = s.tab.doc.blocks.last().map_or("", |b| b.text.as_str());
    let gap = match last {
        "" => "",
        l if footnote_def(l).is_some() => "\n",
        _ => "\n\n",
    };
    let end = s.tab.doc.insert_text(s.tab.doc.end(), &format!("{gap}[^{number}]: "))?;
    s.tab.sel = Selection::caret(end);
    Ok(json!({"number": number, "caret": end}))
}

fn callout_type(kind: Option<String>) -> Result<String, CmdError> {
    let kind = kind.unwrap_or_else(|| "note".to_string());
    let valid = !kind.is_empty()
        && kind.len() <= MAX_CALLOUT_TYPE
        && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if valid { Ok(kind) } else { Err(CmdError::Params("`kind` is one word of letters, digits and dashes".into())) }
}

/// The selection's lines go in a callout under a new title line; the selection follows them.
fn insert_callout(s: &mut Session, v: Callout) -> CmdResult {
    const QUOTE: &str = "> ";
    let kind = callout_type(v.kind)?;
    let lines = selected_lines(s);
    for line in lines.clone() {
        s.tab.doc.insert_text(Pos::new(line, 0), QUOTE)?;
    }
    s.tab.doc.insert_text(Pos::new(lines.start, 0), &format!("{QUOTE}[!{kind}]\n"))?;
    for p in [&mut s.tab.sel.anchor, &mut s.tab.sel.focus] {
        if lines.contains(&p.block) {
            p.off = p.off.saturating_add(QUOTE.len());
        }
        p.block = p.block.saturating_add(1);
    }
    Ok(json!({"kind": kind, "blocks": [lines.start, lines.end.saturating_add(1)]}))
}

/// Replace the selection and start a new line where it was: what came before stays above,
/// what came after is left on the new line. `blank_above` keeps an empty line over it.
fn open_line(s: &mut Session, blank_above: bool) -> Result<Pos, CmdError> {
    delete_selection(s)?;
    let at = s.tab.sel.focus;
    let above_is_text = at.off > 0
        || at.block.checked_sub(1).and_then(|l| s.tab.doc.block(l)).is_some_and(|b| !b.text.trim().is_empty());
    let splits = usize::from(at.off > 0);
    let blank = usize::from(blank_above && above_is_text);
    let breaks = "\n".repeat(splits.saturating_add(blank));
    Ok(s.tab.doc.insert_text(at, &breaks)?)
}

/// The selection's lines go in a `$$` block; the selection follows them.
fn insert_math(s: &mut Session, _: NoParams) -> CmdResult {
    let lines = selected_lines(s);
    let last = lines.end.saturating_sub(1).max(lines.start);
    let end = s.tab.doc.block(last).map_or(0, |b| b.text.len());
    s.tab.doc.insert_text(Pos::new(last, end), "\n$$")?;
    s.tab.doc.insert_text(Pos::new(lines.start, 0), "$$\n")?;
    for p in [&mut s.tab.sel.anchor, &mut s.tab.sel.focus] {
        p.block = p.block.saturating_add(1);
    }
    Ok(json!({"caret": s.tab.sel.focus}))
}

/// `---` on a line of its own, the caret on the line after. A blank line over it, or the text
/// above would become a heading (`text` + `---` is CommonMark's setext heading).
fn insert_rule(s: &mut Session, _: NoParams) -> CmdResult {
    let open = open_line(s, true)?;
    let end = s.tab.doc.insert_text(open, "---\n")?;
    s.tab.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}
