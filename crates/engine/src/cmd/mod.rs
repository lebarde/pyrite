//! Command implementations, one module per area. Each module exposes `specs()`.
//! Command modules never touch the file system: they go through `crate::io` (tested).

pub mod appearance;
pub mod bookmarks;
pub mod canvas;
pub mod caret;
pub mod document;
pub mod edit;
pub mod file;
pub mod format;
pub mod graph;
pub mod layout;
pub mod links;
pub mod mentions;
pub mod mermaid;
pub mod options;
pub mod props;
pub mod recovery;
pub mod search;
pub mod settings;
pub mod text;
pub mod tools;
pub mod workspace;

use pyrite_model::Pos;
use serde_json::Value;

use crate::{CmdError, Registry, Session};

/// The full registry.
pub fn registry() -> Registry {
    let mut v = Vec::new();
    v.extend(text::specs());
    v.extend(caret::specs());
    v.extend(edit::specs());
    v.extend(format::specs());
    v.extend(links::specs());
    v.extend(mentions::specs());
    v.extend(bookmarks::specs());
    v.extend(layout::specs());
    v.extend(props::specs());
    v.extend(search::specs());
    v.extend(document::specs());
    v.extend(file::specs());
    v.extend(tools::specs());
    v.extend(workspace::specs());
    v.extend(appearance::specs());
    v.extend(settings::specs());
    v.extend(options::specs());
    v.extend(graph::specs());
    v.extend(canvas::specs());
    v.extend(recovery::specs());
    v.extend(mermaid::specs());
    Registry::new(v)
}

/// Parse a position `{"block": 0, "off": 3}`; it must exist in the document.
pub fn parse_pos(s: &Session, v: Option<&Value>) -> Result<Option<Pos>, CmdError> {
    let Some(v) = v else { return Ok(None) };
    let p: Pos = serde_json::from_value(v.clone())
        .map_err(|_| CmdError::Params("a position is {\"block\": n, \"off\": byte offset}".into()))?;
    s.tab.doc.check(p)?;
    Ok(Some(p))
}

/// Enabled-check helpers shared by the modules.
pub fn has_selection(s: &Session) -> Option<&'static str> {
    if s.tab.sel.is_collapsed() { Some("select some text first") } else { None }
}
