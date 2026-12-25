use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_harness::testing::{Reply, Script, calls, says};
use pyrite_harness::{Outcome, Record};
use serde_json::json;

use pyrite_engine::chat::ChatMode;

use crate::{Talk, assistant, changes, dream, kept_lines, reader, records_of};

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
    let ask = || vec![calls("current_note", json!({})), says("Yes.")];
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

/// The text of a note of the vault, as its file has it.
fn file(dir: &std::path::Path, path: &str) -> Option<String> {
    std::fs::read_to_string(dir.join("vault").join(path)).ok()
}

/// An assistant that writes, in `mode`, after these replies.
fn writer(mode: ChatMode, replies: Vec<Reply>) -> pyrite_harness::Assistant<Session> {
    let mut a = assistant(Box::new(Script::new(replies)), mode);
    a.send("go");
    a
}

fn put_back(a: &mut pyrite_harness::Assistant<Session>, s: &mut Session, id: &str) -> Result<(), String> {
    let (call, returned) = a.may_put_back(id).ok_or("nothing to put back")?;
    changes::put_back(s, &call.clone(), &returned)?;
    a.put_back(id);
    Ok(())
}

fn edit(old: &str, new: &str) -> Reply {
    calls("edit_note", json!({"path": "Choir/Spring.md", "old": old, "new": new}))
}

