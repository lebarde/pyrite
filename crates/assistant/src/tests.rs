use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_harness::testing::{Reply, Script, calls, says};
use pyrite_harness::{Outcome, Record};
use serde_json::json;

use crate::reader;

/// A vault of two notes, beside a file that isn't in it.
fn vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-assistant-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vault/Choir")).unwrap();
    std::fs::write(dir.join("secret.md"), "nothing to see").unwrap();
    std::fs::write(dir.join("vault/Choir/Spring.md"), "The concert is in May.").unwrap();
    std::fs::write(dir.join("vault/Long.md"), "é".repeat(50_000)).unwrap();
    let mut s = Session::new(Document::new());
    s.access = FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
    (dir, s)
}

/// What came of these calls, one an answer.
fn run(s: &mut Session, replies: Vec<Reply>) -> Vec<Outcome> {
    let mut a = reader(Box::new(Script::new(replies)));
    a.send("go");
    a.tick(s);
    assert!(!a.busy(), "it never asks");
    let records = a.records().iter();
    records.filter_map(|r| if let Record::Returned(r) = r { Some(r.outcome.clone()) } else { None }).collect()
}

fn read(path: &str) -> Reply {
    calls("read_note", json!({"path": path}))
}

#[test]
fn it_finds_and_reads_notes() {
    let (dir, mut s) = vault("reads");
    let found = calls("search", json!({"query": "concert"}));
    let outcomes = run(&mut s, vec![calls("list_notes", json!({})), found, read("Choir/Spring.md"), says("In May.")]);
    assert_eq!(outcomes[0], Outcome::Done("Choir/Spring.md\nLong.md".into()));
    assert!(matches!(&outcomes[1], Outcome::Done(t) if t.contains("Choir/Spring.md")), "{outcomes:?}");
    assert_eq!(outcomes[2], Outcome::Done("The concert is in May.".into()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_long_note_is_cut_and_says_so() {
    let (dir, mut s) = vault("long");
    let outcomes = run(&mut s, vec![read("Long.md")]);
    assert!(matches!(&outcomes[0], Outcome::Done(t) if t.ends_with("[cut at 20000 characters]")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Only the vault's notes, and the person's tab stays as it is.
#[test]
fn it_reads_nothing_else_and_moves_nothing() {
    let (dir, mut s) = vault("nothing");
    s.run("file.open", &json!({"path": "Choir/Spring.md"})).unwrap();
    let before = (s.tab.path.clone(), s.tab.sel, s.tab.doc.plain_text(), s.workspace);
    for path in ["../secret.md", "/etc/passwd", "Choir/../../secret.md", "nothing.md", "", ".pyrite/app.json"] {
        let outcomes = run(&mut s, vec![read(path)]);
        assert!(matches!(outcomes[..], [Outcome::Failed(_)]), "{path}: {outcomes:?}");
    }
    for junk in [json!(null), json!([]), json!({"path": 3, "query": 4}), json!({"query": "("}), json!("x")] {
        for tool in ["list_notes", "search", "read_note", "edit_note"] {
            run(&mut s, vec![calls(tool, junk.clone())]);
        }
    }
    assert_eq!(before, (s.tab.path.clone(), s.tab.sel, s.tab.doc.plain_text(), s.workspace));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn without_a_vault_the_tools_say_so() {
    let mut s = Session::new(Document::new());
    let outcomes =
        run(&mut s, vec![read("a.md"), calls("list_notes", json!({})), calls("search", json!({"query": "a"}))]);
    assert!(matches!(outcomes[0], Outcome::Failed(_)), "{outcomes:?}");
}
