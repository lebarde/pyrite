//! A note's whole text written, and a note opened at a line: what the modules and the extensions need
//! besides [`crate::cmd::notes`] (read, edited, created by its path). Written, the note in the active
//! tab changes there: its step can be undone, and only the lines that differ change, so the caret and
//! the folds stay. Another one is written to its file, its former text kept by File Recovery
//! (`crate::rewrite`).

use std::sync::Arc;

use pyrite_formats::Format;
use pyrite_model::{Document, Pos};
use serde_json::json;

use crate::cmd::notes::{has_vault, note, text_of};
use crate::shows::Shows;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct WriteNote {
        /// Its path in the vault, such as `Folder/Note.md`.
        path: String,
        /// Its whole text, its properties included.
        text: String,
    }
}

params! {
    pub struct OpenAt {
        /// Its path in the vault, such as `Folder/Note.md`.
        path: String,
        /// The line of its file, from 0.
        line: usize,
        new_tab: Option<bool>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("note.write", "Write a Note", "File", write)
            .icon("edit")
            .not_in_palette()
            .note("the whole text of a note that is there; in the active tab, one undo step, only the lines that differ changed; elsewhere the file is written, its former text kept in File Recovery first")
            .example(r##"{"path": "Projects/Plan.md", "text": "# Plan\n"}"##)
            .when(has_vault)
            .files(),
        CommandSpec::new("note.openAt", "Open a Note at a Line", "File", open_at)
            .icon("file-text")
            .not_in_palette()
            .note("the caret at the end of the file's line, counted from 0, properties included")
            .example(r#"{"path": "Projects/Plan.md", "line": 0}"#)
            .when(has_vault)
            .shows(Shows::Reveal)
            .loads(),
    ]
}

/// Make `doc` say `text`: the lines at the start and at the end that are the same stay the very
/// same, with their folds. Answers whether anything changed.
fn become_text(doc: &mut Document, text: &str) -> Result<bool, CmdError> {
    let new = pyrite_formats::read(Format::Markdown, text.as_bytes())?;
    let (old, came) = (&doc.blocks, new.blocks);
    let same = |a: &Arc<pyrite_model::Block>, b: &Arc<pyrite_model::Block>| a.text == b.text && a.kind == b.kind;
    let start = old.iter().zip(&came).take_while(|(a, b)| same(a, b)).count();
    let room = old.len().min(came.len()).saturating_sub(start);
    let end = old.iter().rev().zip(came.iter().rev()).take(room).take_while(|(a, b)| same(a, b)).count();
    let (gone, added) = (start..old.len().saturating_sub(end), start..came.len().saturating_sub(end));
    let properties = doc.frontmatter != new.frontmatter || doc.source.frontmatter != new.source.frontmatter;
    if gone.is_empty() && added.is_empty() && !properties {
        return Ok(false);
    }
    let added: Vec<_> = came.into_iter().skip(added.start).take(added.len()).collect();
    doc.blocks.splice(gone, added);
    if properties {
        doc.frontmatter = new.frontmatter;
        doc.source.frontmatter = new.source.frontmatter;
    }
    doc.ensure_nonempty();
    Ok(true)
}

fn write(s: &mut Session, v: WriteNote) -> CmdResult {
    if v.text.len() > pyrite_model::MAX_DOC_BYTES {
        return Err(CmdError::Params("`text` is too long for a note".into()));
    }
    let note = note(s, &v.path)?;
    let done = crate::rewrite::each_note(s, [note.clone()], |doc| become_text(doc, &v.text).map(usize::from))?;
    if let Some(why) = done.failed.into_iter().next() {
        return Err(CmdError::Failed(why));
    }
    Ok(json!({"path": note.as_str(), "changed": done.changes > 0}))
}

fn open_at(s: &mut Session, v: OpenAt) -> CmdResult {
    let note = note(s, &v.path)?;
    if s.open_note().as_deref() != Some(note.as_str()) {
        s.run("file.open", &json!({"path": note.as_str(), "newTab": v.new_tab}))?;
        s.loaded = true;
    }
    // The document's lines start after the properties.
    let block = v.line.saturating_sub(pyrite_extend::first_line(&text_of(s, &note)?));
    let block = block.min(s.tab.doc.blocks.len().saturating_sub(1));
    let end = s.tab.doc.block(block).map_or(0, |b| b.text.len());
    s.tab.sel = Selection::caret(Pos::new(block, end));
    Ok(json!({"path": note.as_str(), "block": block}))
}
