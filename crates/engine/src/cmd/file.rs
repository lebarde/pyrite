//! File and Vault commands. They never touch the file system themselves: `crate::io` does,
//! under the session's `FileAccess`. Programmatic calls never open a dialog: the UI asks for
//! a path and then runs the same command with it.

use std::path::PathBuf;

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.new", "New", "File", new)
            .key("Mod+N")
            .params(r#"{"discard"?: bool (drop an unsaved new note)}"#)
            .loads(),
        CommandSpec::new("file.open", "Open", "File", open)
            .key("Mod+Shift+O")
            .params(r#"{"path": string, "discard"?: bool (drop an unsaved new note)}"#)
            .example(r#"{"path": "example.md"}"#)
            .loads(),
        CommandSpec::new("file.save", "Save", "File", save)
            .key("Mod+S")
            .params(r#"{"path"?: string (default: the document's file)}"#)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save)
            .key("Mod+Shift+S")
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "example.txt"}"#)
            .pure(),
        CommandSpec::new("file.rename", "Rename File", "File › Operations", rename)
            .key("F2")
            .params(r#"{"to": string, "from"?: string}"#)
            .example(r#"{"from": "old.md", "to": "renamed.md"}"#),
        CommandSpec::new("file.delete", "Delete File", "File › Operations", delete)
            .params(r#"{"path"?: string}"#)
            .example(r#"{"path": "old.md"}"#),
        CommandSpec::new("file.revealInNavigation", "Reveal in Navigation", "File › Operations", reveal_in_navigation)
            .params(r#"{"path"?: string}"#)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new(
            "file.showInSystemExplorer",
            "Show in System Explorer",
            "File › Operations",
            show_in_system_explorer,
        )
        .params(r#"{"path"?: string}"#)
        .example(r#"{"path": "example.md"}"#)
        .pure(),
        CommandSpec::new("vault.tree", "Vault Files", "File › Vault", vault_tree).pure(),
        CommandSpec::new("vault.open", "Open Vault", "File › Vault", vault_open)
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "my-vault"}"#),
        CommandSpec::new("vault.newFolder", "New Folder", "File › Vault", vault_new_folder)
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "subfolder"}"#),
        CommandSpec::new("vault.moveFile", "Move File", "File › Vault", vault_move_file)
            .params(r#"{"from": string, "to": string}"#)
            .example(r#"{"from": "note.md", "to": "archive/note.md"}"#),
    ]
}

fn resolve_path(s: &Session, p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    if pb.is_absolute() {
        pb
    } else if let Some(root) = &s.vault_root {
        root.join(pb)
    } else {
        pb
    }
}

fn new(s: &mut Session, v: &Value) -> CmdResult {
    if s.dirty && s.path.is_none() && p::bool(v, "discard") != Some(true) {
        return Err(CmdError::Params(
            "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
        ));
    }
    if s.dirty
        && let Some(current) = s.path.clone()
    {
        save(s, &json!({"path": current}))?;
    }
    s.dirty = false;
    s.loaded = true;
    s.doc = Document::new();
    s.sel = Selection::default();
    s.path = None;
    Ok(json!({}))
}

/// Opening another note never loses work: a note with a file is saved first (like Obsidian,
/// which saves as you type); an unsaved new note is kept unless `discard` is given.
fn open(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = resolve_path(s, raw);
    let (doc, resolved) = io::open_path(&s.access, &path)?;
    let mut saved = false;
    if s.dirty && s.path.as_ref() != Some(&resolved) {
        match s.path.clone() {
            Some(current) => {
                save(s, &json!({"path": current}))?;
                saved = true;
            }
            None if p::bool(v, "discard") == Some(true) => {}
            None => {
                return Err(CmdError::Params(
                    "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
                ));
            }
        }
    }
    s.doc = doc;
    s.sel = Selection::default();
    s.path = Some(resolved);
    s.dirty = false;
    s.loaded = true;
    Ok(json!({"blocks": s.doc.blocks.len(), "title": s.doc.title, "savedPrevious": saved}))
}

fn save(s: &mut Session, v: &Value) -> CmdResult {
    let path = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`path` is required for a new document".into()))?,
    };
    let (format, resolved) = io::save_path(&s.access, &path, &s.doc)?;
    // A lossy format keeps the document "dirty" against its native file.
    if !format.is_lossy() {
        s.path = Some(resolved.clone());
        s.dirty = false;
    }
    if format == pyrite_formats::Format::Markdown {
        crate::vault::saved(s, &resolved);
    }
    Ok(json!({"path": resolved, "lossy": format.is_lossy()}))
}

fn rename(s: &mut Session, v: &Value) -> CmdResult {
    let to_raw = p::req_str(v, "to")?;
    let to = resolve_path(s, to_raw);
    let from = match p::str(v, "from") {
        Some(f) => resolve_path(s, f),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`from` is required when no document is open".into()))?,
    };

    let new_path = io::rename_file(&s.access, &from, &to)?;
    crate::vault::moved(s, &from, &new_path);
    if s.path.as_ref() == Some(&from) {
        s.path = Some(new_path.clone());
        if let Some(file_name) = new_path.file_name().and_then(|n| n.to_str()) {
            s.doc.title = file_name.strip_suffix(".md").unwrap_or(file_name).to_string();
        }
    }
    Ok(json!({"from": from, "to": new_path}))
}

fn delete(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?,
    };

    crate::vault::removed(s, &target);
    io::delete_file(&s.access, &target)?;
    if s.path.as_ref() == Some(&target) {
        s.path = None;
        s.doc = Document::new();
        s.sel = Selection::default();
        s.dirty = false;
    }
    Ok(json!({"deleted": target}))
}

fn reveal_in_navigation(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?,
    };
    let canon = s.access.check_read(&target)?;
    Ok(json!({"revealed": canon}))
}

fn show_in_system_explorer(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?,
    };
    let canon = s.access.check_read(&target)?;
    let parent = canon.parent().unwrap_or(&canon);
    Ok(json!({"path": canon, "folder": parent}))
}

fn vault_open(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = PathBuf::from(raw);
    let tree = io::scan_vault(&s.access, &path)?;
    let resolved = s.access.check_read(&path)?;
    s.vault_root = Some(resolved.clone());
    let index = crate::vault::reindex(s);
    // The vault's appearance (`.pyrite/appearance.json`, themes, snippets) applies.
    let appearance = s.appearance.load(&s.access, &resolved);
    Ok(json!({"vault": resolved, "tree": tree, "index": index, "appearance": appearance}))
}

/// The vault's folders and notes, for a file explorer.
fn vault_tree(s: &mut Session, _: &Value) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let tree = io::scan_vault(&s.access, &root)?;
    Ok(json!({"vault": root, "tree": tree}))
}

fn vault_new_folder(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = resolve_path(s, raw);
    let created = io::create_folder(&s.access, &path)?;
    Ok(json!({"folder": created}))
}

fn vault_move_file(s: &mut Session, v: &Value) -> CmdResult {
    let from_raw = p::req_str(v, "from")?;
    let to_raw = p::req_str(v, "to")?;
    let from = resolve_path(s, from_raw);
    let to = resolve_path(s, to_raw);

    let moved = io::rename_file(&s.access, &from, &to)?;
    crate::vault::moved(s, &from, &moved);
    if s.path.as_ref() == Some(&from) {
        s.path = Some(moved.clone());
    }
    Ok(json!({"from": from, "to": moved}))
}
