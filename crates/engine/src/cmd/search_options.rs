//! The search pane's options (Obsidian's buttons over the results): the order of the notes found,
//! the query explained, the lines hidden or shown with more context, the results copied, the
//! selected text searched, the recent searches. Kept with the vault's options
//! ([`crate::options::SearchOptions`]); `search.global` follows them.

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::options::SearchSort;
use crate::params::Toggle;
use crate::shows::Shows;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct SetSort {
        order: SearchSort,
    }
}

crate::choice! {
    /// How each note found is written by `search.copyResults`.
    pub enum CopyFormat default Links {
        /// a link to it, as new links are written (`[[Note]]`)
        Links = "links",
        /// its path in the vault
        Paths = "paths",
        /// its name
        Names = "names",
    }
}

params! {
    pub struct CopyResults {
        /// Default: the search pane's query.
        query: Option<String>,
        format: Option<CopyFormat>,
        /// Each note's lines found under it.
        matches: Option<bool>,
    }
}

params! {
    pub struct Recent {
        /// A search to put first among them.
        add: Option<String>,
        /// Forget them.
        clear: Option<bool>,
    }
}

/// Most notes `search.copyResults` copies.
const MAX_COPIED: usize = 1_000;

pub(crate) fn specs() -> Vec<CommandSpec> {
    let loc = "Search › Options";
    vec![
        CommandSpec::new("search.setSort", "Change Sort Order", loc, set_sort)
            .note("the order of the notes found: by name (A to Z, Z to A), modified or created time (new to old, old to new)")
            .example(r#"{"order": "modifiedNew"}"#)
            .keeps_document(),
        CommandSpec::new("search.setExplain", "Explain Search Term", loc, set_explain)
            .note("the query in words over the results (search.global answers `explain`)")
            .keeps_document(),
        CommandSpec::new("search.setCollapsed", "Collapse Results", loc, set_collapsed)
            .note("only the notes found show, not their lines")
            .keeps_document(),
        CommandSpec::new("search.setContext", "Show More Context", loc, set_context)
            .note("each line found shows with the lines around it")
            .keeps_document(),
        CommandSpec::new("search.setIgnoreAccents", "Ignore Accents", loc, set_ignore_accents)
            .note("`e` finds `é`, `è`, `ê`: accents and other marks on a letter are left aside")
            .keeps_document(),
        CommandSpec::new("search.setMeaning", "Search by Meaning", loc, set_meaning)
            .note("under the notes the words found, those near in meaning, when a model reads the vault's notes (Settings › Embeddings); on at first")
            .keeps_document(),
        CommandSpec::new("search.copyResults", "Copy Search Results", loc, copy_results)
            .note("the notes found as a list (links, paths or names), in the pane's order, to the clipboard")
            .example(r#"{"query": "Pyrite", "format": "links"}"#)
            .shows(Shows::Clipboard)
            .keeps_document(),
        CommandSpec::new("search.selection", "Search the Selected Text", loc, search_selection)
            .note("the selected text, as an exact phrase, in the search pane")
            .shows(Shows::SearchField)
            .keeps_document(),
        CommandSpec::new("search.recent", "Recent Searches", loc, recent)
            .note("the searches made lately, most recent first; `add` puts one first, `clear` forgets them")
            .example(r#"{"add": "entropy"}"#)
            .keeps_document(),
    ]
}

/// The options changed: saved with the vault's (best effort), answered with the report.
fn saved(s: &Session, mut answer: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = answer.as_object_mut() {
        o.insert("saved".into(), report);
    }
    Ok(answer)
}

fn set_sort(s: &mut Session, v: SetSort) -> CmdResult {
    s.options.search.sort = v.order;
    saved(s, json!({"sort": v.order}))
}

fn set_explain(s: &mut Session, v: Toggle) -> CmdResult {
    let o = &mut s.options.search;
    o.explain = v.value.unwrap_or(!o.explain);
    let on = o.explain;
    saved(s, json!({"explain": on}))
}

fn set_ignore_accents(s: &mut Session, v: Toggle) -> CmdResult {
    let o = &mut s.options.search;
    o.ignore_accents = v.value.unwrap_or(!o.ignore_accents);
    let on = o.ignore_accents;
    saved(s, json!({"ignoreAccents": on}))
}

fn set_meaning(s: &mut Session, v: Toggle) -> CmdResult {
    let o = &mut s.options.search;
    o.words_only = !v.value.unwrap_or(o.words_only);
    let on = !o.words_only;
    saved(s, json!({"meaning": on}))
}

fn set_collapsed(s: &mut Session, v: Toggle) -> CmdResult {
    let o = &mut s.options.search;
    o.collapsed = v.value.unwrap_or(!o.collapsed);
    let on = o.collapsed;
    saved(s, json!({"collapsed": on}))
}

fn set_context(s: &mut Session, v: Toggle) -> CmdResult {
    let o = &mut s.options.search;
    o.context = v.value.unwrap_or(!o.context);
    let on = o.context;
    saved(s, json!({"context": on}))
}

fn copy_results(s: &mut Session, v: CopyResults) -> CmdResult {
    let query = v.query.unwrap_or_else(|| s.search_query.clone());
    if query.trim().is_empty() {
        return Err(CmdError::Params("nothing searched yet: give `query`".into()));
    }
    let shape = super::search::Shape { sort: s.options.search.sort, file: s.search_file.clone(), ..Default::default() };
    let found = super::search::search_shaped(s, &query, false, MAX_COPIED, shape)?;
    let format = v.format.unwrap_or_default();
    let with_lines = v.matches == Some(true);
    let mut out = String::new();
    let results = found.get("results").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    for r in results {
        let path = r.get("path").and_then(Value::as_str).unwrap_or("");
        let name = r.get("name").and_then(Value::as_str).unwrap_or("");
        let item = match format {
            CopyFormat::Links => match VaultPath::new(path) {
                Ok(note) => super::links::written_link(s, &super::links::link_text(s, &note)),
                Err(_) => name.to_string(),
            },
            CopyFormat::Paths => path.to_string(),
            CopyFormat::Names => name.to_string(),
        };
        out.push_str(&format!("- {item}\n"));
        if with_lines {
            for m in r.get("matches").and_then(Value::as_array).into_iter().flatten() {
                let text = m.get("text").and_then(Value::as_str).unwrap_or("").trim();
                if !text.is_empty() {
                    out.push_str(&format!("    - {text}\n"));
                }
            }
        }
    }
    if results.is_empty() {
        return Err(CmdError::Failed("no notes found to copy".into()));
    }
    Ok(json!({"query": query, "count": results.len(), "text": out}))
}

fn search_selection(s: &mut Session, _: crate::params::NoParams) -> CmdResult {
    let selected = s.selected_text();
    let text = selected.trim();
    if text.is_empty() || text.contains('\n') {
        return Err(CmdError::Disabled("select some text on one line first".into()));
    }
    // An exact phrase: the words together, as selected (a quote inside can't be searched).
    let text: String = text.chars().filter(|c| *c != '"').take(crate::options::MAX_QUERY_CHARS).collect();
    let query = if text.contains(char::is_whitespace) { format!("\"{text}\"") } else { text };
    s.run("workspace.showSearch", &json!({"query": query}))
}

fn recent(s: &mut Session, v: Recent) -> CmdResult {
    let changed = v.clear == Some(true) || v.add.as_deref().is_some_and(|a| !a.trim().is_empty());
    if v.clear == Some(true) {
        s.options.search.recent.clear();
    }
    if let Some(q) = v.add.as_deref() {
        s.options.search.remember(q);
    }
    let answer = json!({"recent": s.options.search.recent});
    if changed { saved(s, answer) } else { Ok(answer) }
}
