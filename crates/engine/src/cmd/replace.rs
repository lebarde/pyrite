//! Replace across the vault: what the search pane highlights (`search.global`'s language)
//! becomes the replacement, in every note the query matches. `search.previewReplace` counts
//! first: the window shows that before asking. The text is literal (`$1` means `$1`).
//!
//! Nothing here can be undone in one step, so each rewritten note first leaves a snapshot in
//! its File Recovery history. The open note changes in the editor, as one undo step, and is
//! saved like any edit. A note that can't be read or written is listed and left as it was.

use pyrite_model::{Document, Pos, VaultPath};
use serde_json::{Value, json};

use crate::cmd::search::{note_matches, vault_notes};
use crate::query::Query;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

/// Most notes listed by a preview.
const MAX_LISTED: usize = 1_000;

params! {
    /// How many matches a replace would change, by note.
    pub struct Preview {
        /// What to look for, as in Search in Vault.
        query: String,
        case_sensitive: Option<bool> = false,
    }
}

params! {
    pub struct ReplaceAll {
        /// What to look for, as in Search in Vault: what it highlights is replaced.
        query: String,
        /// What replaces it, as written, on one line.
        replace: String,
        case_sensitive: Option<bool> = false,
    }
}

fn needs_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() { Some("no vault is open") } else { None }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("search.previewReplace", "Preview Replace in Vault", "Search › Vault", preview)
            .example(r#"{"query": "colour"}"#)
            .keeps_document()
            .when(needs_vault),
        CommandSpec::new("search.replaceAll", "Replace in Vault", "Search › Vault", replace_all)
            .note("each rewritten note first leaves a snapshot in its File Recovery history")
            .example(r#"{"query": "colour", "replace": "color"}"#)
            .when(needs_vault),
    ]
}

/// A query that has text to replace.
fn parse(raw: &str, case_sensitive: Option<bool>) -> Result<Query, CmdError> {
    let q = Query::parse(raw, case_sensitive.unwrap_or(false));
    if let Some(e) = &q.error {
        return Err(CmdError::Params(e.clone()));
    }
    if !q.has_content_terms() {
        return Err(CmdError::Params("`query` has no text to replace".into()));
    }
    Ok(q)
}

/// What a replace finds in `doc`: the matches it can change, and the lines holding one it
/// can't place (see [`Query::spans`]).
fn count(doc: &Document, q: &Query) -> (usize, usize) {
    let (mut found, mut unplaced) = (0usize, 0usize);
    for b in &doc.blocks {
        match q.spans(&b.text) {
            Some(spans) => found = found.saturating_add(spans.len()),
            None => unplaced = unplaced.saturating_add(1),
        }
    }
    (found, unplaced)
}

/// Each note the query matches, with what [`count`] finds in it (notes with nothing to change
/// are left out). The notes are read in parallel: a query reads the whole vault.
fn plan(s: &Session, q: &Query) -> Vec<(VaultPath, usize, usize)> {
    // What search leaves out (excluded files), replace leaves alone.
    let excluded = crate::excluded::Filter::of(s);
    let mut notes = vault_notes(s);
    notes.retain(|n| !excluded.hides(n.as_str()));
    let root = s.vault_root.clone();
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    let (access, tab_doc, graph) = (&s.access, &s.tab.doc, &s.graph);
    let examine = |note: &VaultPath| -> Option<(VaultPath, usize, usize)> {
        let loaded;
        let doc = if active.as_ref() == Some(note) {
            tab_doc
        } else {
            loaded = io::open_path(access, &root.as_ref()?.join(note.as_str())).ok()?.0;
            &loaded
        };
        if !note_matches(q, graph, note, doc) {
            return None;
        }
        let (found, unplaced) = count(doc, q);
        (found > 0 || unplaced > 0).then(|| (note.clone(), found, unplaced))
    };
    crate::parallel::map(&notes, &examine).into_iter().flatten().collect()
}

fn preview(s: &mut Session, v: Preview) -> CmdResult {
    let q = parse(&v.query, v.case_sensitive)?;
    let found = plan(s, &q);
    let matches: usize = found.iter().map(|(_, n, _)| *n).sum();
    let unplaced: usize = found.iter().map(|(_, _, u)| *u).sum();
    let listed: Vec<Value> =
        found.iter().take(MAX_LISTED).map(|(p, n, _)| json!({"path": p.as_str(), "matches": n})).collect();
    Ok(json!({"notes": found.len(), "matches": matches, "unplaced": unplaced, "files": listed}))
}

/// Replace what the query finds in `doc`. Each line from its end, so that the places found
/// stay right.
fn rewrite(doc: &mut Document, q: &Query, with: &str) -> Result<usize, CmdError> {
    let mut done = 0usize;
    for i in 0..doc.blocks.len() {
        let spans = doc.block(i).and_then(|b| q.spans(&b.text)).unwrap_or_default();
        for (a, b) in spans.into_iter().rev() {
            let start = Pos::new(i, a);
            doc.delete_range(start, Pos::new(i, b))?;
            doc.insert_text(start, with)?;
            done = done.saturating_add(1);
        }
    }
    Ok(done)
}

fn replace_all(s: &mut Session, v: ReplaceAll) -> CmdResult {
    let q = parse(&v.query, v.case_sensitive)?;
    let with = v.replace.as_str();
    // A block is one line: a line break in the replacement would corrupt the document.
    if with.contains(['\n', '\r']) {
        return Err(CmdError::Params("`replace` is one line (no line break)".into()));
    }
    let found = plan(s, &q);
    let unplaced: usize = found.iter().map(|(_, _, u)| *u).sum();
    let notes = found.into_iter().filter(|(_, n, _)| *n > 0).map(|(note, _, _)| note);
    let done = crate::rewrite::each_note(s, notes, |doc| rewrite(doc, &q, with))?;
    let mut answer = done.json("matches");
    if let Some(o) = answer.as_object_mut() {
        o.insert("unplaced".into(), json!(unplaced));
    }
    Ok(answer)
}
