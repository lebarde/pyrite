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
    ]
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
    let find_str = p::req_str(v, "find")?;
    if find_str.is_empty() {
        return Err(CmdError::Params("`find` cannot be empty".into()));
    }
    let replace_str = p::str(v, "replace").unwrap_or("");
    let replace_all = p::bool(v, "all").unwrap_or(false);
    let case_sensitive = p::bool(v, "caseSensitive").unwrap_or(true);

    if !case_sensitive {
        return Err(CmdError::Params("case-insensitive replacement is not supported yet".into()));
    }

    let mut count = 0usize;
    let n_blocks = s.doc.blocks.len();
    for blk_idx in 0..n_blocks {
        let current_text = s.doc.block(blk_idx).map_or("", |b| b.text.as_str()).to_string();
        if current_text.contains(find_str) {
            let new_text = if replace_all {
                let occurrences = current_text.matches(find_str).count();
                count = count.saturating_add(occurrences);
                current_text.replace(find_str, replace_str)
            } else if count == 0 {
                count = 1;
                current_text.replacen(find_str, replace_str, 1)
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

fn collect_notes(item: &VaultItem, out: &mut Vec<VaultPath>) {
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
