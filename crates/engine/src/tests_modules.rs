//! Pyrite's own modules at work in a session, on a vault: what a person does with each, through the
//! commands the window runs. What each reads and computes is tested where it is written
//! (`pyrite-modules`).

use std::path::{Path, PathBuf};

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::Session;

struct Vault {
    s: Session,
    dir: PathBuf,
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Vault {
    /// A vault of these notes, with the module `on` turned on.
    fn new(name: &str, on: &str, notes: &[(&str, &str)]) -> Vault {
        let dir = std::env::temp_dir().join(format!("pyrite-modules-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (path, text) in notes {
            let file = dir.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let mut v = Vault { s: Session::new(Document::new()), dir };
        v.open();
        v.run("plugins.setCorePlugin", json!({"plugin": on, "on": true}));
        v
    }

    fn open(&mut self) {
        let dir: &Path = &self.dir;
        self.s.run("vault.open", &json!({"path": dir})).unwrap();
    }

    fn run(&mut self, id: &str, params: Value) -> Value {
        self.s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
    }

    fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.dir.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn view(&mut self, id: &str) -> String {
        self.run("plugins.draw", json!({"view": id}))["widget"].to_string()
    }

    fn shown(&self) -> String {
        self.s.open_note().map(|n| n.to_string()).unwrap_or_default()
    }
}

#[test]
fn a_board_s_card_moves_and_moves_back() {
    let text = "---\nkanban-plugin: board\n---\n## To do\n\n- [ ] paint\n\n## Done\n\n**Complete**\n";
    let mut v = Vault::new("kanban", "kanban", &[("Board.md", text)]);
    v.run("file.open", json!({"path": "Board.md"}));
    assert_eq!(v.s.note_view(), Some("kanban-plugin"));
    let board = v.run("plugins.draw", json!({}))["note"].clone();
    assert_eq!(board["lanes"][0]["cards"][0]["text"], "paint");
    v.run("ext.kanban.move", json!({"from": 0, "card": 0, "to": 1}));
    assert!(v.s.tab.doc.plain_text().ends_with("**Complete**\n- [x] paint"), "{}", v.s.tab.doc.plain_text());
    assert_eq!(v.s.undo_labels(), ["Move a card"]);
    v.run("edit.undo", json!({}));
    v.run("file.save", json!({}));
    assert_eq!(v.file("Board.md"), text, "the same bytes");
    v.run("ext.kanban.newBoard", json!({"name": "Work/New"}));
    assert_eq!(v.shown(), "Work/New.md");
    assert_eq!(v.run("plugins.draw", json!({}))["note"]["lanes"].as_array().map(Vec::len), Some(3));
    assert!(v.s.run("ext.kanban.newBoard", &json!({"name": "Work/New"})).is_err(), "never over another note");
}

#[test]
fn the_calendar_opens_a_day_and_marks_it() {
    let mut v = Vault::new("calendar", "calendar", &[("A.md", "")]);
    v.run("tools.setDailyNote", json!({"folder": "Journal"}));
    v.run("ext.calendar.show", json!({}));
    assert!(!v.view("ext.calendar.show").contains("\"dots\":1"));
    let today = crate::clock::format("YYYY-MM-DD", &crate::clock::now());
    v.run("ext.calendar.openDay", json!({"date": today}));
    assert_eq!(v.shown(), format!("Journal/{today}.md"));
    assert!(v.s.undo_labels().is_empty(), "a note opened is no edit");
    let view = v.view("ext.calendar.show");
    assert!(view.contains("\"dots\":1") && view.contains("\"selected\":true"), "{view}");
    v.run("ext.calendar.month", json!({"by": 1}));
    assert_ne!(v.view("ext.calendar.show"), view);
    v.run("ext.calendar.month", json!({"by": 0}));
    assert_eq!(v.view("ext.calendar.show"), view);
}

#[test]
fn the_homepage_opens_with_the_vault_and_from_anywhere() {
    let mut v = Vault::new("homepage", "homepage", &[("Notes/Start.md", "hi"), ("B.md", "")]);
    assert_eq!(v.shown(), "", "none chosen: nothing opens by itself");
    v.run("plugins.set", json!({"plugin": "homepage", "setting": "note", "value": "Start"}));
    v.run("file.open", json!({"path": "B.md"}));
    v.run("ext.homepage.open", json!({}));
    assert_eq!(v.shown(), "Notes/Start.md");
    v.s = Session::new(Document::new());
    v.open();
    assert_eq!(v.shown(), "Notes/Start.md", "with the vault");
    v.run("plugins.set", json!({"plugin": "homepage", "setting": "note", "value": "Gone"}));
    assert!(v.s.run("ext.homepage.open", &json!({})).unwrap_err().to_string().contains("isn't in the vault"));
}

#[test]
fn the_recent_files_are_kept_with_the_vault() {
    let mut v = Vault::new("recent", "recent-files", &[("A.md", ""), ("d/B.md", "")]);
    for note in ["A.md", "d/B.md", "A.md"] {
        v.run("file.open", json!({"path": note}));
    }
    v.run("file.rename", json!({"to": "Z.md"}));
    v.s = Session::new(Document::new());
    v.open();
    let kept = v.run("plugins.list", json!({}));
    let mine = kept["extensions"].as_array().unwrap().iter().find(|e| e["id"] == "recent-files").unwrap().clone();
    let list = mine["settings"].as_array().unwrap().iter().find(|s| s["name"] == "list").unwrap()["value"].clone();
    assert_eq!(list, json!(["Z.md", "d/B.md"]));
    assert!(v.view("ext.recent-files.show").contains("Z"));
    v.run("ext.recent-files.clear", json!({}));
    assert!(!v.view("ext.recent-files.show").contains("\"Z\""));
}

#[test]
fn an_icon_follows_its_file() {
    let mut v = Vault::new(
        "icons",
        "icons",
        &[("d/A.md", ""), ("B.md", "---\nicon: star\n---\n"), ("E.md", "---\nicon: LiBook\n---\n")],
    );
    v.run("ext.icons.set", json!({"path": "d/A.md", "icon": "🌱"}));
    v.run("ext.icons.set", json!({"path": "d", "icon": "home"}));
    v.s.vault_now();
    assert_eq!(v.s.file_icon("d/A.md").as_deref(), Some("🌱"));
    assert_eq!(v.s.file_icon("B.md").as_deref(), Some("star"));
    assert_eq!(v.s.file_icon("E.md"), None, "another application's name");
    v.run("file.open", json!({"path": "d/A.md"}));
    v.run("file.rename", json!({"to": "d/C.md"}));
    assert_eq!((v.s.file_icon("d/C.md").as_deref(), v.s.file_icon("d/A.md")), (Some("🌱"), None));
    v.run("ext.icons.remove", json!({"path": "d/C.md"}));
    assert_eq!(v.s.file_icon("d/C.md"), None);
    assert_eq!(v.s.file_icon("d").as_deref(), Some("home"));
}

#[test]
fn a_tag_is_renamed_in_every_note_and_merged_only_when_asked() {
    let notes = [("A.md", "#work and #work/late\n"), ("B.md", "---\ntags: [work]\n---\n"), ("C.md", "#job #works\n")];
    let mut v = Vault::new("tags", "tag-tools", &notes);
    v.run("file.open", json!({"path": "A.md"}));
    let e = v.s.run("ext.tag-tools.rename", &json!({"tag": "#work", "name": "job"})).unwrap_err().to_string();
    assert!(e.contains("#job already"), "{e}");
    assert_eq!(v.file("B.md"), notes[1].1, "nothing done yet");
    let done = v.run("ext.tag-tools.rename", json!({"tag": "work", "name": "job", "merge": true}));
    assert_eq!(done, json!({"notes": 2, "failed": []}));
    assert_eq!(v.s.tab.doc.plain_text().trim_end(), "#job and #job/late");
    assert_eq!(v.file("B.md"), "---\ntags: [job]\n---\n");
    assert_eq!(v.file("C.md"), notes[2].1);
    v.run("edit.undo", json!({}));
    assert_eq!(v.s.tab.doc.plain_text().trim_end(), "#work and #work/late", "the open note's change is a step");
}

#[test]
fn a_template_asks_then_writes_and_the_caret_lands() {
    let template = "---\nkind: log\nmood: x\n---\n# <% tp.file.title %>\nBy <% tp.system.prompt(\"Who?\") %>: <% tp.file.cursor() %>.\n<%* evil() %>\n";
    let mut v = Vault::new("templater", "templater", &[("T/Log.md", template), ("Day.md", "---\nmood: calm\n---\n")]);
    v.run("file.open", json!({"path": "Day.md"}));
    let asked = v.run("ext.templater.insert", json!({"template": "Log"}));
    assert_eq!(asked["ask"][0]["name"], "Who?");
    assert_eq!(v.s.tab.doc.plain_text().trim(), "", "nothing written before it is answered");
    v.run("ext.templater.insert", json!({"template": "Log", "answers": {"Who?": "Ana"}}));
    assert_eq!(v.s.tab.doc.plain_text().trim_end(), "# Day\nBy Ana: .\n<%* evil() %>");
    let caret = v.s.tab.sel.focus;
    assert_eq!((caret.block, caret.off), (1, "By Ana: ".len()));
    let text = |k: &str| v.s.tab.doc.frontmatter.get(k).map(|p| p.items().join(","));
    assert_eq!((text("kind").as_deref(), text("mood").as_deref()), (Some("log"), Some("calm")), "the note's own stay");
    assert!(v.s.status.contains("evil"), "{}", v.s.status);
    v.run("edit.undo", json!({}));
    assert_eq!(v.s.tab.doc.plain_text().trim(), "", "one step");
}

#[test]
fn an_action_of_the_user_s_is_a_command() {
    let mut v = Vault::new(
        "actions",
        "actions",
        &[("Log.md", "# Log\n## Today\n"), ("T.md", "for {{VALUE:Who}}\n"), ("A.md", "a")],
    );
    v.run(
        "ext.actions.addCapture",
        json!({"label": "Log it", "note": "Log", "text": "- {{VALUE}}", "heading": "Today"}),
    );
    v.run("hotkeys.set", json!({"command": "ext.actions.logIt", "key": "Mod+Alt+Shift+F7"}));
    assert_eq!(v.s.by_shortcut("Mod+Alt+Shift+F7").map(|c| c.label), Some("Log it"));
    let asked = v.run("ext.actions.logIt", json!({}));
    let question = asked["ask"][0]["name"].as_str().unwrap().to_string();
    v.run("ext.actions.logIt", json!({"answers": {question: "done"}}));
    assert_eq!(v.file("Log.md"), "# Log\n## Today\n- done\n");
    v.run(
        "ext.actions.addTemplate",
        json!({"label": "Meet", "template": "T", "title": "With {{VALUE:Who}}", "folder": "M"}),
    );
    v.run("ext.actions.meet", json!({"answers": {"Who": "Ana"}}));
    assert_eq!((v.shown().as_str(), v.file("M/With Ana.md").as_str()), ("M/With Ana.md", "for Ana\n"));
    // A macro recorded, kept, played.
    v.run("file.open", json!({"path": "A.md"}));
    v.run("tools.recordMacro", json!({"action": "start"}));
    v.run("caret.docEnd", json!({}));
    v.run("text.insert", json!({"text": "!"}));
    v.run("ext.actions.saveMacro", json!({"label": "Shout"}));
    v.run("ext.actions.shout", json!({}));
    assert_eq!(v.s.tab.doc.plain_text(), "a!!");
    // They come back with the vault, and leave when removed.
    v.s = Session::new(Document::new());
    v.open();
    assert!(v.s.registry().get("ext.actions.shout").is_some());
    v.run("ext.actions.remove", json!({"name": "shout"}));
    assert!(v.s.registry().get("ext.actions.shout").is_none());
}

#[test]
fn a_snippet_s_settings_change_how_things_look() {
    let mut v = Vault::new("style", "style-settings", &[("A.md", "")]);
    let css = "/* @settings\nname: Mine\nid: mine\nsettings:\n    -\n        id: big\n        title: Big text\n        type: class-toggle\n    -\n        id: my-size\n        title: Size\n        type: variable-number\n        default: 30\n        format: px\n*/\nbody.big editor p { font-size: var(--my-size) }";
    v.run("appearance.addSnippet", json!({"name": "mine", "css": css}));
    let size = |v: &Vault| v.s.appearance.inspect("editor > p").unwrap().font_size;
    let usual = size(&v);
    v.run("ext.style-settings.set", json!({"key": "mine@@big", "value": true}));
    assert_eq!(size(&v), 30.0);
    v.run("ext.style-settings.set", json!({"key": "mine@@my-size", "value": 50}));
    assert_eq!(size(&v), 50.0);
    assert!(v.view("ext.style-settings.show").contains("Big text"));
    v.run("ext.style-settings.reset", json!({}));
    assert_eq!(size(&v), usual);
    v.run("ext.style-settings.set", json!({"key": "mine@@big", "value": true}));
    v.run("appearance.removeSnippet", json!({"name": "mine"}));
    assert_eq!(size(&v), usual, "the snippet gone, its settings are");
}

/// An open note isn't on the disk yet: a query sees the vault as it was saved, a command that reads a
/// note sees it as it is on the screen.
#[test]
fn a_task_ticked_in_the_open_note_is_one_step() {
    let mut v = Vault::new("tick", "tasks", &[("A.md", "---\nk: v\n---\n- [ ] a 🔁 every day 📅 2026-01-01\n")]);
    v.run("file.open", json!({"path": "A.md"}));
    v.run("ext.tasks.toggleDone", json!({}));
    let text = v.s.tab.doc.plain_text();
    assert!(text.starts_with("- [ ] a 🔁 every day 📅 2026-01-02\n- [x] a 🔁 every day 📅 2026-01-01 ✅ "), "{text}");
    v.run("edit.undo", json!({}));
    assert_eq!(v.s.tab.doc.plain_text().trim_end(), "- [ ] a 🔁 every day 📅 2026-01-01");
    v.run("ext.tasks.toggle", json!({"note": "A.md", "line": 0, "text": "a 🔁 every day"}));
    assert_eq!(v.s.tab.doc.blocks.len(), 2, "found by its text, wherever it is now");
    let e = v.s.run("ext.tasks.toggle", &json!({"note": "A.md", "line": 0, "text": "gone"})).unwrap_err().to_string();
    assert!(e.contains("isn't in the note any more"), "{e}");
}

/// The vault is read for who asks something of it, not because modules are on: on twenty thousand notes
/// it is a moment the window would spend frozen.
#[test]
fn opening_notes_reads_no_vault() {
    let mut v =
        Vault::new("unread", "homepage", &[("Start.md", "- [ ] a 📅 2026-01-01\n"), ("T.md", "<% tp.file.title %>")]);
    for id in ["calendar", "recent-files", "icons", "tag-tools", "templater", "actions", "style-settings"] {
        v.run("plugins.setCorePlugin", json!({"plugin": id, "on": true}));
    }
    v.run("plugins.set", json!({"plugin": "homepage", "setting": "note", "value": "Start"}));
    v.open();
    v.run("ext.homepage.open", json!({}));
    v.run("ext.calendar.month", json!({"by": 1}));
    v.run("ext.tasks.toggleDone", json!({}));
    v.run("ext.templater.insert", json!({"template": "T"}));
    v.run("file.save", json!({}));
    assert!(!v.s.plugins.index.is_ready());
    v.run("ext.tasks.query", json!({"query": "done"}));
    assert!(v.s.plugins.index.is_ready());
}
