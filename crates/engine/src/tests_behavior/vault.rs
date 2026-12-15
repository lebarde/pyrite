//! A vault and its notes: creating, deleting, renaming and moving notes, the daily note,
//! templates, attachments, the vault's settings and appearance, PDF export.

use super::*;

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

    // 6. Re-open index note (its tab closed: it is read from the disk again)
    s.run("workspace.closeTab", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "notes/index.md"})).unwrap();
    assert_eq!(s.tab.doc.title, "index");
    assert!(s.tab.doc.plain_text().contains("[[target|My Target]]"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The appearance is saved in the vault (`.pyrite/`) and comes back when the vault opens.
#[test]
fn appearance_settings_are_saved_in_the_vault() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-appearance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = |s: &mut Session| s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();

    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    open(&mut s);
    let r = s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(r["settings"]["saved"], json!(true));
    s.run("appearance.setTheme", &json!({"css": "h1 { color: #123456 }", "name": "my/theme"})).unwrap();
    s.run("appearance.addSnippet", &json!({"name": "wide", "css": "editor { max-width: none }"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    s.run("appearance.setAccentColor", &json!({"color": "#8a4fff"})).unwrap();
    s.run("appearance.setFontSize", &json!({"size": 18})).unwrap();
    s.run("appearance.setFont", &json!({"role": "monospace", "family": "Liberation Mono"})).unwrap();
    assert!(dir.join(".pyrite/themes/my-theme.css").exists());
    assert!(dir.join(".pyrite/snippets/wide.css").exists());

    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    let r = t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(r["appearance"]["loaded"], json!(true), "{r}");
    let st = t.run("appearance.state", &json!({})).unwrap();
    assert_eq!(
        (st["scheme"].clone(), st["mode"].clone(), st["theme"].clone()),
        (json!("dark"), json!("source"), json!("my-theme"))
    );
    assert_eq!(st["snippets"], json!(["wide"]));
    let h1 = t.run("appearance.inspect", &json!({"path": "editor > h1"})).unwrap();
    assert_eq!(h1["color"], json!("#123456"));
    assert_eq!(
        st["settings"],
        json!({"accent": "#8a4fff", "fontSize": 18.0, "fonts": {"interface": [], "text": [], "monospace": ["Liberation Mono"]}})
    );
    // A hand-edited settings file is checked like a command's parameters.
    let file = dir.join(".pyrite/appearance.json");
    std::fs::write(
        &file,
        // One name, as before 2026-11-25; a list, its bad names left out.
        r#"{"accent": "nope", "fontSize": 900, "fontText": "a\"b", "fontInterface": "Liberation Sans",
            "fontMonospace": ["Iosevka", "x\"; }", "Liberation Mono"]}"#,
    )
    .unwrap();
    let r = t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(r["appearance"]["problems"].as_array().map(Vec::len), Some(2), "{r}");
    let st = t.run("appearance.state", &json!({})).unwrap();
    assert_eq!(
        st["settings"],
        json!({"accent": null, "fontSize": null, "fonts": {"interface": ["Liberation Sans"], "text": [], "monospace": ["Iosevka", "Liberation Mono"]}})
    );
    // The settings folder is not part of the vault's notes.
    assert!(!r["tree"].to_string().contains(".pyrite"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An agent confined without write access still changes the appearance; it just isn't saved.
#[test]
fn appearance_changes_apply_even_when_they_cannot_be_saved() {
    let mut s = session("x");
    s.access = crate::FileAccess::deny_all();
    s.vault_root = Some(std::env::temp_dir());
    let r = s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(r["settings"]["saved"], json!(false));
    assert_eq!(s.run("appearance.state", &json!({})).unwrap()["scheme"], json!("dark"));
}

/// With a vault, New Note creates `Untitled.md` (then `Untitled 1.md`) and opens it.
#[test]
fn new_note_creates_an_untitled_file_in_the_vault() {
    let (dir, mut s) = temp_vault("newnote");
    let r = s.run("file.new", &json!({})).unwrap();
    assert_eq!(r["created"], json!("Untitled.md"));
    s.run("text.insert", &json!({"text": "first"})).unwrap();
    let r = s.run("file.new", &json!({"folder": "notes"})).unwrap();
    assert_eq!(r["created"], json!("notes/Untitled.md"));
    // The first note was saved when the second was created (as typed: no final newline added).
    assert_eq!(std::fs::read_to_string(dir.join("Untitled.md")).unwrap(), "first");
    s.run("file.new", &json!({"folder": "notes"})).unwrap();
    assert!(dir.join("notes/Untitled 1.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Deleting a vault note moves it to `.trash/` (recoverable), outside the index.
#[test]
fn deleting_a_note_moves_it_to_the_vault_trash() {
    let (dir, mut s) = temp_vault("trash");
    std::fs::write(dir.join("Gone.md"), "bye").unwrap();
    std::fs::write(dir.join("Keeper.md"), "[[Gone]]").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(s.run("link.showBacklinks", &json!({"path": "Gone.md"})).unwrap()["backlinks"], json!(["Keeper.md"]));
    s.run("file.delete", &json!({"path": "Gone.md"})).unwrap();
    assert!(!dir.join("Gone.md").exists());
    assert_eq!(std::fs::read_to_string(dir.join(".trash/Gone.md")).unwrap(), "bye");
    std::fs::write(dir.join("Gone.md"), "again").unwrap();
    s.run("file.delete", &json!({"path": "Gone.md"})).unwrap();
    assert!(dir.join(".trash/Gone 1.md").exists());
    // Outside a vault, deleting for good must be asked for.
    let mut t = session("x");
    t.access = crate::FileAccess::Unrestricted;
    let f = dir.join("outside.txt");
    std::fs::write(&f, "x").unwrap();
    assert!(t.run("file.delete", &json!({"path": f.to_str().unwrap()})).is_err());
    assert!(f.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-04, « Temporary vault »): a folder opened as a temporary vault gets
/// nothing written in it but the notes edited: no `.pyrite/` (settings, options, bookmarks,
/// tabs), no `.trash/` (deleted notes go to the session's trash, in the user's cache folder),
/// and it isn't added to the recent vaults.
#[test]
fn a_temporary_vault_gets_nothing_written_in_it_but_the_notes() {
    let base = std::env::temp_dir().join(format!("pyrite-behavior-temporary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (dir, cache) = (base.join("folder"), base.join("cache"));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(dir.join("Note.md"), "# Note\n[[Gone]]").unwrap();
    std::fs::write(dir.join("Gone.md"), "bye").unwrap();
    std::fs::write(dir.join("sub/Old.md"), "old").unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.recent_vaults = Some(cache.join("vaults.json"));
    s.trash = Some(cache.join("trash"));
    s.remember_workspace();
    let r = s.run("vault.open", &json!({"path": dir.to_str().unwrap(), "temporary": true})).unwrap();
    assert_eq!(r["temporary"], json!(true));
    assert_eq!(r["remembered"], json!(null));
    assert!(!cache.join("vaults.json").exists());
    // Settings, options and bookmarks apply, in memory.
    let r = s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(r["settings"]["saved"], json!(false));
    s.run("appearance.addSnippet", &json!({"name": "wide", "css": "editor { max-width: none }"})).unwrap();
    s.run("files.setNewNoteName", &json!({"name": "Idea"})).unwrap();
    assert_eq!(s.options.new_note_name, "Idea");
    s.run("bookmark.addFolder", &json!({"path": "sub"})).unwrap();
    assert_eq!(s.run("bookmark.list", &json!({})).unwrap()["items"].as_array().map(Vec::len), Some(1));
    // The notes are edited and saved, tabs open and close; deleted notes leave the folder.
    s.run("file.open", &json!({"path": "Note.md"})).unwrap();
    s.run("text.insert", &json!({"text": "more "})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    s.run("workspace.newTab", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "Gone.md"})).unwrap();
    s.run("file.delete", &json!({"path": "Gone.md"})).unwrap();
    s.run("file.delete", &json!({"path": "sub"})).unwrap();
    s.save_workspace();
    assert_eq!(std::fs::read_to_string(cache.join("trash/Gone.md")).unwrap(), "bye");
    assert_eq!(std::fs::read_to_string(cache.join("trash/sub/Old.md")).unwrap(), "old");
    let mut names: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["Note.md"]);
    assert!(std::fs::read_to_string(dir.join("Note.md")).unwrap().contains("more "));
    // Opened as an ordinary vault, it starts from its own (default) settings.
    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_ne!(t.options.new_note_name, "Idea");
    // A session that keeps no trash deletes a temporary vault's notes only when asked for good.
    let mut u = Session::new(Document::new());
    u.access = crate::FileAccess::Unrestricted;
    u.run("vault.open", &json!({"path": dir.to_str().unwrap(), "temporary": true})).unwrap();
    assert!(u.run("file.delete", &json!({"path": "Note.md"})).is_err());
    assert!(dir.join("Note.md").exists());
    u.run("file.delete", &json!({"path": "Note.md", "permanent": true})).unwrap();
    assert!(!dir.join("Note.md").exists() && !dir.join(".trash").exists());
    let _ = std::fs::remove_dir_all(&base);
}

/// `pyrite DIR` opens the vault DIR is in: DIR or its nearest parent with `.pyrite/` or
/// `.obsidian/`; none, and DIR opens as a temporary vault.
#[test]
fn a_folder_belongs_to_the_nearest_vault_above_it() {
    let base = std::env::temp_dir().join(format!("pyrite-behavior-enclosing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("plain/deep")).unwrap();
    std::fs::create_dir_all(base.join("vault/.obsidian")).unwrap();
    std::fs::create_dir_all(base.join("vault/a/b")).unwrap();
    std::fs::create_dir_all(base.join("vault/a/inner/.pyrite")).unwrap();
    let access = crate::FileAccess::Unrestricted;
    let found = |p: &str| crate::io::enclosing_vault(&access, &base.join(p)).unwrap();
    let canon = |p: &str| crate::fsys::canonicalize(base.join(p)).unwrap();
    assert_eq!(found("vault"), Some(canon("vault")));
    assert_eq!(found("vault/a/b"), Some(canon("vault")));
    assert_eq!(found("vault/a/inner"), Some(canon("vault/a/inner")));
    assert_eq!(found("plain/deep"), None);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_daily_note_is_created_once_then_opened() {
    let (dir, mut s) = temp_vault("daily");
    let r = s.run("tools.openDailyNote", &json!({"date": "2026-10-20"})).unwrap();
    assert_eq!(r["created"], json!(true));
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("2026-10-20.md")));
    let r = s.run("tools.openDailyNote", &json!({"date": "2026-10-20"})).unwrap();
    assert_eq!(r["created"], json!(false));
    assert!(s.run("tools.openDailyNote", &json!({"date": "20-10-2026"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browse_lists_folders_and_sidebars_toggle() {
    let (dir, mut s) = temp_vault("browse");
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    let r = s.run("vault.browse", &json!({})).unwrap();
    let names: Vec<String> =
        r["folders"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, vec!["notes"]);
    s.run("workspace.toggleLeftSidebar", &json!({})).unwrap();
    assert!(!s.workspace.left_sidebar && s.workspace.right_sidebar);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The themes compiled into Pyrite are chosen by name, switch to their scheme, and are saved
/// in the vault by name only (no copy of their CSS).
#[test]
fn builtin_themes_are_chosen_by_name_and_saved_by_name() {
    let (dir, mut s) = temp_vault("builtin-theme");
    let list = s.run("appearance.listThemes", &json!({})).unwrap();
    let names: Vec<&str> = list["builtin"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert_eq!(names, vec!["nocturne", "ember"]);
    let background =
        |s: &mut Session| s.run("appearance.inspect", &json!({"path": "app"})).unwrap()["background"].clone();
    let default_dark = {
        s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
        let b = background(&mut s);
        s.run("appearance.setScheme", &json!({"scheme": "light"})).unwrap();
        b
    };
    let r = s.run("appearance.setTheme", &json!({"builtin": "Ember"})).unwrap();
    assert_eq!(
        (r["theme"].clone(), r["scheme"].clone(), r["settings"]["saved"].clone()),
        (json!("ember"), json!("dark"), json!(true))
    );
    let ember = background(&mut s);
    assert_ne!(ember, default_dark);
    s.run("appearance.setTheme", &json!({"builtin": "nocturne"})).unwrap();
    assert_ne!(background(&mut s), ember);
    assert!(
        !dir.join(".pyrite/themes").exists() || std::fs::read_dir(dir.join(".pyrite/themes")).unwrap().next().is_none()
    );
    assert!(s.run("appearance.setTheme", &json!({"builtin": "solarized"})).is_err());
    assert!(s.run("appearance.setTheme", &json!({"builtin": "ember", "css": "p {}"})).is_err());

    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let st = t.run("appearance.state", &json!({})).unwrap();
    assert_eq!(
        (st["theme"].clone(), st["builtinTheme"].clone(), st["scheme"].clone()),
        (json!("nocturne"), json!(true), json!("dark"))
    );
    // A dark theme is the dark scheme's: the light one stays the default.
    let list = t.run("appearance.listThemes", &json!({})).unwrap();
    assert_eq!(
        (list["dark"].clone(), list["light"].clone()),
        (json!({"name": "nocturne", "builtin": true}), json!({"name": "default", "builtin": true}))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings are data: every setting names a command, and every value it offers is
/// accepted by that command; the formatting bar's setting is saved in the vault.
#[test]
fn every_setting_is_a_command_that_accepts_its_values() {
    let (dir, mut s) = temp_vault("settings");
    let desc = s.run("workspace.openSettings", &json!({})).unwrap();
    let mut count = 0;
    for sec in desc["sections"].as_array().unwrap() {
        for set in sec["settings"].as_array().unwrap() {
            if set["kind"] == json!("hotkeys") {
                continue;
            }
            if set["kind"] == json!("actions") {
                for action in set["actions"].as_array().unwrap().iter().filter(|a| a["enabled"] != json!(false)) {
                    s.run(action["command"].as_str().unwrap(), &json!({})).unwrap();
                    count += 1;
                }
                continue;
            }
            let cmd = set["command"].as_str().unwrap();
            assert!(s.registry().get(cmd).is_some(), "{cmd}");
            let param = set["param"].as_str().unwrap_or("");
            let tries: Vec<serde_json::Value> = match set["kind"].as_str().unwrap() {
                "toggle" => vec![json!({ param: false }), json!({ param: true })],
                "choice" => set["options"].as_array().unwrap().iter().map(|o| o["params"].clone()).collect(),
                "color" => vec![json!({ param: "#aa3355" }), json!({})],
                "number" if set["reset"] == json!(true) => {
                    vec![json!({ param: set["max"] }), json!({ param: set["min"] }), json!({})]
                }
                "number" => vec![json!({ param: set["max"] }), json!({ param: set["min"] })],
                // A folder takes a path; a note's name can't.
                "text" if param == "name" => vec![json!({ param: "Idée" }), json!({ param: "" })],
                // The settings folder is a name starting with a dot.
                "text" if param == "folder" && set["id"] == json!("configFolder") => {
                    vec![json!({ param: ".pyrite-test" }), json!({ param: "" })]
                }
                "text" => vec![json!({ param: "Notes/Sub" }), json!({ param: "" })],
                "lines" => vec![json!({ param: ["Archive/", "/\\.tmp$/"] }), json!({ param: [] })],
                // A list of commands takes one of its choices more, then what it was.
                // A list of commands takes one of its choices more (or one less, full), then
                // what it was.
                // One command (the quick action): another, then the one it was.
                "commands" if set["single"] == json!(true) => {
                    vec![json!({ param: set["choices"][0]["id"] }), json!({ param: set["value"][0] })]
                }
                "commands" => {
                    let mut other = set["value"].as_array().unwrap().clone();
                    match set["choices"].as_array().unwrap().first() {
                        Some(choice) => other.push(choice["id"].clone()),
                        None => drop(other.pop()),
                    }
                    vec![json!({ param: other }), json!({ param: set["value"] })]
                }
                // A role's fonts: one of its choices more, then what it was.
                "fonts" => {
                    let mut other = set["value"].as_array().unwrap().clone();
                    other.push(set["choices"][0].clone());
                    vec![json!({ param: other }), json!({ param: set["value"] })]
                }
                k => panic!("unknown kind {k}"),
            };
            for mut t in tries {
                // A setting's own parameters go along, as the window sends them.
                if let (Some(o), Some(more)) = (t.as_object_mut(), set["params"].as_object()) {
                    o.extend(more.clone());
                }
                s.run(cmd, &t).unwrap_or_else(|e| panic!("{cmd} {t}: {e}"));
                count += 1;
            }
        }
    }
    assert!(count >= 10);
    // The formatting bar: under the note, saved, restored when the vault opens again; hidden
    // and shown again, it stays under the note.
    s.run("appearance.setFormatBar", &json!({"position": "bottom"})).unwrap();
    assert!(s.appearance.format_bar && s.appearance.format_bar_bottom);
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(t.appearance.format_bar_bottom);
    let desc = t.run("workspace.openSettings", &json!({})).unwrap();
    let editor = desc["sections"].as_array().unwrap().iter().find(|s| s["id"] == "editor").unwrap();
    let bar = editor["settings"].as_array().unwrap().iter().find(|s| s["id"] == "formatBar").unwrap();
    assert_eq!(bar["value"], json!("bottom"));
    t.run("appearance.setFormatBar", &json!({"position": "hidden"})).unwrap();
    assert!(!t.appearance.format_bar);
    let r = t.run("appearance.toggleFormatBar", &json!({})).unwrap();
    assert!(t.appearance.format_bar && t.appearance.format_bar_bottom, "{r}");
    // The options of files and templates too.
    s.run("files.setNewNoteFolder", &json!({"folder": "/Inbox/"})).unwrap();
    s.run("files.setUpdateLinks", &json!({"value": false})).unwrap();
    s.run("templates.setDateFormat", &json!({"format": "DD/MM/YYYY"})).unwrap();
    assert!(s.run("files.setNewNoteFolder", &json!({"folder": "../out"})).is_err());
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.options.new_note_folder, "Inbox");
    assert_eq!(t.options.new_note_location, crate::options::NewNoteLocation::Folder);
    assert!(!t.options.update_links);
    assert_eq!(t.options.date_format, "DD/MM/YYYY");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Default location for new notes": New Note and links to missing notes create their note
/// in the vault's root, the open note's folder, or a chosen folder (created if needed).
#[test]
fn new_notes_go_where_the_setting_says() {
    let (dir, mut s) = temp_vault("newnotes-location");
    std::fs::create_dir_all(dir.join("projects/deep")).unwrap();
    std::fs::write(dir.join("projects/plan.md"), "see [[Missing]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "projects/plan.md"})).unwrap();

    s.run("files.setNewNoteLocation", &json!({"location": "current"})).unwrap();
    let r = s.run("file.new", &json!({})).unwrap();
    assert_eq!(r["created"], json!("projects/Untitled.md"));

    s.run("files.setNewNoteFolder", &json!({"folder": "Inbox"})).unwrap();
    let r = s.run("file.new", &json!({})).unwrap();
    assert_eq!(r["created"], json!("Inbox/Untitled.md"));
    let r = s.run("file.new", &json!({"folder": ""})).unwrap();
    assert_eq!(r["created"], json!("Untitled.md"), "an explicit folder wins");

    s.run("file.open", &json!({"path": "projects/plan.md"})).unwrap();
    s.run("link.followLink", &json!({"target": "Missing"})).unwrap();
    assert!(dir.join("Inbox/Missing.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Renaming the open note marks it modified »: renaming is no edit of the text
/// (no modified mark, no undo step), and undoing an earlier edit keeps the new name.
#[test]
fn renaming_the_open_note_is_not_an_edit() {
    let (dir, mut s) = temp_vault("rename-clean");
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.rename", &json!({"to": "B.md"})).unwrap();
    assert_eq!(s.tab.doc.title, "B");
    assert!(!s.tab.dirty);
    assert!(!s.can_undo(), "{:?}", s.undo_labels());
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("file.rename", &json!({"to": "C.md"})).unwrap();
    assert_eq!(s.undo_labels().len(), 1, "{:?}", s.undo_labels());
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.title, "C");
    assert_eq!(s.tab.doc.plain_text(), "# A");
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.title, "C");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Insert Template: the template folder's notes are listed; one is inserted at the caret with
/// its placeholders filled, and its properties join the note's (the note's own win).
#[test]
fn a_template_is_inserted_with_its_placeholders_filled() {
    let (dir, mut s) = temp_vault("template");
    std::fs::create_dir_all(dir.join("Templates/work")).unwrap();
    std::fs::write(
        dir.join("Templates/Meeting.md"),
        "---\ntags: meeting\nstatus: draft\n---\n# {{title}} — {{date:dddd D MMMM}}\nAt {{time}}, {{date}}. {{unknown}} {{\n",
    )
    .unwrap();
    std::fs::write(dir.join("Templates/work/Weekly.md"), "week {{date:YYYY-[W]MM}}\n").unwrap();
    std::fs::write(dir.join("Plan.md"), "---\nstatus: done\n---\nintro\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(matches!(s.run("tools.insertTemplate", &json!({})), Err(crate::CmdError::Disabled(_))));
    s.run("templates.setFolder", &json!({"folder": "Templates"})).unwrap();
    assert_eq!(s.run("tools.insertTemplate", &json!({})).unwrap()["templates"], json!(["Meeting", "work/Weekly"]));

    s.run("file.open", &json!({"path": "Plan.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.enter", &json!({})).unwrap();
    let r = s.run("tools.insertTemplate", &json!({"name": "Meeting", "now": "2026-10-21T09:05"})).unwrap();
    assert_eq!(r["properties"], json!(["tags"]));
    assert_eq!(s.tab.doc.plain_text(), "intro\n# Plan — Wednesday 21 October\nAt 09:05, 2026-10-21. {{unknown}} {{");
    s.run("file.save", &json!({})).unwrap();
    let saved = std::fs::read_to_string(dir.join("Plan.md")).unwrap();
    assert!(saved.starts_with("---\nstatus: done\ntags: meeting\n---\n"), "{saved}");
    // One undo step takes it all back.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "intro\n");
    assert!(s.run("tools.insertTemplate", &json!({"name": "../Plan"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Options on the nodes »: Copy path (three ways) and Move file to a folder.
#[test]
fn notes_paths_are_copied_and_notes_moved_into_folders() {
    let (dir, mut s) = temp_vault("copypath");
    std::fs::write(dir.join("notes/Été 2.md"), "x").unwrap();
    std::fs::write(dir.join("A.md"), "[[Été 2]]").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let vault = dir.file_name().unwrap().to_str().unwrap().to_string();
    let url = s.run("file.copyUrl", &json!({"path": "notes/Été 2.md"})).unwrap();
    assert_eq!(url["text"], json!(format!("pyrite://open?vault={vault}&file=notes%2F%C3%89t%C3%A9%202")));
    assert_eq!(s.clipboard, url["text"].as_str().unwrap());
    assert_eq!(s.run("file.copyPath", &json!({"path": "notes/Été 2.md"})).unwrap()["text"], json!("notes/Été 2.md"));
    let sys = s.run("file.copySystemPath", &json!({"path": "notes/Été 2.md"})).unwrap();
    assert!(std::path::Path::new(sys["text"].as_str().unwrap()).is_absolute());
    assert!(s.run("file.copyPath", &json!({})).is_err(), "no note open, no path");
    assert_eq!(s.run("vault.folders", &json!({})).unwrap()["folders"], json!(["", "notes"]));
    s.run("vault.moveFile", &json!({"from": "notes/Été 2.md", "folder": ""})).unwrap();
    assert!(dir.join("Été 2.md").exists());
    assert!(s.run("vault.moveFile", &json!({"from": "Été 2.md", "folder": ""})).is_err());
    s.run("vault.moveFile", &json!({"from": "A.md", "folder": "notes"})).unwrap();
    assert!(dir.join("notes/A.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Attachments: a file added goes to the attachments folder (Settings › Files and links) under
/// a free name and is embedded at the caret; embeds resolve by path, from the note's folder, or
/// by name anywhere in the vault.
#[test]
fn attachments_are_added_and_embeds_resolve() {
    let (dir, mut s) = temp_vault("attach");
    let outside = std::env::temp_dir().join(format!("pyrite-attach-src-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("Photo one.png"), b"\x89PNG fake").unwrap();
    std::fs::write(dir.join("notes/A.md"), "x").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("files.setAttachmentFolder", &json!({"folder": "assets"})).unwrap();
    let src = outside.join("Photo one.png");
    let r = s.run("file.addAttachment", &json!({"source": src})).unwrap();
    assert_eq!(r["embed"], json!("![[Photo one.png]]"));
    assert!(dir.join("assets/Photo one.png").exists());
    assert_eq!(s.tab.doc.plain_text(), "![[Photo one.png]]x");
    // Again: a free name.
    let r = s.run("file.addAttachment", &json!({"source": src, "insert": false})).unwrap();
    assert_eq!(r["path"], json!("assets/Photo one 1.png"));
    // Under the note's folder.
    s.run("files.setAttachmentFolder", &json!({"folder": "./img"})).unwrap();
    s.run("file.addAttachment", &json!({"source": src, "insert": false})).unwrap();
    assert!(dir.join("notes/img/Photo one.png").exists());
    let r = s.run("link.resolveEmbed", &json!({"target": "Photo one.png|300"})).unwrap();
    assert_eq!(r, json!({"kind": "image", "path": "assets/Photo one.png", "width": 300.0}));
    let r = s.run("link.resolveEmbed", &json!({"target": "img/Photo%20one.png"})).unwrap();
    assert_eq!(r["path"], json!("notes/img/Photo one.png"), "from the note's folder");
    assert_eq!(
        s.run("link.resolveEmbed", &json!({"target": "A#Intro"})).unwrap(),
        json!({"kind": "note", "path": "notes/A.md", "heading": "Intro"})
    );
    assert_eq!(
        s.run("link.resolveEmbed", &json!({"target": "../../etc/passwd.png"})).unwrap()["kind"],
        json!("missing")
    );
    assert!(s.run("files.setAttachmentFolder", &json!({"folder": "../out"})).is_err());
    // Obsidian 1.15.1's four choices: the subfolder keeps its name, Obsidian's by default.
    let mut place = |params: serde_json::Value| {
        let r = s.run("files.setAttachmentFolder", &params).unwrap();
        s.run("file.addAttachment", &json!({"source": src, "insert": false})).unwrap();
        (r, s.options.attachment_folder.clone())
    };
    let (r, saved) = place(json!({"location": "subfolder"}));
    assert_eq!((r["location"].clone(), r["folder"].clone(), saved), (json!("subfolder"), json!("img"), "./img".into()));
    place(json!({"location": "root"}));
    assert!(dir.join("Photo one.png").exists());
    place(json!({"location": "current"}));
    assert!(dir.join("notes/Photo one.png").exists());
    let (_, saved) = place(json!({"location": "subfolder"}));
    assert_eq!(saved, "./attachments");
    assert!(dir.join("notes/attachments/Photo one.png").exists());
    let (_, saved) = place(json!({"location": "folder", "folder": "media/"}));
    assert_eq!(saved, "media");
    assert!(dir.join("media/Photo one.png").exists());
    let r = s.run("files.setAttachmentFolder", &json!({"location": "folder"})).unwrap();
    assert!(r["folders"].is_array(), "which folder? {r}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

/// Export to PDF: next to the note by default, or where asked; the note is unchanged.
#[test]
fn notes_are_exported_to_pdf() {
    let (dir, mut s) = temp_vault("pdf");
    std::fs::write(dir.join("notes/Trip.md"), "# Trip\nSome **text**.").unwrap();
    s.run("file.open", &json!({"path": "notes/Trip.md"})).unwrap();
    let r = s.run("file.exportPdf", &json!({})).unwrap();
    assert_eq!(r["pages"], json!(1));
    let pdf = std::fs::read(dir.join("notes/Trip.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
    s.run("file.exportPdf", &json!({"path": "out/letter.pdf", "pageSize": "letter"})).unwrap();
    assert!(
        String::from_utf8_lossy(&std::fs::read(dir.join("out/letter.pdf")).unwrap())
            .contains("/MediaBox [0 0 612.00 792.00]")
    );
    assert!(s.run("file.exportPdf", &json!({"pageSize": "a0"})).is_err());
    assert!(!s.tab.dirty);
    // #13: on its side, without margins.
    s.run("file.exportPdf", &json!({"path": "out/wide.pdf", "landscape": true, "margins": "none"})).unwrap();
    let wide = String::from_utf8_lossy(&std::fs::read(dir.join("out/wide.pdf")).unwrap()).into_owned();
    assert!(wide.contains("/MediaBox [0 0 841.89 595.28]"), "A4 on its side");
    assert!(s.run("file.exportPdf", &json!({"margins": "huge"})).is_err());

    // #13: a picture embedded alone on its line is drawn (with its transparency); page numbers.
    let mut png = Vec::new();
    image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba([200, 30, 30, if x < 20 { 255 } else { 0 }]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(dir.join("notes/red.png"), &png).unwrap();
    std::fs::write(
        dir.join("notes/Pics.md"),
        "# Pics\n![[red.png|100]]\ntext ![[red.png]] inline\n![missing](nope.png)",
    )
    .unwrap();
    s.run("file.open", &json!({"path": "notes/Pics.md"})).unwrap();
    s.run("file.exportPdf", &json!({"pageNumbers": true})).unwrap();
    let pdf = String::from_utf8_lossy(&std::fs::read(dir.join("notes/Pics.pdf")).unwrap()).into_owned();
    assert_eq!(pdf.matches("/Subtype /Image").count(), 2, "the picture and its alpha");
    assert!(pdf.contains("/Width 40 /Height 20 /ColorSpace /DeviceRGB") && pdf.contains("/SMask"));
    assert!(pdf.contains("/XObject << /Im0"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name can't hold `/ \ : * ? " < > |` (as in Obsidian): `file.rename` refuses it and leaves
/// the note where it was; folders in `to` still move it.
#[test]
fn renaming_refuses_characters_a_name_cant_hold() {
    let (dir, mut s) = temp_vault("bad-names");
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    for bad in ["Plan: B.md", "Why?.md", "a|b.md", "notes/x*y.md"] {
        let e = s.run("file.rename", &json!({"to": bad})).unwrap_err();
        assert!(matches!(e, crate::CmdError::Params(_)), "{bad}: {e}");
    }
    assert!(dir.join("A.md").exists());
    s.run("file.rename", &json!({"to": "notes/Plan B.md"})).unwrap();
    assert!(dir.join("notes/Plan B.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › Files and links › Name of new notes: New Note names its file so (owner's
/// request, 2026-10); a name a file can't take is refused; "" goes back to "Untitled".
#[test]
fn new_notes_take_the_name_setting() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-notename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("files.setNewNoteName", &json!({"name": "Idée"})).unwrap();
    s.run("file.new", &json!({})).unwrap();
    s.run("file.new", &json!({})).unwrap();
    assert!(dir.join("Idée.md").exists() && dir.join("Idée 1.md").exists());
    assert!(s.run("files.setNewNoteName", &json!({"name": "a/b"})).is_err());
    assert!(s.run("files.setNewNoteName", &json!({"name": ".hidden"})).is_err());
    // Saved in the vault: it comes back.
    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.options.new_note_name, "Idée");
    t.run("files.setNewNoteName", &json!({"name": ""})).unwrap();
    assert_eq!(t.options.new_note_name, "Untitled");
    // Untitled is said in the interface's language, as Obsidian's (on this thread only).
    pyrite_i18n::set_language(pyrite_i18n::Lang::Fr);
    t.run("file.new", &json!({})).unwrap();
    pyrite_i18n::set_language(pyrite_i18n::Lang::En);
    assert!(dir.join("Sans titre.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The vault picker's field: a typed path completes to the subfolders that hold what follows
/// its last separator, those starting with it first; Tab writes `complete`, which lists the
/// next level (owner's request, 2026-10).
#[test]
fn folder_paths_complete_as_they_are_typed() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-complete-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["Notes", "notebook", "Projects/Pyrite", "My notes", ".hidden"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::create_dir_all(dir.join("Projects/Pyrite/.pyrite")).unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    let root = format!("{}/", dir.display());
    let names = |r: &serde_json::Value| -> Vec<String> {
        r["matches"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
    };
    let r = s.run("vault.completeFolder", &json!({"input": format!("{root}not")})).unwrap();
    assert_eq!(names(&r), ["notebook", "Notes", "My notes"], "starting with it first, case ignored");
    let sep = std::path::MAIN_SEPARATOR;
    assert_eq!(r["matches"][0]["complete"], json!(format!("{root}notebook{sep}")));
    let r = s.run("vault.completeFolder", &json!({"input": format!("{root}Projects/")})).unwrap();
    assert_eq!(names(&r), ["Pyrite"]);
    assert_eq!(r["matches"][0]["isVault"], json!(true));
    let r = s.run("vault.completeFolder", &json!({"input": root})).unwrap();
    assert_eq!(names(&r).len(), 4, "hidden folders are left out");
    let r = s.run("vault.completeFolder", &json!({"input": format!("{root}missing/x")})).unwrap();
    assert_eq!(r["dirExists"], json!(false));
    assert!(names(&r).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #5, the owner's choice (Zed's model): a scheme (light, dark or the system's) and a theme
/// for each. A theme goes to the schemes it is made for; a dark one chosen in light switches
/// to dark; switching back shows the light theme, untouched.
#[test]
fn each_scheme_has_its_theme() {
    let (dir, mut s) = temp_vault("scheme-themes");
    let state = |s: &mut Session| s.run("appearance.state", &json!({})).unwrap();
    let r = s.run("appearance.setTheme", &json!({"builtin": "nocturne"})).unwrap();
    assert_eq!((r["schemes"].clone(), r["scheme"].clone()), (json!(["dark"]), json!("dark")));
    s.run("appearance.setScheme", &json!({"scheme": "light"})).unwrap();
    let st = state(&mut s);
    assert_eq!((st["theme"].clone(), st["darkTheme"]["name"].clone()), (json!("default"), json!("nocturne")));
    // A theme for both schemes goes to both; asked for one, to that one only.
    let both = ":root { --accent: #ff0000 } .theme-dark { --background: #101010 }";
    let r = s.run("appearance.setTheme", &json!({"css": both, "name": "red"})).unwrap();
    assert_eq!(r["schemes"], json!(["light", "dark"]));
    s.run("appearance.setTheme", &json!({"builtin": "ember", "scheme": "dark"})).unwrap();
    let st = state(&mut s);
    assert_eq!((st["lightTheme"]["name"].clone(), st["darkTheme"]["name"].clone()), (json!("red"), json!("ember")));
    // Nothing for a scheme: refused. The default theme, for one scheme.
    assert!(s.run("appearance.setTheme", &json!({"builtin": "ember", "scheme": "light"})).is_err());
    s.run("appearance.setTheme", &json!({"scheme": "light"})).unwrap();
    assert_eq!(state(&mut s)["lightTheme"]["name"], json!("default"));
    // As the system is: the system's scheme, and its theme.
    s.run("appearance.setScheme", &json!({"scheme": "system"})).unwrap();
    let r = s.run("appearance.setSystemScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!((r["scheme"].clone(), r["shows"].clone()), (json!("system"), json!("dark")));
    assert_eq!(state(&mut s)["theme"], json!("ember"));
    s.run("appearance.setSystemScheme", &json!({"scheme": "light"})).unwrap();
    assert_eq!(state(&mut s)["shows"], json!("light"));
    // Following the system, a dark theme waits for the system to be dark.
    s.run("appearance.setTheme", &json!({"builtin": "nocturne"})).unwrap();
    assert_eq!((state(&mut s)["scheme"].clone(), state(&mut s)["shows"].clone()), (json!("system"), json!("light")));
    // Toggling leaves the system: the other scheme than the one shown.
    let r = s.run("appearance.toggleScheme", &json!({})).unwrap();
    assert_eq!((r["scheme"].clone(), r["shows"].clone()), (json!("dark"), json!("dark")));

    // All of it is the vault's.
    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let st = state(&mut t);
    assert_eq!(
        (st["scheme"].clone(), st["lightTheme"].clone(), st["darkTheme"].clone()),
        (json!("dark"), json!({"name": "default", "builtin": true}), json!({"name": "nocturne", "builtin": true}))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A vault's settings from before #5 name one theme: it goes to each scheme it is made for.
#[test]
fn a_single_theme_from_older_settings_goes_to_its_schemes() {
    for (theme, builtin, css, light, dark) in [
        ("nocturne", true, None, "default", "nocturne"),
        ("red", false, Some(":root { --accent: #ff0000 }"), "red", "red"),
    ] {
        let (dir, _) = temp_vault(&format!("old-theme-{theme}"));
        let settings = dir.join(".pyrite");
        std::fs::create_dir_all(settings.join("themes")).unwrap();
        if let Some(css) = css {
            std::fs::write(settings.join("themes").join(format!("{theme}.css")), css).unwrap();
        }
        let old = json!({"scheme": "dark", "theme": theme, "builtinTheme": builtin});
        std::fs::write(settings.join("appearance.json"), old.to_string()).unwrap();
        let mut s = Session::new(Document::new());
        s.access = crate::FileAccess::Unrestricted;
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        let st = s.run("appearance.state", &json!({})).unwrap();
        assert_eq!(
            (st["scheme"].clone(), st["lightTheme"]["name"].clone(), st["darkTheme"]["name"].clone()),
            (json!("dark"), json!(light), json!(dark)),
            "{theme}"
        );
        // Saved again in the new form only.
        s.run("appearance.setScheme", &json!({"scheme": "light"})).unwrap();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(settings.join("appearance.json")).unwrap()).unwrap();
        assert!(saved.get("theme").is_none() && saved["darkTheme"]["name"] == json!(dark), "{saved}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The snippets folder: its files are listed, turned on and off without being touched, and
/// come back on with the vault; editing a file outside is never overwritten.
#[test]
fn snippets_are_files_turned_on_and_off() {
    let (dir, mut s) = temp_vault("snippets");
    let folder = dir.join(".pyrite/snippets");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("wide.css"), "editor { max-width: none }").unwrap();
    std::fs::write(folder.join("notes.txt"), "not a snippet").unwrap();

    let listed = s.run("appearance.listSnippets", &json!({})).unwrap();
    assert_eq!(listed["snippets"], json!([{"name": "wide", "on": false}]));

    s.run("appearance.setSnippet", &json!({"name": "wide", "value": true})).unwrap();
    assert_eq!(s.appearance.snippets.len(), 1);
    // Twice is the same as once.
    s.run("appearance.setSnippet", &json!({"name": "wide", "value": true})).unwrap();
    assert_eq!(s.appearance.snippets.len(), 1);

    // Edited outside, then any setting saved: the file stays as the user left it.
    std::fs::write(folder.join("wide.css"), "editor { max-width: 90% }").unwrap();
    s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("wide.css")).unwrap(), "editor { max-width: 90% }");

    // Reloading reads it again.
    s.run("appearance.reloadSnippets", &json!({})).unwrap();
    assert!(s.appearance.snippets[0].css.contains("90%"));

    // It stays on with the vault, and off once turned off: its file stays.
    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.appearance.snippet_list(), vec![("wide".to_string(), true)]);
    t.run("appearance.setSnippet", &json!({"name": "wide", "value": false})).unwrap();
    assert_eq!(t.appearance.snippet_list(), vec![("wide".to_string(), false)]);
    assert!(folder.join("wide.css").exists());

    // A snippet whose file went away turns off when reloading, and says so.
    s.run("appearance.reloadSnippets", &json!({})).unwrap();
    std::fs::remove_file(folder.join("wide.css")).unwrap();
    let r = s.run("appearance.reloadSnippets", &json!({})).unwrap();
    assert_eq!(r["problems"].as_array().unwrap().len(), 1);
    assert!(s.appearance.snippets.is_empty());

    // Names can't leave the folder.
    let e = s.run("appearance.setSnippet", &json!({"name": "../../secret", "value": true}));
    assert!(e.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_settings_file_pyrite_cant_read_is_kept_aside_not_overwritten() {
    let (dir, mut s) = temp_vault("unreadable-settings");
    let file = dir.join(".pyrite/options.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // The user's own file, with a typo: Pyrite opens the vault with the defaults and says so.
    let mine = "{\"updateLinks\": false,\n \"newNoteFolder\": \"Inbox\",}";
    std::fs::write(&file, mine).unwrap();
    let r = s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(r["options"]["problems"].as_array().map(Vec::len), Some(1), "{r}");
    // A setting changed: saved, and the user's file kept beside it, whole.
    let r = s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
    assert_eq!(r["settings"]["saved"], json!(true), "{r}");
    assert_eq!(std::fs::read_to_string(dir.join(".pyrite/options.unreadable.json")).unwrap(), mine);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["updateLinks"], json!(true));
}

/// A settings file the system won't let Pyrite read (Android, a vault in the device's storage
/// without the access to all files) is the user's all the same: never set aside, never
/// overwritten; the change isn't saved.
#[cfg(unix)]
#[test]
fn a_settings_file_the_system_denies_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, mut s) = temp_vault("denied-settings");
    let file = dir.join(".pyrite/options.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mine = "{\"updateLinks\": false}";
    std::fs::write(&file, mine).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Run as root, nothing is denied: nothing to see.
    if std::fs::read(&file).is_err() {
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        let r = s.run("files.setUpdateLinks", &json!({"value": true})).unwrap();
        assert_ne!(r["settings"]["saved"], json!(true), "{r}");
        assert!(!dir.join(".pyrite/options.unreadable.json").exists());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), mine);
    }
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Daily notes' settings (Obsidian's Daily notes plugin): their folder, a format that makes
/// folders, a template filled the first time; the previous and next daily notes are the
/// nearest that exist; a note that isn't one goes from today.
#[test]
fn daily_notes_follow_their_settings_and_go_from_day_to_day() {
    let (dir, mut s) = temp_vault("daily-settings");
    std::fs::create_dir_all(dir.join("Templates")).unwrap();
    std::fs::write(dir.join("Templates/Day.md"), "# {{title}}\n{{date:dddd}}\n").unwrap();
    let r = s
        .run(
            "tools.setDailyNote",
            &json!({"folder": "Journal/", "format": "YYYY/MM/YYYY-MM-DD", "template": "Templates/Day.md"}),
        )
        .unwrap();
    assert_eq!((r["folder"].as_str(), r["template"].as_str()), (Some("Journal"), Some("Templates/Day")));
    let r = s.run("tools.setUniqueNote", &json!({"format": " "})).unwrap();
    assert_eq!(r["format"], "YYYYMMDDHHmm", "emptied: the default");
    let r = s.run("tools.openDailyNote", &json!({"date": "2026-11-20"})).unwrap();
    assert_eq!(r["note"], "Journal/2026/11/2026-11-20.md");
    assert_eq!(std::fs::read_to_string(dir.join("Journal/2026/11/2026-11-20.md")).unwrap(), "# 2026-11-20\nFriday\n");
    for d in ["2026-11-02", "2026-12-25"] {
        s.run("tools.openDailyNote", &json!({"date": d})).unwrap();
    }
    std::fs::write(dir.join("Journal/2026/11/notes.md"), "not a day").unwrap();
    s.run("tools.openDailyNote", &json!({"date": "2026-11-20"})).unwrap();
    let name = |s: &Session| s.tab.path.as_ref().unwrap().file_name().unwrap().to_str().unwrap().to_string();
    s.run("tools.previousDailyNote", &json!({})).unwrap();
    assert_eq!(name(&s), "2026-11-02.md");
    assert!(s.run("tools.previousDailyNote", &json!({})).is_err(), "none earlier");
    s.run("tools.nextDailyNote", &json!({})).unwrap();
    s.run("tools.nextDailyNote", &json!({})).unwrap();
    assert_eq!(name(&s), "2026-12-25.md");
    assert!(s.run("tools.setDailyNote", &json!({"template": "Nowhere"})).is_ok());
    assert!(s.run("tools.openDailyNote", &json!({"date": "2027-01-01"})).is_err(), "a template that isn't there");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Unique notes (the Unique note creator): named by the time in their folder, ` 1` when the
/// name is taken, from their template; a link to a new one at the caret leaves the note open;
/// the date and time at the caret in the templates' formats.
#[test]
fn unique_notes_and_the_date_at_the_caret() {
    let (dir, mut s) = temp_vault("unique");
    s.run("tools.setUniqueNote", &json!({"folder": "Inbox"})).unwrap();
    let r = s.run("tools.newUniqueNote", &json!({"now": "2026-11-20T21:30"})).unwrap();
    assert_eq!(r["note"], "Inbox/202611202130.md");
    let r = s.run("tools.newUniqueNote", &json!({"now": "2026-11-20T21:30"})).unwrap();
    assert_eq!(r["note"], "Inbox/202611202130 1.md");
    std::fs::write(dir.join("notes/A.md"), "see ").unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let r = s.run("tools.insertUniqueLink", &json!({"now": "2026-11-21T08:00"})).unwrap();
    assert_eq!(r["note"], "Inbox/202611210800.md");
    assert_eq!(s.tab.doc.plain_text(), "see [[202611210800]]");
    assert!(dir.join("Inbox/202611210800.md").exists());
    s.run("templates.setDateFormat", &json!({"format": "DD/MM/YYYY"})).unwrap();
    s.run("tools.insertDate", &json!({"now": "2026-11-20T21:30"})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    s.run("tools.insertTime", &json!({"now": "2026-11-20T21:30"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "see [[202611210800]]20/11/2026 21:30");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A property deleted everywhere leaves every note that had it, the open one in its tab (to
/// save as any edit), the others in their files, each with a snapshot of its former text; the
/// notes without it aren't touched.
#[test]
fn a_property_is_deleted_from_every_note() {
    let (dir, mut s) = temp_vault("propsall");
    std::fs::write(dir.join("A.md"), "---\nstatus: draft\nauthor: me\n---\nA").unwrap();
    std::fs::write(dir.join("B.md"), "---\nstatus: done\n---\nB").unwrap();
    std::fs::write(dir.join("C.md"), "---\nauthor: you\n---\nC").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.snapshots = Some(dir.join(".snapshots"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let r = s.run("props.deleteEverywhere", &json!({"key": "status"})).unwrap();
    assert_eq!((r["notes"].clone(), r["removed"].clone()), (json!(2), json!(2)), "{r}");
    assert!(!s.tab.doc.frontmatter.contains_key("status") && s.tab.doc.frontmatter.contains_key("author"));
    assert!(s.tab.dirty, "the open note is saved as any edit");
    let b = std::fs::read_to_string(dir.join("B.md")).unwrap();
    assert!(!b.contains("status"), "{b}");
    assert_eq!(std::fs::read_to_string(dir.join("C.md")).unwrap(), "---\nauthor: you\n---\nC");
    let b_file = s.vault_root.clone().unwrap().join("B.md");
    let snaps = crate::recovery::list(&s, &b_file);
    assert_eq!(crate::recovery::read(&s, &b_file, snaps[0].id).unwrap(), "---\nstatus: done\n---\nB");
    assert!(s.run("props.deleteEverywhere", &json!({"key": "nowhere"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Delete attachments with the note (Obsidian 1.15.1: ask every time, always, never): the
/// pictures a deleted note embeds go with it, unless another note names them. Asking is the
/// window's: the note goes, its attachments are answered for the question.
#[test]
fn a_notes_own_attachments_go_with_it() {
    let (dir, mut s) = temp_vault("ownattach");
    std::fs::create_dir_all(dir.join("img")).unwrap();
    for f in ["img/mine.png", "img/shared.png", "img/kept.png", "img/never.png"] {
        std::fs::write(dir.join(f), b"png").unwrap();
    }
    std::fs::write(dir.join("Note.md"), "![[mine.png]] ![[shared.png]]").unwrap();
    std::fs::write(dir.join("Other.md"), "![[shared.png]]").unwrap();
    std::fs::write(dir.join("Third.md"), "![[kept.png]]").unwrap();
    std::fs::write(dir.join("Fourth.md"), "![[never.png]]").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    // Ask (the default): the note goes, its attachment stays, named.
    let r = s.run("file.delete", &json!({"path": "Third.md"})).unwrap();
    assert_eq!(r["attachmentsLeft"], json!(["img/kept.png"]), "{r}");
    assert!(dir.join("img/kept.png").exists(), "asking deletes nothing");
    s.run("files.setDeleteAttachments", &json!({"value": "never"})).unwrap();
    let r = s.run("file.delete", &json!({"path": "Fourth.md"})).unwrap();
    assert!(r.get("attachmentsLeft").is_none() && dir.join("img/never.png").exists(), "{r}");
    s.run("files.setDeleteAttachments", &json!({"value": "always"})).unwrap();
    let r = s.run("file.delete", &json!({"path": "Note.md"})).unwrap();
    assert_eq!(r["attachments"].as_array().map(Vec::len), Some(1), "{r}");
    assert!(!dir.join("img/mine.png").exists() && dir.join(".trash/mine.png").exists(), "to the trash");
    assert!(dir.join("img/shared.png").exists(), "another note names it");
    assert!(s.run("files.setDeleteAttachments", &json!({"value": true})).is_err(), "a choice, not a switch");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The daily notes' format chosen among common ones, each shown with the name it gives that
/// day; a format of one's own is offered first, as it is.
#[test]
fn the_daily_format_is_picked_from_examples() {
    let (dir, mut s) = temp_vault("daily-format");
    let r = s.run("tools.pickDailyFormat", &json!({"now": "2026-11-21"})).unwrap();
    let (formats, labels) = (r["formats"].as_array().unwrap(), r["labels"].as_array().unwrap());
    assert_eq!(formats.len(), labels.len());
    assert_eq!(formats[0], json!("YYYY-MM-DD"));
    assert_eq!(labels[0], json!("YYYY-MM-DD — 2026-11-21"));
    assert!(labels.contains(&json!("YYYY/MM/YYYY-MM-DD — 2026/11/2026-11-21")));
    s.run("tools.pickDailyFormat", &json!({"format": "DD-MM-YYYY"})).unwrap();
    assert_eq!(s.options.daily_format, "DD-MM-YYYY");
    s.run("tools.setDailyNote", &json!({"format": "YY.MM.DD"})).unwrap();
    let r = s.run("tools.pickDailyFormat", &json!({"now": "2026-11-21"})).unwrap();
    assert_eq!((r["formats"][0].clone(), r["labels"][0].clone()), (json!("YY.MM.DD"), json!("YY.MM.DD — 26.11.21")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The format converter: the conversions offered, then one across the vault; the open note
/// changes in its tab, the others in their files; code stays; a note without any is untouched.
/// (File Recovery's snapshot first: `rewrite::each_note`, tested with Replace in Vault.)
#[test]
fn older_formats_are_converted_across_the_vault() {
    let (dir, mut s) = super::temp_vault("convert-formats");
    std::fs::write(dir.join("roam.md"), "- {{[[TODO]]}} call ^^Ann^^\n\n```\n^^code^^\n```\n").unwrap();
    std::fs::write(dir.join("notes/bear.md"), "a ::bear:: note, #[[Big Idea]]\n").unwrap();
    std::fs::write(dir.join("plain.md"), "nothing here\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "roam.md"})).unwrap();
    let offered = s.run("tools.convertFormats", &json!({})).unwrap();
    assert_eq!(offered["conversions"][0], "all");
    assert_eq!(offered["labels"].as_array().map(Vec::len), offered["conversions"].as_array().map(Vec::len));
    assert!(s.run("tools.convertFormats", &json!({"conversion": "wiki"})).is_err());
    let r = s.run("tools.convertFormats", &json!({"conversion": "roamHighlights"})).unwrap();
    assert_eq!((r["notes"].as_u64(), r["changes"].as_u64()), (Some(1), Some(1)), "{r}");
    let r = s.run("tools.convertFormats", &json!({"conversion": "all"})).unwrap();
    assert_eq!((r["notes"].as_u64(), r["changes"].as_u64()), (Some(2), Some(3)), "{r}");
    assert_eq!(s.tab.doc.block(0).map(|b| b.text.as_str()), Some("- [ ] call ==Ann=="));
    assert!(s.tab.dirty, "the open note changed in its tab, to be saved");
    assert_eq!(s.tab.doc.block(3).map(|b| b.text.as_str()), Some("^^code^^"));
    let bear = std::fs::read_to_string(dir.join("notes/bear.md")).unwrap();
    assert_eq!(bear, "a ==bear== note, [[Big Idea]]\n");
    assert_eq!(std::fs::read_to_string(dir.join("plain.md")).unwrap(), "nothing here\n");
}

/// Obsidian's Open Sandbox Vault: a vault of sample notes to try things in. Pyrite's lives in
/// the user's cache folder and opens as a temporary vault; its notes come back when missing,
/// all of them with `reset`, and what the user added stays.
#[test]
fn the_sandbox_vault_opens_with_its_sample_notes() {
    let cache = std::env::temp_dir().join(format!("pyrite-behavior-sandbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    let dir = cache.join("sandbox");
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    assert!(s.run("vault.openSandbox", &json!({})).is_err(), "a session without a cache folder has none");
    s.sandbox = Some(dir.clone());
    s.recent_vaults = Some(cache.join("vaults.json"));
    let r = s.run("vault.openSandbox", &json!({})).unwrap();
    assert_eq!(r["temporary"], json!(true));
    assert_eq!(r["written"].as_array().map(Vec::len), Some(crate::sample::SANDBOX.len()));
    assert!(!cache.join("vaults.json").exists(), "not among the recent vaults");
    assert!(!dir.join(".pyrite").exists(), "no settings written");
    // Its notes link to each other.
    let b = s.run("link.showBacklinks", &json!({"path": "Writing.md"})).unwrap();
    assert!(b.to_string().contains("Start here"), "{b}");
    // Edited, deleted, added: a note that is missing comes back, the others stay as they are.
    std::fs::write(dir.join("Tasks.md"), "mine").unwrap();
    std::fs::remove_file(dir.join("Writing.md")).unwrap();
    std::fs::write(dir.join("Mine.md"), "kept").unwrap();
    let r = s.run("vault.openSandbox", &json!({})).unwrap();
    assert_eq!(r["written"], json!(["Writing.md"]));
    assert_eq!(std::fs::read_to_string(dir.join("Tasks.md")).unwrap(), "mine");
    // Reset: every sample note as it first was; the user's own files stay.
    s.run("vault.openSandbox", &json!({"reset": true})).unwrap();
    assert!(std::fs::read_to_string(dir.join("Tasks.md")).unwrap().starts_with("- [x] Open the sandbox"));
    assert_eq!(std::fs::read_to_string(dir.join("Mine.md")).unwrap(), "kept");
    let _ = std::fs::remove_dir_all(&cache);
}

/// Obsidian's Settings › Appearance › Show ribbon, and its menu of buttons: hidden, a button
/// left out and put back at its place, the order chosen; saved with the vault.
#[test]
fn the_ribbon_is_shown_hidden_and_its_buttons_chosen() {
    let (dir, mut s) = temp_vault("ribbon");
    let r = s.run("appearance.setRibbon", &json!({})).unwrap();
    assert_eq!(r["visible"], json!(true));
    // At first, the buttons that aren't a plugin's own (those come with their plugin, M41).
    assert_eq!(r["items"].as_array().map(Vec::len), Some(8));
    assert!(r["all"].as_array().unwrap().contains(&json!("slides.start")));
    s.run("appearance.setRibbon", &json!({"button": "edit.undo", "shown": false})).unwrap();
    s.run("appearance.setRibbon", &json!({"button": "file.new", "shown": false})).unwrap();
    assert_eq!(s.appearance.ribbon_items.first().map(String::as_str), Some("edit.redo"));
    // Shown again: back before the buttons that came after it.
    s.run("appearance.setRibbon", &json!({"button": "edit.undo", "shown": true})).unwrap();
    assert_eq!(s.appearance.ribbon_items[..2], ["edit.undo", "edit.redo"]);
    // An order of one's own; a button named twice counts once; an unknown one is refused.
    let r = s.run("appearance.setRibbon", &json!({"items": ["graph.open", "file.new", "graph.open"]})).unwrap();
    assert_eq!(r["items"], json!(["graph.open", "file.new"]));
    assert!(s.run("appearance.setRibbon", &json!({"items": ["file.delete"]})).is_err());
    assert!(s.run("appearance.setRibbon", &json!({"button": "nope"})).is_err());
    s.run("appearance.setRibbon", &json!({"visible": false})).unwrap();
    // Saved with the vault, and in the settings window.
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(!t.appearance.ribbon);
    assert_eq!(t.appearance.ribbon_items, ["graph.open", "file.new"]);
    let desc = t.run("workspace.openSettings", &json!({})).unwrap();
    // An ordered list, the others to add.
    let section = desc["sections"].as_array().unwrap().iter().find(|s| s["id"] == "toolbars").unwrap();
    let list = section["settings"].as_array().unwrap().iter().find(|s| s["id"] == "ribbonButtons").unwrap();
    assert_eq!(list["kind"], json!("commands"));
    assert_eq!(list["value"], json!(["graph.open", "file.new"]));
    assert_eq!(list["items"][0]["label"], json!("Open Graph"));
    assert_eq!(list["choices"].as_array().unwrap().len(), crate::appearance::RIBBON.len() - 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The phone's toolbar and the palette's pinned commands (#35, M4, M15), as Obsidian's: ordered
/// lists of commands, saved with the vault; the toolbar takes the commands a tap runs. The quick
/// action (M3) is one command.
#[test]
fn the_mobile_toolbar_pinned_commands_and_quick_action_are_commands_to_choose() {
    let (dir, mut s) = temp_vault("command-lists");
    let r = s.run("appearance.setMobileToolbar", &json!({})).unwrap();
    assert_eq!(r["items"], json!(crate::appearance::MOBILE_TOOLBAR));
    let all = r["all"].as_array().unwrap();
    let misfits: Vec<_> = crate::appearance::MOBILE_TOOLBAR.iter().filter(|id| !all.contains(&json!(id))).collect();
    assert!(misfits.is_empty(), "the first ones fit: {misfits:?}");
    // A command the palette doesn't offer (one reached through another).
    let hidden = s.registry().all().iter().find(|c| !c.palette).unwrap().id;
    assert!(!all.contains(&json!(hidden)));
    let r =
        s.run("appearance.setMobileToolbar", &json!({"items": ["format.bold", "edit.undo", "format.bold"]})).unwrap();
    assert_eq!(r["items"], json!(["format.bold", "edit.undo"]));
    assert!(s.run("appearance.setMobileToolbar", &json!({"items": ["nope"]})).is_err());
    assert!(s.run("appearance.setMobileToolbar", &json!({"items": [hidden]})).is_err());
    assert_eq!(s.run("workspace.setPinnedCommands", &json!({})).unwrap()["items"], json!([]));
    s.run("workspace.setPinnedCommands", &json!({"items": ["graph.open", "file.new"]})).unwrap();
    assert!(s.run("workspace.setPinnedCommands", &json!({"items": [hidden]})).is_err());
    // The quick action: the palette at first, any command a tap runs.
    assert_eq!(s.run("appearance.setQuickAction", &json!({})).unwrap()["command"], json!("workspace.commandPalette"));
    s.run("appearance.setQuickAction", &json!({"command": "nav.quickSwitcher"})).unwrap();
    assert!(s.run("appearance.setQuickAction", &json!({"command": hidden})).is_err());
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.appearance.quick_action, "nav.quickSwitcher");
    assert_eq!(t.appearance.toolbar_items, ["format.bold", "edit.undo"]);
    assert_eq!(t.appearance.pinned_commands, ["graph.open", "file.new"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The phone's ≡ (#35, M2): its quick access item is one of the ribbon's commands, or none (the
/// menu opens), saved with the vault.
#[test]
fn the_ribbon_menus_quick_access_item_is_a_ribbon_command_or_none() {
    let (dir, mut s) = temp_vault("quick-access");
    assert_eq!(s.run("appearance.setRibbonQuickAccess", &json!({})).unwrap()["command"], json!(""));
    s.run("appearance.setRibbonQuickAccess", &json!({"command": "graph.open"})).unwrap();
    assert!(s.run("appearance.setRibbonQuickAccess", &json!({"command": "format.bold"})).is_err(), "not the ribbon's");
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.appearance.ribbon_quick_access, "graph.open");
    t.run("appearance.setRibbonQuickAccess", &json!({"command": ""})).unwrap();
    assert_eq!(t.appearance.ribbon_quick_access, "");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file's copy (#35, M11, as Obsidian's Make a copy): beside it, numbered, indexed; the open
/// note's unsaved text goes along. Its dates, for its menu.
#[test]
fn a_file_is_copied_beside_itself() {
    let (dir, mut s) = temp_vault("duplicate");
    std::fs::write(dir.join("Plan.md"), "see [[Other]]\n").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let r = s.run("file.duplicate", &json!({"path": "Plan.md"})).unwrap();
    assert_eq!(r["path"], json!("Plan 1.md"));
    assert_eq!(std::fs::read_to_string(dir.join("Plan 1.md")).unwrap(), "see [[Other]]\n");
    assert_eq!(s.run("file.duplicate", &json!({"path": "Plan.md"})).unwrap()["path"], json!("Plan 2.md"));
    s.run("file.open", &json!({"path": "Plan.md"})).unwrap();
    s.run("text.insert", &json!({"text": "new "})).unwrap();
    assert_eq!(s.run("file.duplicate", &json!({})).unwrap()["path"], json!("Plan 3.md"));
    assert!(std::fs::read_to_string(dir.join("Plan 3.md")).unwrap().contains("new "));
    let copy = pyrite_model::VaultPath::new("Plan 1.md").unwrap();
    assert_eq!(s.graph.outgoing_links(&copy).len(), 1, "indexed");
    let (modified, created) = crate::cmd::file::dates(&s, "Plan 1.md").unwrap();
    assert!(modified > 1_700_000_000 && created <= modified, "{modified} {created}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian's Open a File from Outside the Vault: a note anywhere on the computer opens in a
/// tab of its own and saves where it is; it stays out of the vault's index.
#[test]
fn a_file_from_outside_the_vault_opens_in_a_tab() {
    let (dir, mut s) = temp_vault("outside");
    let elsewhere = dir.with_extension("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("Letter.md"), "Dear [[A]]").unwrap();
    std::fs::write(dir.join("A.md"), "a").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert!(s.run("file.openOutside", &json!({})).is_err(), "an agent gives the path");
    let letter = elsewhere.join("Letter.md");
    let r = s.run("file.openOutside", &json!({"path": letter.to_str().unwrap()})).unwrap();
    assert_eq!(r["outside"], json!(true));
    assert_eq!(s.tab_count(), 2, "in a tab of its own");
    s.run("text.insert", &json!({"text": "Hi. "})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(&letter).unwrap(), "Hi. Dear [[A]]");
    let b = s.run("link.showBacklinks", &json!({"path": "A.md"})).unwrap();
    assert_eq!(b["backlinks"], json!([]), "out of the vault's index");
    let r = s.run("file.openOutside", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    assert_eq!(r["outside"], json!(false));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

/// Obsidian's Window frame style: Pyrite's title bar or the system's frame, saved with the
/// vault; without a style, the other one.
#[test]
fn the_window_frame_style_is_kept_with_the_vault() {
    let (dir, mut s) = temp_vault("frame");
    assert!(!s.appearance.native_frame);
    assert_eq!(s.run("appearance.setFrame", &json!({})).unwrap()["style"], json!("native"));
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(t.appearance.native_frame);
    assert_eq!(t.run("appearance.setFrame", &json!({"style": "pyrite"})).unwrap()["style"], json!("pyrite"));
    assert!(!t.appearance.native_frame);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian's Custom app icon: a picture of the vault, chosen among them, saved with the
/// vault; "" puts Pyrite's back; what isn't a picture of the vault is refused.
#[test]
fn a_custom_app_icon_is_a_picture_of_the_vault() {
    let (dir, mut s) = temp_vault("app-icon");
    std::fs::write(dir.join("notes/logo.png"), b"png").unwrap();
    let r = s.run("appearance.setAppIcon", &json!({})).unwrap();
    assert_eq!(r["pictures"], json!(["notes/logo.png"]));
    assert_eq!(
        s.run("appearance.setAppIcon", &json!({"path": "notes/logo.png"})).unwrap()["icon"],
        json!("notes/logo.png")
    );
    assert!(s.run("appearance.setAppIcon", &json!({"path": "notes/gone.png"})).is_err());
    assert!(s.run("appearance.setAppIcon", &json!({"path": "../x.png"})).is_err());
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.appearance.app_icon.as_deref(), Some("notes/logo.png"));
    t.run("appearance.setAppIcon", &json!({"path": ""})).unwrap();
    assert_eq!(t.appearance.app_icon, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian's Translucent window: the bars and side panels let the desktop show through, in a
/// window made see-through when it was created; saved with the vault.
#[test]
fn a_translucent_window_shows_through_its_panels() {
    let (dir, mut s) = temp_vault("translucent");
    let alpha = |s: &Session| s.appearance.inspect("sidebar").unwrap().background.a;
    let opaque = alpha(&s);
    let r = s.run("appearance.setTranslucent", &json!({"value": true})).unwrap();
    assert_eq!((&r["translucent"], &r["shown"]), (&json!(true), &json!(false)));
    assert_eq!(alpha(&s), opaque, "a window not made see-through stays as it is");
    // The next window, made see-through.
    let mut t = Session::new(Document::new());
    t.appearance.translucent_window = true;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(t.appearance.translucent);
    assert!(alpha(&t) < opaque, "{} < {opaque}", alpha(&t));
    assert_eq!(t.appearance.inspect("editor").unwrap().background, s.appearance.inspect("editor").unwrap().background);
    t.run("appearance.setTranslucent", &json!({})).unwrap();
    assert_eq!(alpha(&t), opaque);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #35, M35 (Obsidian's Create new vault): a name and the folder it goes in; the vault's folder
/// is made, a vault (its settings folder), opened and remembered. A name already there, empty,
/// hidden or with a separator is refused, and nothing is made.
#[test]
fn a_new_vault_is_made_where_asked_and_opened() {
    let dir = std::env::temp_dir().join(format!("pyrite-behavior-create-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    // `Documents` missing: made too.
    let parent = dir.join("Documents");
    let r = s.run("vault.create", &json!({"name": " Projets ", "parent": parent.to_str().unwrap()})).unwrap();
    // As the system names it (macOS's temporary folder is a link, Windows' a short name).
    let made = crate::fsys::canonicalize(&parent).unwrap().join("Projets");
    assert!(made.join(".pyrite").is_dir(), "a vault, in a folder made for it");
    assert_eq!(r["created"], json!(made));
    assert_eq!(s.vault_root.as_deref(), Some(made.as_path()), "opened");
    s.run("file.new", &json!({})).unwrap();
    for name in ["Projets", "", "  ", ".cache", "a/b", "a:b"] {
        let asked = json!({"name": name, "parent": parent.to_str().unwrap()});
        assert!(s.run("vault.create", &asked).is_err(), "{name:?} refused");
    }
    assert!(s.run("vault.create", &json!({"name": "x", "parent": "relative"})).is_err());
    let mut made_now: Vec<_> = std::fs::read_dir(&parent).unwrap().map(|e| e.unwrap().file_name()).collect();
    made_now.sort();
    assert_eq!(made_now, ["Projets"], "nothing else made");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A core plugin turned on adds its ribbon button, as Obsidian's (#35, M41); turned off, the
/// button leaves the ribbon, and comes back with it.
#[test]
fn a_plugin_turned_on_adds_its_ribbon_button() {
    let (dir, mut s) = temp_vault("ribbon-plugins");
    assert!(!s.appearance.ribbon_items.iter().any(|b| b == "nav.openRandomNote"));
    s.run("plugins.setCorePlugin", &json!({"plugin": "random-note", "on": false})).unwrap();
    s.run("plugins.setCorePlugin", &json!({"plugin": "random-note", "on": true})).unwrap();
    assert_eq!(s.appearance.ribbon_items.last().map(String::as_str), Some("nav.openRandomNote"));
    // Off: not in the ribbon shown, kept in the user's list.
    s.run("plugins.setCorePlugin", &json!({"plugin": "random-note", "on": false})).unwrap();
    assert!(!crate::plugins::ribbon(&s).iter().any(|b| b == "nav.openRandomNote"));
    s.run("plugins.setCorePlugin", &json!({"plugin": "random-note", "on": true})).unwrap();
    assert_eq!(s.appearance.ribbon_items.iter().filter(|b| *b == "nav.openRandomNote").count(), 1);
    // Turned on while already on: nothing comes back that the user hid.
    s.run("appearance.setRibbon", &json!({"button": "nav.openRandomNote", "shown": false})).unwrap();
    s.run("plugins.setCorePlugin", &json!({"plugin": "random-note", "on": true})).unwrap();
    assert!(!s.appearance.ribbon_items.iter().any(|b| b == "nav.openRandomNote"));
    let _ = std::fs::remove_dir_all(&dir);
}
