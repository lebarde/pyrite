//! Behaviour parity: what Obsidian 1.8.10 does, observed black-box and written down in
//! docs/behavior-parity.md, pinned here. One test per row of that document; change behaviour,
//! doc and test together. Keys go through the same commands as the keyboard.
//!
//! The tests are grouped by what they exercise: `canvas`, `editing`, `files`, `keymaps`, `links`, `observed` (the
//! keyboard's edits, case by case), `replace`, `vault`, `views`,
//! `workspace`.

mod bases;
mod canvas;
mod editing;
mod files;
mod formatting;
mod keymaps;
mod links;
mod media;
mod notes;
mod observed;
mod replace;
mod search;
mod vault;
mod views;
mod workspace;

use pyrite_model::{BlockKind, Document};
use serde_json::json;

use crate::Session;

fn session(text: &str) -> Session {
    let mut s = Session::new(Document::from_text(text).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    s
}

fn kinds(s: &Session) -> Vec<BlockKind> {
    s.tab.doc.blocks.iter().map(|b| b.kind).collect()
}

fn temp_vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

fn tab_titles(s: &Session) -> Vec<String> {
    s.tabs().into_iter().map(|t| t.title).collect()
}
