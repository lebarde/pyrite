//! Whole-document queries and edits, mostly for agents: they can check their work through
//! `document.inspect` without a screenshot.

use serde_json::{Value, json};

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct Text {
        /// The whole text, in Markdown (lines become blocks).
        text: String,
    }
}

params! {
    pub struct Title {
        /// At most 1000 characters.
        title: String,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("document.getText", "Get Text", "Agents", get_text).keeps_document(),
        CommandSpec::new("document.inspect", "Inspect Document", "Agents", inspect).keeps_document(),
        CommandSpec::new("document.outline", "Outline", "View › Outline", outline)
            .note("the note's headings in order: level, text, block; `current`: the heading the caret is under")
            .keeps_document(),
        CommandSpec::new("document.setText", "Set Text", "Agents", set_text)
            .not_in_palette()
            .example(r#"{"text": "One\nTwo"}"#),
        CommandSpec::new("document.setTitle", "Set Title", "File › Properties", set_title)
            .example(r#"{"title": "Notes"}"#),
    ]
}

fn get_text(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"text": s.tab.doc.plain_text()}))
}

fn inspect(s: &mut Session, _: NoParams) -> CmdResult {
    let blocks: Vec<Value> =
        s.tab.doc.blocks.iter().enumerate().map(|(i, b)| json!({"index": i, "text": b.text, "kind": b.kind})).collect();
    Ok(json!({
        "title": s.tab.doc.title,
        "blocks": blocks,
        "selection": s.tab.sel,
        "selectedText": s.selected_text(),
        "words": s.tab.doc.word_count(),
        "dirty": s.tab.dirty,
        "path": s.tab.path,
        "undo": s.undo_labels(),
    }))
}

fn set_text(s: &mut Session, a: Text) -> CmdResult {
    s.tab.doc.set_text(&a.text)?;
    s.tab.sel = Selection::caret(s.tab.doc.end());
    Ok(json!({"blocks": s.tab.doc.blocks.len()}))
}

fn set_title(s: &mut Session, a: Title) -> CmdResult {
    let t = a.title.as_str();
    if t.chars().count() > 1000 {
        return Err(CmdError::Params("`title` is limited to 1000 characters".into()));
    }
    s.tab.doc.title = t.to_string();
    Ok(json!({"title": t}))
}

/// A heading's text without its `#`s, closing `#`s and spaces.
pub fn heading_text(block: &pyrite_model::Block) -> String {
    pyrite_model::line::heading_title(block.content()).to_string()
}

/// A heading's text as a link names it: what a link can't hold (`#`, `|`, `^`, `[`, `]`)
/// becomes a space, and runs of spaces one.
pub fn heading_anchor(title: &str) -> String {
    let spaced: String =
        title.chars().map(|c| if matches!(c, '#' | '|' | '^' | '[' | ']') { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The headings of a document: (level, text, block).
pub fn headings(doc: &pyrite_model::Document) -> Vec<(u8, String, usize)> {
    doc.blocks.iter().enumerate().filter_map(|(i, b)| b.kind.heading_level().map(|l| (l, heading_text(b), i))).collect()
}

/// A footnote as the footnotes view lists it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Footnote {
    /// Its number in Reading view (the order of its first reference).
    pub number: usize,
    /// What the note calls it.
    pub label: String,
    /// Its definition's text.
    pub text: String,
    /// Its definition's line.
    pub line: usize,
}

/// The note's footnotes that are referred to and defined, in the order Reading view numbers them.
pub fn footnotes(doc: &pyrite_model::Document) -> Vec<Footnote> {
    pyrite_render::footnote::footnotes(doc)
        .notes
        .into_iter()
        .map(|n| {
            let def = doc.blocks.get(n.def).map_or("", |b| b.text.as_str());
            let text = pyrite_render::footnote_def(def).and_then(|(_, end)| def.get(end..)).unwrap_or("");
            Footnote { number: n.number, label: n.label, text: text.trim().to_string(), line: n.def }
        })
        .collect()
}

fn outline(s: &mut Session, _: NoParams) -> CmdResult {
    let hs = headings(&s.tab.doc);
    let caret = s.tab.sel.focus.block;
    let current = hs.iter().rposition(|(_, _, b)| *b <= caret);
    let items: Vec<Value> =
        hs.iter().map(|(level, text, block)| json!({"level": level, "text": text, "block": block})).collect();
    Ok(json!({"headings": items, "current": current}))
}
