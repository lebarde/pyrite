//! File commands. They never touch the file system themselves: `crate::io` does, under the
//! session's `FileAccess`. Programmatic calls never open a dialog: the UI asks for a path and
//! then runs the same command with it.

use std::path::PathBuf;

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.new", "New", "File", new).key("Mod+N"),
        CommandSpec::new("file.open", "Open", "File", open)
            .key("Mod+O")
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "example.pyrite"}"#),
        CommandSpec::new("file.save", "Save", "File", save)
            .key("Mod+S")
            .params(r#"{"path"?: string (default: the document's file)}"#)
            .example(r#"{"path": "example.pyrite"}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save)
            .key("Mod+Shift+S")
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "example.txt"}"#)
            .pure(),
    ]
}

fn new(s: &mut Session, _: &Value) -> CmdResult {
    s.doc = Document::new();
    s.sel = Selection::default();
    s.path = None;
    Ok(json!({}))
}

fn open(s: &mut Session, v: &Value) -> CmdResult {
    let path = PathBuf::from(p::req_str(v, "path")?);
    let (doc, resolved) = io::open_path(&s.access, &path)?;
    s.doc = doc;
    s.sel = Selection::default();
    s.path = Some(resolved);
    Ok(json!({"blocks": s.doc.blocks.len()}))
}

fn save(s: &mut Session, v: &Value) -> CmdResult {
    let path = match p::str(v, "path") {
        Some(p) => PathBuf::from(p),
        None => s.path.clone().ok_or_else(|| CmdError::Params("`path` is required for a new document".into()))?,
    };
    let (format, resolved) = io::save_path(&s.access, &path, &s.doc)?;
    // A lossy format keeps the document "dirty" against its native file.
    if !format.is_lossy() {
        s.path = Some(resolved.clone());
        s.dirty = false;
    }
    Ok(json!({"path": resolved, "lossy": format.is_lossy()}))
}
