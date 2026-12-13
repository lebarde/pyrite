//! Notes named by their path, for agents (`note.read`, `note.links`, `note.edit`,
//! `note.create`): they act on the note they name and leave the tab and the caret alone.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::Session;

fn vault(name: &str, notes: &[(&str, &str)]) -> (PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-notes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (path, text) in notes {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let mut s = Session::new(crate::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

fn read(dir: &Path, note: &str) -> String {
    std::fs::read_to_string(dir.join(note)).unwrap()
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

#[test]
fn a_note_is_read_whole_or_by_lines_properties_included() {
    let text = "---\ntags: plan\n---\n# Plan\none\ntwo\nthree";
    let (dir, mut s) = vault("read", &[("Projects/Plan.md", text)]);
    let all = run(&mut s, "note.read", json!({"path": "Projects/Plan.md"}));
    assert_eq!((all["total"].as_u64(), all["from"].as_u64(), all["to"].as_u64()), (Some(7), Some(1), Some(7)));
    assert_eq!(all["text"], text);
    let some = run(&mut s, "note.read", json!({"path": "Projects/Plan.md", "from": 5, "to": 6}));
    assert_eq!(some["text"], "one\ntwo");
    // Past the end: nothing, said plainly.
    let past = run(&mut s, "note.read", json!({"path": "Projects/Plan.md", "from": 50}));
    assert_eq!((past["text"].as_str(), past["total"].as_u64()), (Some(""), Some(7)));
    let e = s.run("note.read", &json!({"path": "Nowhere.md"})).unwrap_err().to_string();
    assert!(e.contains("no note `Nowhere.md`"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The note in the active tab is read as it is on the screen, saved or not.
#[test]
fn the_open_note_is_read_as_it_is_on_the_screen() {
    let (dir, mut s) = vault("open", &[("A.md", "saved")]);
    run(&mut s, "file.open", json!({"path": "A.md"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.insert", json!({"text": " and typed"}));
    let a = run(&mut s, "note.read", json!({"path": "A.md"}));
    assert_eq!(a["text"], "saved and typed");
    assert_eq!(read(&dir, "A.md"), "saved", "reading doesn't save");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_notes_links_backlinks_and_neighbours() {
    let (dir, mut s) = vault(
        "links",
        &[
            ("A.md", "[[B]] and [[Missing]]"),
            ("B.md", "[[C]]"),
            ("C.md", "nothing"),
            ("D.md", "[[A]] [[E]]"),
            ("E.md", "alone"),
        ],
    );
    let a = run(&mut s, "note.links", json!({"path": "A.md"}));
    assert_eq!(a["outgoing"], json!([{"target": "B", "note": "B.md"}, {"target": "Missing", "note": null}]));
    assert_eq!(a["backlinks"], json!(["D.md"]));
    // C (through B) and E (through D) are one link away; B and D are linked already.
    assert_eq!(a["neighbours"], json!(["C.md", "E.md"]));
    let _ = std::fs::remove_dir_all(dir);
}

/// A note in no tab: its file changes exactly at the passage, and nothing else moves.
#[test]
fn a_note_elsewhere_is_edited_in_its_file() {
    let (dir, mut s) = vault("edit", &[("Open.md", "on screen"), ("Plan.md", "- [ ] Call the hall\n- [ ] Book\n")]);
    run(&mut s, "file.open", json!({"path": "Open.md"}));
    let tab = s.tab_id();
    let done = run(&mut s, "note.edit", json!({"path": "Plan.md", "old": "[ ] Call", "new": "[x] Call"}));
    assert_eq!(done, json!({"path": "Plan.md", "line": 1}));
    assert_eq!(read(&dir, "Plan.md"), "- [x] Call the hall\n- [ ] Book\n");
    assert_eq!((s.tab_id(), s.tab.doc.plain_text()), (tab, "on screen".to_string()), "the tab stays");
    // Line breaks in the new text make new lines; the index follows.
    run(&mut s, "note.edit", json!({"path": "Plan.md", "old": "- [ ] Book\n", "new": "- [ ] Book\n- [ ] [[Open]]\n"}));
    assert_eq!(read(&dir, "Plan.md"), "- [x] Call the hall\n- [ ] Book\n- [ ] [[Open]]\n");
    let back = run(&mut s, "note.links", json!({"path": "Open.md"}));
    assert_eq!(back["backlinks"], json!(["Plan.md"]));
    let _ = std::fs::remove_dir_all(dir);
}

/// The note in the active tab is edited there, as one step Undo takes back, the caret kept.
#[test]
fn the_open_note_is_edited_as_one_undo_step() {
    let (dir, mut s) = vault("undo", &[("A.md", "first line\nsecond line")]);
    run(&mut s, "file.open", json!({"path": "A.md"}));
    run(&mut s, "caret.docEnd", json!({}));
    let caret = s.tab.sel;
    run(&mut s, "note.edit", json!({"path": "A.md", "old": "first", "new": "1st"}));
    assert_eq!(s.tab.doc.plain_text(), "1st line\nsecond line");
    assert!(s.tab.dirty);
    assert_eq!(s.tab.sel.focus.block, caret.focus.block, "the caret stays on its line");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.tab.doc.plain_text(), "first line\nsecond line");
    let _ = std::fs::remove_dir_all(dir);
}

/// A passage that isn't there, or is there twice, changes nothing and says why.
#[test]
fn an_edit_needs_its_passage_exactly_once() {
    let (dir, mut s) = vault("once", &[("A.md", "a b a")]);
    let twice = s.run("note.edit", &json!({"path": "A.md", "old": "a", "new": "x"})).unwrap_err().to_string();
    assert!(twice.contains("2 times"), "{twice}");
    let none = s.run("note.edit", &json!({"path": "A.md", "old": "zz", "new": "x"})).unwrap_err().to_string();
    assert!(none.contains("isn't in"), "{none}");
    let empty = s.run("note.edit", &json!({"path": "A.md", "old": "", "new": "x"})).unwrap_err().to_string();
    assert!(empty.contains("empty"), "{empty}");
    assert_eq!(read(&dir, "A.md"), "a b a");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_note_is_created_never_over_another() {
    let (dir, mut s) = vault("create", &[("A.md", "a")]);
    let made = run(&mut s, "note.create", json!({"path": "Ideas/New", "text": "# New\n"}));
    assert_eq!(made, json!({"created": "Ideas/New.md"}));
    assert_eq!(read(&dir, "Ideas/New.md"), "# New\n");
    assert!(s.tab.path.is_none(), "it isn't opened");
    assert_eq!(run(&mut s, "note.read", json!({"path": "Ideas/New.md"}))["text"], "# New");
    let taken = s.run("note.create", &json!({"path": "A.md", "text": "over"})).unwrap_err().to_string();
    assert!(taken.contains("taken"), "{taken}");
    assert_eq!(read(&dir, "A.md"), "a");
    let _ = std::fs::remove_dir_all(dir);
}
