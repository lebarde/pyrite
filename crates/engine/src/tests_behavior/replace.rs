//! Replace across the vault (`search.replaceAll`, `search.previewReplace`).

use std::path::PathBuf;

use serde_json::json;

use crate::Session;

fn vault(name: &str, notes: &[(&str, &str)]) -> (PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-replace-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (path, text) in notes {
        std::fs::write(dir.join(path), text).unwrap();
    }
    let mut s = Session::new(crate::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

fn read(dir: &std::path::Path, note: &str) -> String {
    std::fs::read_to_string(dir.join(note)).unwrap()
}

/// What the search finds is replaced in every note it matches, byte for byte elsewhere;
/// the query's filters hold; the preview counts the same and changes nothing.
#[test]
fn a_query_is_replaced_across_the_vault() {
    let (dir, mut s) = vault(
        "all",
        &[("a.md", "Colour and colour\r\n\r\nno other\r\n"), ("b.md", "#keep\ncolour\n"), ("c.md", "nothing\n")],
    );
    let p = s.run("search.previewReplace", &json!({"query": "colour"})).unwrap();
    assert_eq!((p["notes"].as_u64(), p["matches"].as_u64()), (Some(2), Some(3)), "{p}");
    assert_eq!(read(&dir, "a.md"), "Colour and colour\r\n\r\nno other\r\n", "a preview changes nothing");

    let r = s.run("search.replaceAll", &json!({"query": "colour tag:#keep", "replace": "color"})).unwrap();
    assert_eq!((r["notes"].as_u64(), r["matches"].as_u64()), (Some(1), Some(1)), "{r}");
    assert_eq!(read(&dir, "b.md"), "#keep\ncolor\n");
    assert!(read(&dir, "a.md").starts_with("Colour"), "the filter holds");

    let r = s.run("search.replaceAll", &json!({"query": "colour", "replace": "$1"})).unwrap();
    assert_eq!(r["matches"], 2, "{r}");
    assert_eq!(read(&dir, "a.md"), "$1 and $1\r\n\r\nno other\r\n", "literal, the line ends kept");
    assert_eq!(s.run("search.global", &json!({"query": "colour"})).unwrap()["count"], 0, "the index follows");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The open note changes in the editor as one undo step, with what it holds unsaved; a
/// regular expression and several words replace each thing highlighted, once.
#[test]
fn the_open_note_changes_as_one_undo_step() {
    let (dir, mut s) = vault("open", &[("a.md", "one two\n")]);
    s.run("file.open", &json!({"path": "a.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 7}, "focus": {"block": 0, "off": 7}})).unwrap();
    s.run("text.insert", &json!({"text": " one"})).unwrap();
    let r = s.run("search.replaceAll", &json!({"query": "/o.e/", "replace": "1"})).unwrap();
    assert_eq!(r["matches"], 2, "the unsaved word too: {r}");
    assert_eq!(s.tab.doc.block(0).unwrap().text, "1 two 1");
    assert!(s.tab.dirty);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.block(0).unwrap().text, "one two one");
    let r = s.run("search.replaceAll", &json!({"query": "one OR two", "replace": "x"})).unwrap();
    assert_eq!(r["matches"], 3, "{r}");
    assert_eq!(s.tab.doc.block(0).unwrap().text, "x x x");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What can't be done is refused.
#[test]
fn a_replace_refuses_what_it_cannot_do() {
    let (dir, mut s) = vault("refused", &[("a.md", "İstanbul word\n")]);
    for bad in [
        json!({"query": "", "replace": "x"}),
        json!({"query": "tag:#x", "replace": "x"}),
        json!({"query": "/(/", "replace": "x"}),
        json!({"query": "word", "replace": "two\nlines"}),
    ] {
        assert!(s.run("search.replaceAll", &bad).is_err(), "{bad}");
    }
    // A line whose lowercase is longer (`İ`) is placed character by character (it was
    // reported unplaced before 2026-11-12).
    let r = s.run("search.replaceAll", &json!({"query": "word", "replace": "x"})).unwrap();
    assert_eq!((r["matches"].as_u64(), r["unplaced"].as_u64()), (Some(1), Some(0)), "{r}");
    assert_eq!(read(&dir, "a.md"), "İstanbul x\n");
    let r = s.run("search.replaceAll", &json!({"query": "x", "replace": "y", "caseSensitive": true})).unwrap();
    assert_eq!(r["matches"], 1, "with case the line needs no lowercasing: {r}");
    let mut none = Session::new(crate::model::Document::new());
    assert!(none.run("search.replaceAll", &json!({"query": "a", "replace": "b"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each rewritten note can be got back from its history.
#[test]
fn a_replaced_note_can_be_recovered() {
    let (dir, mut s) = vault("recovery", &[("a.md", "before\n")]);
    s.snapshots = Some(dir.join("snapshots"));
    s.run("search.replaceAll", &json!({"query": "before", "replace": "after"})).unwrap();
    let file = s.vault_root.clone().unwrap().join("a.md");
    let snaps = crate::recovery::list(&s, &file);
    assert_eq!(crate::recovery::read(&s, &file, snaps[0].id).unwrap(), "before\n");
    let _ = std::fs::remove_dir_all(&dir);
}
