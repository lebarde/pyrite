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
