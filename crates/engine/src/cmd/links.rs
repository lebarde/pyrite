//! Wikilink and backlink commands.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use pyrite_formats::format_wikilink;
use pyrite_model::{VaultPath, WikiLink};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.insertWikilink", "Insert Wikilink", "Links › Creation", insert_wikilink)
            .key("Mod+K")
            .params(r#"{"target"?: string, "heading"?: string, "alias"?: string}"#)
            .example(r#"{"target": "My Note"}"#),
        CommandSpec::new("link.insertMarkdownLink", "Insert Markdown Link", "Links › Creation", insert_markdown_link)
            .params(r#"{"url"?: string, "text"?: string}"#)
            .example(r#"{"url": "https://example.com", "text": "Example"}"#),
        CommandSpec::new("link.insertEmbed", "Insert Embed", "Links › Creation", insert_embed)
            .params(r#"{"target"?: string, "heading"?: string}"#)
            .example(r#"{"target": "My Note"}"#),
        CommandSpec::new("link.showBacklinks", "Show Backlinks", "Links › Navigation", show_backlinks)
            .params(r#"{"path"?: string}"#)
            .example(r#"{"path": "My Note.md"}"#)
            .pure(),
        CommandSpec::new("link.followLink", "Follow Link", "Links › Navigation", follow_link)
            .key("Mod+Enter")
            .params(r#"{"target"?: string}"#)
            .example(r#"{"target": "My Note"}"#)
            .pure(),
        CommandSpec::new("link.openInSplit", "Open Link in Split", "Links › Navigation", open_in_split)
            .key("Mod+Alt+Enter")
            .params(r#"{"target"?: string}"#)
            .example(r#"{"target": "My Note"}"#)
            .pure(),
        CommandSpec::new("link.extractSelection", "Extract Selection to Note", "Links › Refactor", extract_selection)
            .params(r#"{"title": string}"#)
            .example(r#"{"title": "Extracted Note"}"#),
    ]
}

fn open_in_split(s: &mut Session, v: &Value) -> CmdResult {
    let mut res = follow_link(s, v)?;
    if let Some(obj) = res.as_object_mut() {
        obj.insert("split".to_string(), json!(true));
    }
    Ok(res)
}

fn extract_selection(s: &mut Session, v: &Value) -> CmdResult {
    let title = p::req_str(v, "title")?.trim();
    if title.is_empty() {
        return Err(CmdError::Params("`title` cannot be empty".into()));
    }
    let sel_text = s.selected_text();
    if sel_text.is_empty() {
        return Err(CmdError::Params("select text to extract first".into()));
    }

    let note_path_str = if title.ends_with(".md") { title.to_string() } else { format!("{title}.md") };

    // Create and save new note
    let mut new_doc = pyrite_model::Document::new();
    new_doc.title = title.strip_suffix(".md").unwrap_or(title).to_string();
    new_doc.set_text(&sel_text)?;

    let target_path = resolve_note_path(s, &note_path_str);
    let _ = crate::io::save_path(&s.access, &target_path, &new_doc)?;

    // In current document, replace selected text by wikilink [[title]]
    let link_text = format!("[[{title}]]");
    let (a, b) = s.sel.ordered();
    let at = s.doc.delete_range(a, b)?;
    let to = s.doc.insert_text(at, &link_text)?;
    s.sel = crate::Selection::caret(to);

    Ok(json!({"extractedTo": target_path, "link": link_text}))
}

fn resolve_note_path(s: &Session, rel: &str) -> std::path::PathBuf {
    let pb = std::path::PathBuf::from(rel);
    if pb.is_absolute() {
        pb
    } else if let Some(root) = &s.vault_root {
        root.join(pb)
    } else {
        pb
    }
}

fn insert_markdown_link(s: &mut Session, v: &Value) -> CmdResult {
    let url = p::str(v, "url").unwrap_or("");
    let label = match p::str(v, "text") {
        Some(t) => t.to_string(),
        None => {
            let sel = s.selected_text();
            if sel.is_empty() { "link".to_string() } else { sel }
        }
    };
    let formatted = format!("[{label}]({url})");

    let (a, b) = s.sel.ordered();
    let at = s.doc.delete_range(a, b)?;
    let to = s.doc.insert_text(at, &formatted)?;
    s.sel = crate::Selection::caret(to);
    Ok(json!({"inserted": formatted}))
}

fn insert_embed(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "target") {
        Some(t) => t.to_string(),
        None => {
            let sel = s.selected_text();
            if sel.is_empty() {
                return Err(CmdError::Params("`target` is required or select text first".into()));
            }
            sel
        }
    };

    let heading = p::str(v, "heading");
    let formatted = match heading {
        Some(h) if !h.is_empty() => format!("![[{target}#{h}]]"),
        _ => format!("![[{target}]]"),
    };

    let (a, b) = s.sel.ordered();
    let at = s.doc.delete_range(a, b)?;
    let to = s.doc.insert_text(at, &formatted)?;
    s.sel = crate::Selection::caret(to);
    Ok(json!({"inserted": formatted}))
}

fn insert_wikilink(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "target") {
        Some(t) => t.to_string(),
        None => {
            let sel = s.selected_text();
            if sel.is_empty() {
                return Err(CmdError::Params("`target` is required or select text first".into()));
            }
            sel
        }
    };

    let heading = p::str(v, "heading").map(ToString::to_string);
    let alias = p::str(v, "alias").map(ToString::to_string);
    let link = WikiLink { target, heading, alias };
    let formatted = format_wikilink(&link);

    let (a, b) = s.sel.ordered();
    let at = s.doc.delete_range(a, b)?;
    let to = s.doc.insert_text(at, &formatted)?;
    s.sel = crate::Selection::caret(to);
    Ok(json!({"inserted": formatted}))
}

fn show_backlinks(s: &mut Session, v: &Value) -> CmdResult {
    let target_path = match p::str(v, "path") {
        Some(p) => VaultPath::new(p)?,
        None => match &s.path {
            Some(p) => {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                VaultPath::new(name)?
            }
            None => return Err(CmdError::Params("`path` is required when no file is open".into())),
        },
    };

    let list = s.graph.backlinks(&target_path);
    let paths: Vec<String> = list.iter().map(|p| p.as_str().to_string()).collect();
    Ok(json!({"target": target_path.as_str(), "backlinks": paths}))
}

fn follow_link(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "target") {
        Some(t) => t.to_string(),
        None => {
            // Find wikilink at caret
            let caret = s.sel.focus;
            let block_text = s.doc.block(caret.block).map_or("", |b| b.text.as_str());
            let link = find_wikilink_at_offset(block_text, caret.off)
                .ok_or_else(|| CmdError::Params("caret is not inside a [[wikilink]]".into()))?;
            link.target
        }
    };

    let path_str = if target.ends_with(".md") { target } else { format!("{target}.md") };
    s.run("file.open", &json!({"path": path_str}))
}

fn find_wikilink_at_offset(text: &str, _off: usize) -> Option<WikiLink> {
    let links = pyrite_formats::extract_wikilinks(text);
    // Find first wikilink in text
    links.into_iter().next()
}