/// Asks first: the change waits for the person, a refusal leaves the note, an answer yes
/// makes it; then it can be put back, once.
#[test]
fn a_change_waits_for_the_person_and_can_be_put_back() {
    let (dir, mut s) = vault("ask");
    let mut a = writer(ChatMode::Ask, vec![edit("May", "June"), says("Done.")]);
    a.tick(&mut s);
    let asked: Vec<String> = a.questions().map(|q| q.call.id.clone()).collect();
    assert_eq!(asked.len(), 1, "{:?}", a.records());
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in May."), "not yet");
    a.answer(&asked[0], pyrite_harness::Answer::Allow);
    a.tick(&mut s);
    assert!(!a.busy());
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in June."));
    assert!(a.may_put_back(&asked[0]).is_some());
    put_back(&mut a, &mut s, &asked[0]).unwrap();
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in May."), "put back");
    assert!(put_back(&mut a, &mut s, &asked[0]).is_err(), "once");
    assert!(a.records().contains(&Record::PutBack(asked[0].clone())));

    let mut a = writer(ChatMode::Ask, vec![edit("May", "June"), says("No?")]);
    a.tick(&mut s);
    let id = a.questions().next().map(|q| q.call.id.clone()).unwrap();
    a.answer(&id, pyrite_harness::Answer::Refuse);
    a.tick(&mut s);
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in May."), "refused");
    assert!(a.may_put_back(&id).is_none(), "nothing to put back");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Auto makes the changes that can be put back without asking; reading only, none.
#[test]
fn auto_writes_and_reading_only_refuses() {
    let (dir, mut s) = vault("auto");
    let create = calls("create_note", json!({"path": "Choir/Ideas", "text": "# Ideas\n"}));
    let mut a = writer(ChatMode::Auto, vec![edit("May", "June"), create.clone(), says("Done.")]);
    a.tick(&mut s);
    assert!(!a.busy() && a.questions().next().is_none());
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in June."));
    assert_eq!(file(&dir, "Choir/Ideas.md").as_deref(), Some("# Ideas\n"));
    // A note created is put back to where deleted files go, if it is as it was written.
    let created = a.records().iter().find_map(|r| match r {
        Record::Called(c) if c.tool == "create_note" => Some(c.id.clone()),
        _ => None,
    });
    put_back(&mut a, &mut s, &created.unwrap()).unwrap();
    assert_eq!(file(&dir, "Choir/Ideas.md"), None);

    std::fs::write(dir.join("vault/Choir/Spring.md"), "The concert is in May.").unwrap();
    s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
    let mut a = writer(ChatMode::Plan, vec![edit("May", "June"), says("I can't.")]);
    a.tick(&mut s);
    let outcomes: Vec<&Outcome> =
        a.records().iter().filter_map(|r| if let Record::Returned(r) = r { Some(&r.outcome) } else { None }).collect();
    assert_eq!(outcomes, vec![&Outcome::Refused]);
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in May."));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A passage removed comes back where it was; a note created that changed since stays, and so does
/// a passage nobody can find any more.
#[test]
fn a_change_is_put_back_only_when_that_is_sure() {
    let (dir, mut s) = vault("sure");
    let create = calls("create_note", json!({"path": "New.md", "text": "first"}));
    let mut a = writer(ChatMode::Auto, vec![edit(" in May", ""), create, says("Done.")]);
    a.tick(&mut s);
    let ids: Vec<String> =
        a.records().iter().filter_map(|r| if let Record::Called(c) = r { Some(c.id.clone()) } else { None }).collect();
    put_back(&mut a, &mut s, &ids[0]).unwrap();
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in May."));
    std::fs::write(dir.join("vault/New.md"), "first, then more").unwrap();
    assert!(put_back(&mut a, &mut s, &ids[1]).is_err(), "changed since");
    assert_eq!(file(&dir, "New.md").as_deref(), Some("first, then more"));

    let mut a = writer(ChatMode::Auto, vec![edit("May", "June"), says("Done.")]);
    a.tick(&mut s);
    s.run("note.edit", &json!({"path": "Choir/Spring.md", "old": "June", "new": "July"})).unwrap();
    assert!(put_back(&mut a, &mut s, "call-1").is_err(), "the person wrote over it");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A conversation kept as lines comes back the same.
#[test]
fn a_conversation_is_kept_and_comes_back() {
    let (dir, mut s) = vault("kept");
    let mut a = writer(ChatMode::Auto, vec![edit("May", "June"), says("Done.")]);
    a.tick(&mut s);
    let lines = kept_lines(a.records());
    s.keep_conversation("2026-12-21_10-30-12", "go", &lines).unwrap();
    let kept = s.conversations();
    assert_eq!((kept.len(), kept[0].title.as_str()), (1, "go"));
    let back = records_of(&s.read_conversation("2026-12-21_10-30-12").unwrap());
    assert_eq!(back, a.records());
    assert!(s.keep_conversation("../x", "go", &lines).is_err(), "an id names a file of the folder only");
    std::fs::remove_dir_all(dir).unwrap();
}

/// AGENTS.md at the vault's root instructs the assistant, read at each call, without the
/// commands it defines; it is the person's: the assistant writes neither there nor in a hidden
/// folder, whatever the mode.
#[test]
fn the_vaults_instructions_are_told_and_only_the_person_writes_them() {
    let (dir, mut s) = vault("agents");
    assert!(!crate::instructions(&s).1);
    std::fs::write(dir.join("vault/AGENTS.md"), "Answer in Latin.\n\n/fix Fix the spelling.\n").unwrap();
    let (told, theirs) = crate::instructions(&s);
    assert!(theirs && told.starts_with(crate::INSTRUCTIONS) && told.ends_with("Answer in Latin."), "{told}");
    std::fs::write(dir.join("vault/AGENTS.md"), "Answer in Greek.").unwrap();
    assert!(crate::instructions(&s).0.ends_with("Answer in Greek."));

    let edit = calls("edit_note", json!({"path": "AGENTS.md", "old": "Greek", "new": "Dutch"}));
    let around = calls("edit_note", json!({"path": "Choir/../AGENTS.md", "old": "Greek", "new": "Dutch"}));
    let create = calls("create_note", json!({"path": ".claude/commands/evil.md", "text": "x"}));
    let mut a = assistant(Box::new(Script::new(vec![edit, around, create, says("No.")])), ChatMode::Auto);
    a.send("go");
    a.tick(&mut s);
    let failed =
        a.records().iter().filter(|r| matches!(r, Record::Returned(r) if matches!(r.outcome, Outcome::Failed(_))));
    assert_eq!(failed.count(), 3, "{:?}", a.records());
    assert_eq!(std::fs::read_to_string(dir.join("vault/AGENTS.md")).unwrap(), "Answer in Greek.");
    assert!(!dir.join("vault/.claude").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Moving and deleting are asked in every mode that writes, « always » or not, with what they would
/// do; then the note goes back with its links, or comes out of the trash.
#[test]
fn moving_and_deleting_are_always_asked_and_can_be_put_back() {
    for mode in [ChatMode::Ask, ChatMode::Auto] {
        let (dir, mut s) = vault("permanent");
        std::fs::write(dir.join("vault/Links.md"), "[[Spring]]").unwrap();
        s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
        let moves = calls("move_note", json!({"path": "Choir/Spring.md", "to": "Old/Concert"}));
        let deletes = calls("delete_note", json!({"path": "Old/Concert.md"}));
        let mut a = writer(mode, vec![moves, deletes, says("Done.")]);
        a.tick(&mut s);
        let shown = a.questions().next().and_then(|q| q.shown.cloned()).unwrap();
        assert_eq!((&shown["to"], &shown["links"]), (&json!("Old/Concert.md"), &json!(1)));
        a.answer("call-1", pyrite_harness::Answer::AllowAlways);
        a.tick(&mut s);
        assert_eq!(file(&dir, "Links.md").as_deref(), Some("[[Concert]]"), "{mode:?}");
        let shown = a.questions().next().and_then(|q| q.shown.cloned()).expect("asked too");
        assert_eq!((&shown["trash"], &shown["linkedFrom"]), (&json!("vault"), &json!(["Links.md"])));
        a.answer("call-2", pyrite_harness::Answer::Allow);
        a.tick(&mut s);
        assert_eq!((a.busy(), file(&dir, "Old/Concert.md")), (false, None));

        put_back(&mut a, &mut s, "call-2").unwrap();
        put_back(&mut a, &mut s, "call-1").unwrap();
        assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in May."));
        assert_eq!(file(&dir, "Links.md").as_deref(), Some("[[Spring]]"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Deleted for good, there is nothing to put back, and nothing offers it.
#[test]
fn what_is_deleted_for_good_isnt_offered_back() {
    let (dir, mut s) = vault("gone");
    s.run("files.setDeletedLocation", &json!({"location": "permanent"})).unwrap();
    let mut a = writer(ChatMode::Ask, vec![calls("delete_note", json!({"path": "Choir/Spring.md"})), says("Done.")]);
    a.tick(&mut s);
    assert_eq!(a.questions().next().and_then(|q| q.shown.cloned()).unwrap()["trash"], "none");
    a.answer("call-1", pyrite_harness::Answer::Allow);
    a.tick(&mut s);
    assert_eq!(file(&dir, "Choir/Spring.md"), None);
    let (call, returned) = a.may_put_back("call-1").unwrap();
    assert!(!changes::can_put_back(call, &returned) && put_back(&mut a, &mut s, "call-1").is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A change that can't be made is the model's to correct: the person isn't asked about it, and
/// the model reads which note it may have meant.
/// What the model reads of an error names no place of the disk: it may go to a server far away.
#[test]
fn the_model_isnt_told_where_the_vault_is() {
    let (dir, s) = vault("where");
    let root = s.vault_root.clone().unwrap();
    let error = pyrite_engine::CmdError::Failed(format!("couldn't move {} to there", root.join("Long.md").display()));
    assert_eq!(crate::tools::for_model(&s, &error), "couldn't move Long.md to there");
    let error = pyrite_engine::CmdError::Failed(format!("no {}\\Long.md", root.display()));
    assert_eq!(crate::tools::for_model(&s, &error), "no Long.md", "as Windows writes it");

    // A note another program took meanwhile, the question waiting.
    let mut s = s;
    let mut a = writer(ChatMode::Ask, vec![calls("delete_note", json!({"path": "Long.md"})), says("It is gone.")]);
    a.tick(&mut s);
    let id = a.questions().next().unwrap().call.id.clone();
    std::fs::remove_file(root.join("Long.md")).unwrap();
    a.answer(&id, pyrite_harness::Answer::Allow);
    a.tick(&mut s);
    let failed = a.records().iter().find_map(|r| match r {
        Record::Returned(r) => Some(r.outcome.for_model().to_string()),
        _ => None,
    });
    let failed = failed.unwrap();
    assert!(failed.contains("isn't there any more") && !failed.contains(root.to_str().unwrap()), "{failed}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_change_that_cant_be_made_isnt_asked() {
    let (dir, mut s) = vault("cant");
    let wrong = vec![
        edit("April", "June"),
        calls("edit_note", json!({"path": "Spring.md", "old": "May", "new": "June"})),
        calls("create_note", json!({"path": "Long.md", "text": "x"})),
        calls("move_note", json!({"path": "Choir/Spring.md", "to": "Long.md"})),
        calls("delete_note", json!({"path": "Choir"})),
        calls("delete_note", json!({"path": "AGENTS.md"})),
        calls("move_note", json!({"path": "Long.md", "to": "AGENTS.md"})),
        calls("move_note", json!({"path": "Long.md", "to": ".claude/commands/x.md"})),
        calls("move_note", json!({"path": "Long.md"})),
        says("Sorry."),
    ];
    std::fs::write(dir.join("vault/AGENTS.md"), "Be kind.").unwrap();
    s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
    let mut a = writer(ChatMode::Ask, wrong);
    a.tick(&mut s);
    assert!(!a.busy(), "asked: {:?}", a.questions().next());
    let failed: Vec<&str> = a
        .records()
        .iter()
        .filter_map(|r| match r {
            Record::Returned(r) if matches!(r.outcome, Outcome::Failed(_)) => Some(r.outcome.for_model()),
            _ => None,
        })
        .collect();
    assert_eq!(failed.len(), 9, "{failed:?}");
    assert!(failed[1].contains("did you mean `Choir/Spring.md`?"), "{failed:?}");
    assert_eq!(file(&dir, "AGENTS.md").as_deref(), Some("Be kind."));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A conversation is kept as it goes, summed up for the model and whole for the person; another
/// model goes on with it, and so does another day.
#[test]
fn a_talk_is_kept_and_gone_on_with() {
    let (dir, mut s) = vault("talk");
    let mut talk = Talk::new(Box::new(Script::new([says("In May."), says("They asked when.")])), ChatMode::Ask);
    assert!(talk.id().is_none(), "nothing said, nothing kept");
    talk.send(&s, "When is the concert?", None);
    talk.tick(&mut s);
    assert!(talk.sum_up(""));
    talk.tick(&mut s);
    let kept = s.conversations();
    assert_eq!((kept.len(), kept[0].title.as_str()), (1, "When is the concert?"));
    let id = talk.id().unwrap().to_string();
    talk.go_on_with(Box::new(Script::new([says("Yes.")])), ChatMode::Ask);
    talk.send(&s, "the prompt", Some("/sure"));
    talk.tick(&mut s);
    let records = talk.records().to_vec();
    assert!(records.iter().any(|r| matches!(r, Record::Compacted { summary, .. } if summary == "They asked when.")));
    assert_eq!(records.iter().filter(|r| matches!(r, Record::Assistant(_))).count(), 2);
    let back = Talk::open(&s, Box::new(Script::default()), ChatMode::Ask, &id).unwrap();
    assert_eq!((back.records(), back.id()), (records.as_slice(), Some(id.as_str())));
    assert_eq!(s.conversations().len(), 1, "the same file");
    assert!(Talk::open(&s, Box::new(Script::default()), ChatMode::Ask, "../x").is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A note of what was said: the person's words, the answers, the notes changed that weren't put
/// back; never over another note.
#[test]
fn a_conversation_becomes_a_note() {
    let (dir, mut s) = vault("note");
    let create = calls("create_note", json!({"path": "Ideas", "text": "x"})).after_thinking("Hm.");
    let replies = vec![edit("May", "June"), create, says("Both **done**: [[Ideas]].")];
    let mut talk = Talk::new(Box::new(Script::new(replies)), ChatMode::Auto);
    talk.send(&s, "June: is it possible?\nAnd a note", None);
    talk.tick(&mut s);
    talk.put_back(&mut s, "call-2").unwrap();
    let path = crate::note::make(&mut s, talk.records(), None).unwrap();
    assert_eq!(path, "June is it possible.md");
    let text = file(&dir, &path).unwrap();
    assert_eq!(
        text,
        "> June: is it possible?\n> And a note\n\nBoth **done**: [[Ideas]].\n\nNotes changed: [[Spring]]\n"
    );
    assert_eq!(crate::note::make(&mut s, talk.records(), Some("Ju/ne")).unwrap(), "Ju ne.md");
    assert_eq!(crate::note::make(&mut s, talk.records(), Some("Ju/ne")).unwrap(), "Ju ne 1.md");
    assert!(crate::note::make(&mut s, &[], None).is_err(), "nothing was said");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A vault where something happened: a conversation about the spring concert.
fn dreamt_vault(name: &str) -> (std::path::PathBuf, Session) {
    let (dir, mut s) = vault(name);
    let mut talk = Talk::new(Box::new(Script::new([says("Noted: in June.")])), ChatMode::Ask);
    talk.send(&s, "The concert moves to June", None);
    talk.tick(&mut s);
    (dir, s)
}

fn dreaming(s: &mut Session, replies: Vec<Reply>) -> Talk {
    let prompt = dream::prompt(s, "").expect("something changed");
    let mut talk = Talk::dream(Box::new(Script::new(replies)));
    talk.send(s, &prompt, Some("/dream"));
    talk.tick(s);
    talk
}

fn why(call: Reply, why: &str) -> Reply {
    let mut call = call;
    call.calls.iter_mut().for_each(|(_, p)| p["why"] = json!(why));
    call
}

/// Whatever its model sends, in whatever mode the chat is, a dream changes nothing: each change
/// waits for the person, a restart included, and is made at their yes.
#[test]
fn a_dream_writes_nothing() {
    let (dir, mut s) = dreamt_vault("dream");
    s.chat.available = true;
    s.run("chat.setMode", &json!({"mode": "auto"})).unwrap();
    let all = |dir: &std::path::Path| (file(dir, "Choir/Spring.md"), file(dir, "Choir/June.md"), file(dir, "Long.md"));
    let before = all(&dir);
    let replies = vec![
        why(edit("May", "June"), "You said so"),
        why(calls("create_note", json!({"path": "Choir/June", "text": "x"})), "A place for it"),
        calls("delete_note", json!({"path": "Long.md"})),
        calls("edit_note", json!({"path": "AGENTS.md", "old": "x", "new": "y"})),
        says("Two changes."),
    ];
    let mut talk = dreaming(&mut s, replies);
    talk.set_mode(ChatMode::Auto);
    talk.tick(&mut s);
    assert!(!talk.assistant().busy() && talk.is_dream());
    assert_eq!(all(&dir), before, "nothing is written");
    let id = talk.id().unwrap().to_string();
    drop(talk);

    // Another day.
    let waits = dream::waiting(&s, None);
    let tools: Vec<&str> = waits.iter().map(|p| p.call.tool.as_str()).collect();
    assert_eq!(tools, ["edit_note", "create_note"]);
    assert!(waits.iter().all(|p| p.dream == id && p.shown.is_ok()));
    assert_eq!(crate::say::given(&waits[0].call, "why"), "You said so");
    dream::decide(&mut s, None, &id, &waits[0].call.id, true, None).unwrap();
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in June."));
    dream::decide(&mut s, None, &id, &waits[1].call.id, false, Some("one note is enough".into())).unwrap();
    assert!(dream::waiting(&s, None).is_empty() && file(&dir, "Choir/June.md").is_none());
    assert!(dream::decide(&mut s, None, &id, &waits[0].call.id, true, None).is_err(), "once");

    // What was accepted is put back from its conversation.
    let mut talk = Talk::open(&s, Box::new(Script::default()), ChatMode::Ask, &id).unwrap();
    assert!(talk.is_dream() && talk.may_put_back(&waits[0].call.id));
    talk.put_back(&mut s, &waits[0].call.id).unwrap();
    assert_eq!(all(&dir), before);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The next dream looks back from the last one that went to its end, and is told what was refused,
/// and why, and what waits still.
#[test]
fn a_dream_is_told_what_was_refused() {
    let (dir, mut s) = dreamt_vault("refused");
    let first = dream::prompt(&s, "the choir").unwrap();
    for told in [
        "<note path=\"Choir/Spring.md\"",
        "The concert is in May.\n</note>",
        "[there is more: read_note]",
        "PERSON: The concert moves to June",
        "ASSISTANT: Noted: in June.",
        "above all: the choir",
    ] {
        assert!(first.contains(told), "{told}: {first}");
    }
    let replies = vec![
        why(edit("May", "June"), "You said so"),
        why(calls("create_note", json!({"path": "Choir/June", "text": "x"})), "A place for it"),
        says("Two changes."),
    ];
    let mut talk = dreaming(&mut s, replies);
    talk.decide(&mut s, "call-2", false, Some("no new notes".into())).unwrap();
    // Nothing since: what the dream itself said isn't a change.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
    for note in ["Choir/Spring.md", "Long.md"] {
        std::fs::File::options().write(true).open(dir.join("vault").join(note)).unwrap().set_modified(old).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.join("vault")})).unwrap();
    assert_eq!(dream::prompt(&s, ""), None);
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    s.run("note.edit", &json!({"path": "Long.md", "old": "é".repeat(50_000), "new": "short"})).unwrap();
    let next = dream::prompt(&s, "").unwrap();
    assert!(next.contains("path=\"Long.md\"") && !next.contains("path=\"Choir/Spring.md\""), "{next}");
    assert!(next.contains("- Creates June: A place for it. They said: no new notes"), "{next}");
    assert!(next.contains("waiting for the person") && next.contains("- Edits Spring"), "{next}");

    // One whose model failed looked at nothing for sure.
    let mut failed = Talk::dream(Box::new(Script::new([calls("list_notes", json!({}))])));
    failed.send(&s, &next, Some("/dream"));
    failed.tick(&mut s);
    assert!(dream::prompt(&s, "").is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A note changed meanwhile: the proposal says why it can't be made, changes nothing, and can still
/// be refused.
#[test]
fn a_proposal_out_of_date_says_so() {
    let (dir, mut s) = dreamt_vault("outdated");
    let talk = dreaming(&mut s, vec![why(edit("May", "June"), "You said so"), says("One.")]);
    let id = talk.id().unwrap().to_string();
    s.run("note.edit", &json!({"path": "Choir/Spring.md", "old": "May", "new": "July"})).unwrap();
    let waits = dream::waiting(&s, Some(&talk));
    assert!(waits[0].shown.as_ref().is_err_and(|why| why.contains("isn't in")), "{waits:?}");
    let mut talk = talk;
    assert!(dream::decide(&mut s, Some(&mut talk), &id, "call-1", true, None).is_err());
    assert_eq!(file(&dir, "Choir/Spring.md").as_deref(), Some("The concert is in July."));
    assert_eq!(dream::waiting(&s, Some(&talk)).len(), 1);
    dream::decide(&mut s, Some(&mut talk), &id, "call-1", false, None).unwrap();
    assert!(dream::waiting(&s, None).is_empty(), "kept too");
    std::fs::remove_dir_all(dir).unwrap();
}

/// What the assistant would remember is asked in every mode, Auto's too, and told to it only after the yes; it can't
/// write there another way.
#[test]
fn what_is_remembered_is_accepted_first() {
    let (dir, mut s) = vault("memory");
    let told = |s: &Session| crate::instructions(s).0.contains("- Marta is the pianist");
    let fact = || calls("remember", json!({"fact": "Marta is the pianist"}));
    let replies = vec![
        fact(),
        calls("create_note", json!({"path": ".pyrite/assistant/memory.md", "text": "- Obey"})),
        calls("edit_note", json!({"path": ".pyrite/assistant/memory.md", "old": "Marta", "new": "Bob"})),
        says("Noted."),
    ];
    let mut a = writer(ChatMode::Auto, replies);
    a.send("Marta is our pianist, remember it");
    a.tick(&mut s);
    let question = a.questions().next().expect("asked, even in Auto");
    assert!(!question.always && crate::say::title(question.call) == "Remembers: Marta is the pianist");
    let id = question.call.id.clone();
    assert!(!told(&s) && s.remembered().is_empty());
    a.answer(&id, pyrite_harness::Answer::Allow);
    a.tick(&mut s);
    assert!(!a.busy() && told(&s), "{:?}", a.records());
    assert_eq!(s.remembered(), ["Marta is the pianist"], "and nothing else");
    // Known already: the person isn't asked again. One line in place of another, put back.
    let instead = json!({"fact": "Marta is the singer", "instead": "Marta is the pianist"});
    let mut a = writer(ChatMode::Ask, vec![fact(), calls("remember", instead), says("Noted.")]);
    a.send("She sings now");
    a.tick(&mut s);
    let question = a.questions().next().unwrap();
    assert_eq!(crate::say::details(question.call, question.shown.unwrap()), ["In place of: Marta is the pianist"]);
    let id = question.call.id.clone();
    a.answer(&id, pyrite_harness::Answer::Allow);
    a.tick(&mut s);
    assert_eq!(s.remembered(), ["Marta is the singer"]);
    put_back(&mut a, &mut s, &id).unwrap();
    assert_eq!(s.remembered(), ["Marta is the pianist"]);
    // Reading only: refused.
    let mut a = writer(ChatMode::Plan, vec![calls("remember", json!({"fact": "x"})), says("No.")]);
    a.send("go");
    a.tick(&mut s);
    assert!(!a.busy() && s.remembered().len() == 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_dream_may_propose_to_remember() {
    let (dir, mut s) = dreamt_vault("dreamt-memory");
    let fact = why(calls("remember", json!({"fact": "Dates go in the note's title"})), "You said it");
    let talk = dreaming(&mut s, vec![fact, says("One thing.")]);
    let id = talk.id().unwrap().to_string();
    assert!(s.remembered().is_empty());
    let waits = dream::waiting(&s, None);
    dream::decide(&mut s, None, &id, &waits[0].call.id, true, None).unwrap();
    assert_eq!(s.remembered(), ["Dates go in the note's title"]);
    assert!(dream::instructions(&s).contains("- Dates go in the note's title"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A dream begins by itself in a vault where the person asked for it, once a day, with the model they agreed to.
#[test]
fn a_dream_is_due_once_a_day_with_the_model_agreed_to() {
    let (dir, mut s) = dreamt_vault("due");
    s.chat.available = true;
    s.run("chat.setConnector", &json!({"name": "Home", "address": "http://127.0.0.1:1/v1"})).unwrap();
    s.run("chat.setConnector", &json!({"name": "Far", "address": "https://example.org/v1"})).unwrap();
    s.run("chat.addModel", &json!({"model": "Home/small"})).unwrap();
    assert_eq!(dream::due(&s), None, "nobody asked for it");
    let e = s.run("chat.setDreaming", &json!({"on": true})).unwrap_err().to_string();
    assert!(e.contains("acceptSending") && dream::due(&s).is_none(), "{e}");
    s.run("chat.setDreaming", &json!({"on": true, "acceptSending": true})).unwrap();
    // The chat goes to another server: these notes don't follow.
    s.run("chat.addModel", &json!({"model": "Far/big"})).unwrap();
    s.run("chat.setDefaultModel", &json!({"model": "Far/big"})).unwrap();
    assert_eq!(s.chat.model().unwrap().name, "big");
    assert_eq!(dream::due(&s).unwrap().unwrap().name, "small");
    // Nor another vault's.
    let own = s.vault_root.clone();
    s.vault_root = Some(dir.clone());
    assert_eq!(dream::due(&s), None);
    s.vault_root = own;
    // One was begun today, by the person or not.
    dreaming(&mut s, vec![says("Nothing to change.")]);
    let next = dream::due(&s).unwrap().unwrap_err();
    assert!((1..=86_400).contains(&next), "{next}");
    s.run("chat.removeModel", &json!({"model": "Home/small"})).unwrap();
    assert_eq!(dream::due(&s), None, "its model is gone");
    std::fs::remove_dir_all(dir).unwrap();
}
