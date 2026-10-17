//! Behaviour parity: what Obsidian 1.8.10 does, observed black-box and written down in
//! docs/behavior-parity.md, pinned here. One test per row of that document; change behaviour,
//! doc and test together. Keys go through the same commands as the keyboard.

use pyrite_model::{BlockKind, Document};
use serde_json::json;

use crate::Session;

fn session(text: &str) -> Session {
    let mut s = Session::new(Document::from_text(text).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    s
}

fn kinds(s: &Session) -> Vec<BlockKind> {
    s.doc.blocks.iter().map(|b| b.kind).collect()
}

#[test]
fn enter_at_the_end_of_a_heading_starts_a_normal_paragraph() {
    let mut s = session("Title");
    s.run("format.heading", &json!({"level": 1})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1, BlockKind::Normal]);
}

#[test]
fn enter_inside_a_heading_splits_it_into_two_headings() {
    let mut s = session("Big Title");
    s.run("format.heading", &json!({"level": 1})).unwrap();
    s.run("select.text", &json!({"text": " Title"})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1, BlockKind::Heading1]);
}

#[test]
fn backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one() {
    let mut s = session("one\ntwo");
    s.run("caret.lineStart", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(), "onetwo");
}

#[test]
fn typing_over_a_selection_replaces_it_and_undo_brings_it_back_selected() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("text.insert", &json!({"text": "there"})).unwrap();
    assert_eq!(s.doc.plain_text(), "hello there");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(), "hello world");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn left_with_a_selection_collapses_to_its_start() {
    let mut s = session("abc");
    s.run("select.all", &json!({})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!(s.sel.focus, s.doc.start());
}

#[test]
fn bold_wraps_the_selection_with_markdown_markers() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(), "hello **world**");
    // Obsidian keeps the selection on the content, its markers included.
    assert_eq!(s.selected_text(), "**world**");
}

#[test]
fn bold_again_removes_the_markers_and_keeps_the_selection() {
    let mut s = session("hello world");
    s.run("select.text", &json!({"text": "world"})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(), "hello world");
    assert_eq!(s.selected_text(), "world");
}

#[test]
fn heading_with_select_all_changes_every_paragraph() {
    let mut s = session("one\ntwo\nthree");
    s.run("select.all", &json!({})).unwrap();
    s.run("format.heading", &json!({"level": 1})).unwrap();
    assert_eq!(kinds(&s), vec![BlockKind::Heading1; 3]);
}

#[test]
fn vault_vertical_slice_create_link_save_and_reopen() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;

    // 1. Open vault
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();

    // 2. Create folder
    s.run("vault.newFolder", &json!({"path": "notes"})).unwrap();

    // 3. Create target note and save as markdown
    s.run("file.new", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "# Target Note\nTarget content"})).unwrap();
    s.run("file.save", &json!({"path": "notes/target.md"})).unwrap();

    // 4. Create index note with wikilink
    s.run("file.new", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "# Index Note\nSee "})).unwrap();
    s.run("link.insertWikilink", &json!({"target": "target", "alias": "My Target"})).unwrap();
    s.run("file.save", &json!({"path": "notes/index.md"})).unwrap();

    // 5. Verify on disk content
    let index_file = dir.join("notes/index.md");
    let content = std::fs::read_to_string(&index_file).unwrap();
    assert!(content.contains("# Index Note"));
    assert!(content.contains("[[target|My Target]]"));

    // 6. Re-open index note
    s.run("file.new", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "notes/index.md"})).unwrap();
    assert_eq!(s.doc.title, "index");
    assert!(s.doc.plain_text().contains("[[target|My Target]]"));

    let _ = std::fs::remove_dir_all(&dir);
}
