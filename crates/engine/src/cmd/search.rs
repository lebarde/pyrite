//! Search and navigation commands: find in file, replace, tag search, and quick switcher.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use pyrite_model::{Pos, VaultItem, VaultPath};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, p};

const MAX_SEARCH_RESULTS: usize = 1_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("find.find", "Find in File", "Search › In File", find_in_file)
            .key("Mod+F")
            .params(r#"{"query": string, "caseSensitive"?: bool}"#)
            .example(r#"{"query": "Pyrite"}"#)
            .pure(),
        CommandSpec::new("find.replace", "Replace in File", "Search › In File", replace_in_file)
            .key("Mod+H")
            .params(r#"{"find": string, "replace": string, "all"?: bool, "caseSensitive"?: bool}"#)
            .example(r#"{"find": "Pyrite", "replace": "Pyrite App", "all": false}"#),
        CommandSpec::new("search.tags", "Search Tags", "Search › Tags", search_tags)
            .params(r#"{"tag"?: string}"#)
            .example(r#"{"tag": "project"}"#)
            .pure(),
        CommandSpec::new("nav.quickSwitcher", "Open Quick Switcher", "Search › Quick Switcher", quick_switcher)
            .key("Mod+O")
            .params(r#"{"query"?: string}"#)
            .example(r#"{"query": "Note"}"#)
            .pure(),
        CommandSpec::new("search.global", "Search in Vault", "Search › Vault", search_global)
            .key("Mod+Shift+F")
            .params(r#"{"query": string, "caseSensitive"?: bool}"#)
            .example(r#"{"query": "Pyrite"}"#)
            .pure(),
    ]
}

fn search_global(s: &mut Session, v: &Value) -> CmdResult {
    let query = p::req_str(v, "query")?;
    if query.is_empty() {
        return Err(CmdError::Params("`query` cannot be empty".into()));
    }
    let case_sensitive = p::bool(v, "caseSensitive").unwrap_or(false);
    let query_cmp = if case_sensitive { query.to_string() } else { query.to_lowercase() };

    let mut notes = Vec::new();
    if let Some(root) = &s.vault_root
        && let Ok(tree) = io::scan_vault(&s.access, root)
    {
        collect_notes(&tree, &mut notes);
    }
    if notes.is_empty() {
        for n in s.graph.outgoing.keys() {
            notes.push(n.clone());
        }
    }

    let mut results = Vec::new();

    // Check active document if not already in notes
    let active_matches = {
        let content = s.doc.plain_text();
        let mut m = Vec::new();
        for (line_idx, line) in content.lines().enumerate() {
            let matches_line =
                if case_sensitive { line.contains(query) } else { line.to_lowercase().contains(&query_cmp) };
            if matches_line {
                m.push(json!({
                    "line": line_idx + 1,
                    "text": line.trim(),
                }));
            }
        }
        m
    };
    if !active_matches.is_empty() {
        let active_path = s.path.clone().unwrap_or_else(|| std::path::PathBuf::from(format!("{}.md", s.doc.title)));
        results.push(json!({
            "path": active_path,
            "matches": active_matches,
        }));
    }

    for note_path in &notes {
        if results.len() >= MAX_SEARCH_RESULTS {
            break;
        }
        if s.path.as_ref().is_some_and(|p| p.ends_with(note_path.as_str())) {
            continue;
        }
        let p = match &s.vault_root {
            Some(root) => root.join(note_path.as_str()),
            None => std::path::PathBuf::from(note_path.as_str()),
        };
        let (content, resolved_path) = match io::open_path(&s.access, &p) {
            Ok((doc, rp)) => (doc.plain_text(), rp),
            Err(_) => continue,
        };

        let mut matches = Vec::new();
        for (line_idx, line) in content.lines().enumerate() {
            let matches_line =
                if case_sensitive { line.contains(query) } else { line.to_lowercase().contains(&query_cmp) };
            if matches_line {
                matches.push(json!({
                    "line": line_idx + 1,
                    "text": line.trim(),
                }));
            }
        }

        if !matches.is_empty() {
            results.push(json!({
                "path": resolved_path,
                "matches": matches,
            }));
        }
    }

    Ok(json!({
        "query": query,
        "count": results.len(),
        "results": results,
    }))
}

fn find_in_file(s: &mut Session, v: &Value) -> CmdResult {
    let query = p::req_str(v, "query")?;
    if query.is_empty() {
        return Err(CmdError::Params("`query` cannot be empty".into()));
    }
    let case_sensitive = p::bool(v, "caseSensitive").unwrap_or(false);

    let mut matches = Vec::new();
    let query_cmp = if case_sensitive { query.to_string() } else { query.to_lowercase() };

    for (blk_idx, blk) in s.doc.blocks.iter().enumerate() {
        let text = blk.text.as_str();
        if case_sensitive {
            for (off, _) in text.match_indices(query) {
                if matches.len() >= MAX_SEARCH_RESULTS {
                    break;
                }
                matches.push(json!({
                    "block": blk_idx,
                    "off": off,
                    "len": query.len(),
                    "text": text,
                }));
            }
        } else {
            let lower_text = text.to_lowercase();
            for (off, _) in lower_text.match_indices(&query_cmp) {
                if matches.len() >= MAX_SEARCH_RESULTS {
                    break;
                }
                matches.push(json!({
                    "block": blk_idx,
                    "off": off,
                    "len": query.len(),
                    "text": text,
                }));
            }
        }
    }

    // If matches found, select the first match
    if let Some(first) = matches.first() {
        let blk = first.get("block").and_then(Value::as_u64).unwrap_or(0) as usize;
        let off = first.get("off").and_then(Value::as_u64).unwrap_or(0) as usize;
        let len = first.get("len").and_then(Value::as_u64).unwrap_or(0) as usize;
        s.sel = Selection { anchor: Pos::new(blk, off), focus: Pos::new(blk, off.saturating_add(len)) };
    }

    Ok(json!({
        "query": query,
        "count": matches.len(),
        "matches": matches,
    }))
}

fn replace_in_file(s: &mut Session, v: &Value) -> CmdResult {
    let find_str = match p::str(v, "find") {
        Some(f) if !f.is_empty() => f.to_string(),
        _ => {
            let sel = s.selected_text();
            if sel.is_empty() {
                return Err(CmdError::Params("`find` is required or select text first".into()));
            }
            sel
        }
    };
    // Required: a missing `replace` must not silently delete the text found.
    let replace_str = p::req_str(v, "replace")?;
    let replace_all = p::bool(v, "all").unwrap_or(false);
    let case_sensitive = p::bool(v, "caseSensitive").unwrap_or(true);

    if !case_sensitive {
        return Err(CmdError::Params("case-insensitive replacement is not supported yet".into()));
    }

    let mut count = 0usize;
    let n_blocks = s.doc.blocks.len();
    for blk_idx in 0..n_blocks {
        let current_text = s.doc.block(blk_idx).map_or("", |b| b.text.as_str()).to_string();
        if current_text.contains(&find_str) {
            let new_text = if replace_all {
                let occurrences = current_text.matches(&find_str).count();
                count = count.saturating_add(occurrences);
                current_text.replace(&find_str, replace_str)
            } else if count == 0 {
                count = 1;
                current_text.replacen(&find_str, replace_str, 1)
            } else {
                current_text
            };

            let pos = Pos::new(blk_idx, 0);
            let _ = s.doc.update_blocks(pos, pos, |b| {
                b.text = new_text.clone();
            });

            if !replace_all && count > 0 {
                break;
            }
        }
    }

    if count > 0 {
        s.dirty = true;
    }
    Ok(json!({"replaced": count}))
}

fn search_tags(s: &mut Session, v: &Value) -> CmdResult {
    let tag = p::str(v, "tag").map(|t| t.strip_prefix('#').unwrap_or(t).trim());
    match tag {
        Some(t) if !t.is_empty() => {
            let notes = s.graph.notes_with_tag(t);
            let paths: Vec<String> = notes.iter().map(|p| p.as_str().to_string()).collect();
            Ok(json!({"tag": t, "count": paths.len(), "notes": paths}))
        }
        _ => {
            let tags: Vec<String> = s.graph.tags.keys().cloned().collect();
            Ok(json!({"tags": tags}))
        }
    }
}

fn quick_switcher(s: &mut Session, v: &Value) -> CmdResult {
    let query = p::str(v, "query").unwrap_or("").trim().to_lowercase();
    let mut notes = Vec::new();

    if let Some(root) = &s.vault_root
        && let Ok(tree) = io::scan_vault(&s.access, root)
    {
        collect_notes(&tree, &mut notes);
    }

    if notes.is_empty() {
        for n in s.graph.outgoing.keys() {
            notes.push(n.clone());
        }
    }

    let filtered: Vec<String> = notes
        .iter()
        .filter(|p| {
            if query.is_empty() {
                true
            } else {
                p.as_str().to_lowercase().contains(&query) || p.note_name().to_lowercase().contains(&query)
            }
        })
        .map(|p| p.as_str().to_string())
        .collect();

    Ok(json!({
        "query": query,
        "count": filtered.len(),
        "notes": filtered,
    }))
}

pub(crate) fn collect_notes(item: &VaultItem, out: &mut Vec<VaultPath>) {
    match item {
        VaultItem::Folder { children, .. } => {
            for child in children {
                collect_notes(child, out);
            }
        }
        VaultItem::Note { path, .. } => {
            out.push(path.clone());
        }
    }
}
