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
    assert_eq!(outcomes[2], Outcome::Done("1: The concert is in May.\n".into()));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A note is read numbered, by range, saying where to read on; its links too.
#[test]
fn it_reads_a_range_and_the_links() {
    let (dir, mut s) = vault("range");
    let lines: Vec<String> = (1..=5).map(|n| format!("line {n}")).collect();
    std::fs::write(dir.join("vault/Lines.md"), format!("{}\n[[Choir/Spring]]", lines.join("\n"))).unwrap();
    s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
    let ranged = calls("read_note", json!({"path": "Lines.md", "from": 2, "to": 3}));
    let linked = calls("links", json!({"path": "Choir/Spring.md"}));
    let outcomes = run(&mut s, vec![ranged, linked, says("Done.")]);
    assert_eq!(outcomes[0], Outcome::Done("2: line 2\n3: line 3\n[lines 2 to 3 of 6: read on with from = 4]".into()));
    let Outcome::Done(links) = &outcomes[1] else { panic!("{outcomes:?}") };
    let links: serde_json::Value = serde_json::from_str(links).unwrap();
    assert_eq!(links["backlinks"], json!(["Lines.md"]));
    std::fs::remove_dir_all(dir).unwrap();
}

/// "This note" is the one on the screen, as it is there, saved or not.
#[test]
fn it_reads_the_note_on_the_screen() {
    let (dir, mut s) = vault("screen");
    let ask = || vec![calls("open_note", json!({})), says("Yes.")];
    assert!(matches!(&run(&mut s, ask())[0], Outcome::Failed(_)), "none is open");
    s.run("file.open", &json!({"path": "Choir/Spring.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " Or June."})).unwrap();
    s.run("select.text", &json!({"text": "June"})).unwrap();
    let outcomes = run(&mut s, ask());
    let Outcome::Done(said) = &outcomes[0] else { panic!("{outcomes:?}") };
    let said: serde_json::Value = serde_json::from_str(said).unwrap();
    assert_eq!(said, json!({"path": "Choir/Spring.md", "selected": "June", "text": "The concert is in May. Or June."}));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_long_note_is_cut_and_says_so() {
    let (dir, mut s) = vault("long");
    let outcomes = run(&mut s, vec![read("Long.md")]);
    assert!(matches!(&outcomes[0], Outcome::Done(t) if t.ends_with("[cut at 20000 characters]")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Only the vault's notes, and the person's tab stays as it is. A call that fails answers the
/// model and leaves the status bar alone: there it would read as the person's own mistake.
#[test]
fn it_reads_nothing_else_and_moves_nothing() {
    let (dir, mut s) = vault("nothing");
    s.run("file.open", &json!({"path": "Choir/Spring.md"})).unwrap();
    s.status = "what the person last did".into();
    let before = (s.tab.path.clone(), s.tab.sel, s.tab.doc.plain_text(), s.workspace, s.status.clone());
    for path in ["../secret.md", "/etc/passwd", "Choir/../../secret.md", "nothing.md", "", ".pyrite/app.json"] {
        let outcomes = run(&mut s, vec![read(path)]);
        assert!(matches!(outcomes[..], [Outcome::Failed(_)]), "{path}: {outcomes:?}");
    }
    for junk in [json!(null), json!([]), json!({"path": 3, "query": 4}), json!({"query": "("}), json!("x")] {
        for tool in ["list_notes", "search", "read_note", "links", "edit_note"] {
            run(&mut s, vec![calls(tool, junk.clone())]);
        }
    }
    assert_eq!(before, (s.tab.path.clone(), s.tab.sel, s.tab.doc.plain_text(), s.workspace, s.status.clone()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn without_a_vault_the_tools_say_so() {
    let mut s = Session::new(Document::new());
    let outcomes =
        run(&mut s, vec![read("a.md"), calls("list_notes", json!({})), calls("search", json!({"query": "a"}))]);
    assert!(matches!(outcomes[0], Outcome::Failed(_)), "{outcomes:?}");
}

/// A search that finds much gives whole notes, as many as fit, and a few lines of each: never
/// JSON cut short.
#[test]
fn a_search_that_finds_much_gives_what_fits() {
    let (dir, mut s) = vault("much");
    let line = format!("The concert {}\n\n", "and more ".repeat(30));
    for n in 0..30 {
        std::fs::write(dir.join(format!("vault/Concert {n}.md")), line.repeat(60)).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
    let outcomes = run(&mut s, vec![calls("search", json!({"query": "concert"})), says("Many.")]);
    let Outcome::Done(said) = &outcomes[0] else { panic!("{outcomes:?}") };
    assert!(said.chars().count() <= 20_000, "{}", said.len());
    let said: serde_json::Value = serde_json::from_str(said).unwrap();
    assert_eq!(said["truncated"], true);
    let results = said["results"].as_array().unwrap();
    assert!(results.len() > 5, "{}", results.len());
    assert_eq!(said["count"], results.len());
    assert_eq!(results[0]["lines"].as_array().map(Vec::len), Some(5));
    // The search gathers 50 lines of a note, at most.
    assert_eq!(results[0]["more"], 45);
    std::fs::remove_dir_all(dir).unwrap();
}
