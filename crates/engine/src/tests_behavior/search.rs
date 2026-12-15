//! The search pane's options (docs/behavior-parity.md, « Search options »): the notes found
//! sorted by name or date, the query explained, more context, the results copied, the selected
//! text searched, the recent searches; kept with the vault's options.

use serde_json::{Value, json};

use super::temp_vault;

fn names(r: &Value) -> Vec<String> {
    r["results"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap().to_string()).collect()
}

fn aged(path: &std::path::Path, secs_ago: u64) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(secs_ago)).unwrap();
}

#[test]
fn search_results_are_sorted_explained_and_given_context() {
    let (dir, mut s) = temp_vault("search-options");
    std::fs::write(dir.join("notes/Banana.md"), "fruit entropy\n\nbefore line\n\nthe entropy here\n\nafter line\n")
        .unwrap();
    std::fs::write(dir.join("notes/apple.md"), "entropy\n").unwrap();
    std::fs::write(dir.join("notes/Cherry.md"), "nothing\n").unwrap();
    aged(&dir.join("notes/apple.md"), 3600);
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let q = json!({"query": "entropy"});
    // By name, case aside, by default (Obsidian's "File name (A to Z)").
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["apple", "Banana"]);
    s.run("search.setSort", &json!({"order": "nameDesc"})).unwrap();
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Banana", "apple"]);
    s.run("search.setSort", &json!({"order": "modifiedNew"})).unwrap();
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Banana", "apple"]);
    s.run("search.setSort", &json!({"order": "modifiedOld"})).unwrap();
    let r = s.run("search.global", &q).unwrap();
    assert_eq!(names(&r), ["apple", "Banana"]);
    assert_eq!(r["sort"], "modifiedOld");
    // A sort given to the command wins for this search.
    assert_eq!(
        names(&s.run("search.global", &json!({"query": "entropy", "sort": "nameAsc"})).unwrap()),
        ["apple", "Banana"]
    );
    assert!(s.run("search.setSort", &json!({"order": "sideways"})).is_err());
    // By relevance: the most matches first, a name that matches before them all.
    std::fs::write(
        dir.join("notes/Entropy.md"),
        "said once: entropy
",
    )
    .unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let relevant = json!({"query": "entropy", "sort": "relevance"});
    assert_eq!(names(&s.run("search.global", &relevant).unwrap()), ["Entropy", "Banana", "apple"]);
    // Explained.
    assert!(s.run("search.global", &q).unwrap().get("explain").is_none());
    assert_eq!(s.run("search.setExplain", &json!({})).unwrap()["explain"], true);
    let r = s.run("search.global", &json!({"query": "entropy -fruit path:notes"})).unwrap();
    assert_eq!(
        r["explain"],
        json!({"op": "all", "children": [
            {"op": "text", "value": "\"entropy\"", "caseSensitive": false},
            {"op": "not", "children": [{"op": "text", "value": "\"fruit\"", "caseSensitive": false}]},
            {"op": "path", "value": "\"notes\"", "caseSensitive": false},
        ]}),
    );
    assert_eq!(names(&r), ["apple", "Entropy"]);
    // More context: the lines around each one found.
    assert_eq!(s.run("search.setContext", &json!({"value": true})).unwrap()["context"], true);
    let r = s.run("search.global", &json!({"query": "\"the entropy\""})).unwrap();
    let line = &r["results"][0]["matches"][0];
    assert_eq!(line["before"], "before line");
    assert_eq!(line["after"], "after line");
    assert_eq!(s.run("search.setCollapsed", &json!({})).unwrap()["collapsed"], true);
    // Kept with the vault: opened again, the options are back.
    let mut again = crate::Session::new(pyrite_model::Document::new());
    again.access = crate::FileAccess::Unrestricted;
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let o = &again.options.search;
    assert_eq!(
        (o.sort, o.explain, o.collapsed, o.context),
        (crate::options::SearchSort::ModifiedOld, true, true, true)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_results_are_copied_and_searches_remembered() {
    let (dir, mut s) = temp_vault("search-copy");
    std::fs::write(dir.join("notes/Banana.md"), "the entropy rises\n").unwrap();
    std::fs::write(dir.join("notes/apple.md"), "entropy\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(s.run("search.copyResults", &json!({})).is_err(), "nothing searched yet");
    s.run("workspace.showSearch", &json!({"query": "entropy"})).unwrap();
    let c = s.run("search.copyResults", &json!({})).unwrap();
    assert_eq!(c["text"], "- [[apple]]\n- [[Banana]]\n");
    let c = s.run("search.copyResults", &json!({"format": "paths", "matches": true})).unwrap();
    assert_eq!(c["text"], "- notes/apple.md\n    - entropy\n- notes/Banana.md\n    - the entropy rises\n");
    assert!(s.run("search.copyResults", &json!({"query": "absent"})).is_err());
    // The selected text, as a phrase.
    assert!(s.run("search.selection", &json!({})).is_err(), "nothing selected");
    s.run("file.open", &json!({"path": "notes/Banana.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 11}})).unwrap();
    let r = s.run("search.selection", &json!({})).unwrap();
    assert_eq!(r["query"], "\"the entropy\"");
    assert_eq!(s.search_query, "\"the entropy\"");
    // Recent searches: most recent first, once each, at most ten; cleared.
    for q in ["a", "b", "a"] {
        s.run("search.recent", &json!({"add": q})).unwrap();
    }
    assert_eq!(s.run("search.recent", &json!({})).unwrap()["recent"], json!(["a", "b"]));
    for i in 0..20 {
        s.run("search.recent", &json!({"add": format!("q{i}")})).unwrap();
    }
    let r = s.run("search.recent", &json!({})).unwrap();
    assert_eq!(r["recent"].as_array().unwrap().len(), crate::options::MAX_RECENT_SEARCHES);
    assert_eq!(r["recent"][0], "q19");
    assert_eq!(s.run("search.recent", &json!({"clear": true})).unwrap()["recent"], json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// One place for every search (the owner's request, 2026-11-12): Mod+F opens the search pane
/// on the open note, the caret stays; F3 and Shift+F3 go from match to match, then on to the
/// next note found; Mod+Shift+F widens the pane to the vault.
#[test]
fn every_search_is_in_the_pane_and_f3_goes_from_match_to_match() {
    let (dir, mut s) = temp_vault("search-steps");
    std::fs::write(dir.join("notes/A.md"), "one entropy\n\ntwo entropy\n").unwrap();
    std::fs::write(dir.join("notes/B.md"), "the entropy of B\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.workspace.left_view = crate::LeftView::Files;
    let r = s.run("find.find", &json!({"query": "entropy"})).unwrap();
    assert_eq!(r["count"], 2);
    assert_eq!(s.workspace.left_view, crate::LeftView::Search);
    assert!(s.workspace.left_sidebar);
    assert_eq!(s.search_query, "entropy");
    assert_eq!(s.search_file.as_ref().map(|f| f.as_str()), Some("notes/A.md"));
    assert_eq!(s.selected_text(), "", "the caret stays");
    // The pane, on this note only.
    let only = s.run("search.global", &json!({"query": "entropy", "file": "notes/A.md"})).unwrap();
    assert_eq!(names(&only), ["A"]);
    // F3: each match of the note, then again from its top.
    let first = s.run("search.next", &json!({})).unwrap();
    assert_eq!((first["block"].as_u64(), first["off"].as_u64()), (Some(0), Some(4)));
    let second = s.run("search.next", &json!({})).unwrap();
    assert_eq!(second["block"], s.tab.doc.blocks.len() - 1);
    let again = s.run("search.next", &json!({})).unwrap();
    assert_eq!((again["block"].as_u64(), again["wrapped"].as_bool()), (Some(0), Some(true)));
    assert_eq!(s.selected_text(), "entropy");
    let back = s.run("search.previous", &json!({})).unwrap();
    assert_eq!(back["block"], s.tab.doc.blocks.len() - 1);
    // The whole vault: past the note's last match, the next note found.
    s.run("workspace.showSearch", &json!({"query": "entropy"})).unwrap();
    assert_eq!(s.search_file, None);
    let next = s.run("search.next", &json!({})).unwrap();
    assert_eq!(next["file"], "notes/B.md");
    assert_eq!(s.selected_text(), "entropy");
    // Narrowed to one note and widened again.
    s.run("search.setScope", &json!({"file": "notes/A.md"})).unwrap();
    assert!(s.search_file.is_some());
    s.run("search.setScope", &json!({})).unwrap();
    assert_eq!(s.search_file, None);
    // Nothing to look for: nothing to go to.
    s.search_query.clear();
    assert!(matches!(s.run("search.next", &json!({})), Err(crate::CmdError::Disabled(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Moving a file asks where the same way from a file's menu and from the palette: without a
/// destination, `vault.moveFile` answers the vault's folders (the open file by default).
#[test]
fn moving_a_file_offers_the_vault_folders_wherever_it_is_asked() {
    let (dir, mut s) = temp_vault("move-picker");
    std::fs::create_dir_all(dir.join("archive")).unwrap();
    std::fs::write(dir.join("notes/Moved.md"), "text\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/Moved.md"})).unwrap();
    let spec = s.registry().get("vault.moveFile").unwrap();
    assert_eq!(spec.shows, Some(crate::shows::Shows::Picks("folder", crate::shows::List::Folders)));
    assert!(!spec.shape.as_ref().unwrap().fields.iter().any(|f| f.required), "the palette runs it at once");
    let r = s.run("vault.moveFile", &json!({})).unwrap();
    let folders: Vec<&str> = r["folders"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(folders.contains(&"archive") && folders.contains(&""), "{folders:?}");
    assert!(dir.join("notes/Moved.md").exists(), "nothing moved yet");
    s.run("vault.moveFile", &json!({"folder": "archive"})).unwrap();
    assert!(dir.join("archive/Moved.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The palette offers one way to do one thing: the data behind a view (`search.global`,
/// `search.tags`) and the links' actions (`uri.*`) are reached through the window's own
/// commands.
#[test]
fn the_palette_lists_one_command_per_action() {
    let (dir, s) = temp_vault("palette-one-way");
    let listed = |id: &str| s.registry().get(id).unwrap().palette;
    for hidden in ["search.global", "search.tags", "uri.search", "uri.open", "uri.handle"] {
        assert!(!listed(hidden), "{hidden}");
    }
    for shown in ["workspace.showSearch", "find.find", "search.next", "search.previous", "vault.moveFile"] {
        assert!(listed(shown), "{shown}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without their file or folder, the commands that open or set one answer the vault's, for the
/// window to offer (the palette's list): bases, canvases, media, the folders of the settings;
/// Record Macro starts, then stops.
#[test]
fn commands_without_their_file_or_folder_answer_what_to_choose() {
    let (dir, mut s) = temp_vault("choose-lists");
    std::fs::write(dir.join("notes/Books.base"), "views: []\n").unwrap();
    std::fs::write(dir.join("notes/Board.canvas"), "{}").unwrap();
    std::fs::write(dir.join("notes/paper.pdf"), "%PDF-1.4").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let files = |s: &mut crate::Session, id: &str| -> Vec<String> {
        let r = s.run(id, &json!({})).unwrap();
        r["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect()
    };
    assert_eq!(files(&mut s, "bases.open"), ["notes/Books.base"]);
    assert_eq!(files(&mut s, "canvas.open"), ["notes/Board.canvas"]);
    assert_eq!(files(&mut s, "media.open"), ["notes/paper.pdf"]);
    let before = s.options.templates_folder.clone();
    let r = s.run("templates.setFolder", &json!({})).unwrap();
    assert!(r["folders"].as_array().unwrap().iter().any(|f| f == "notes"), "{r}");
    assert_eq!(s.options.templates_folder, before, "nothing set yet");
    assert_eq!(s.run("tools.recordMacro", &json!({})).unwrap()["recording"], true);
    assert!(s.run("tools.recordMacro", &json!({})).unwrap()["steps"].is_array());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ignore Accents (1.15.1): `ete` finds « été » and « fête », the lines found are placed on
/// the text as written; kept with the vault's options; off, accents count.
#[test]
fn a_search_can_leave_accents_aside() {
    let (dir, mut s) = temp_vault("search-accents");
    std::fs::write(dir.join("notes/Été.md"), "un été chaud\n").unwrap();
    std::fs::write(dir.join("notes/Rien.md"), "ete sans accent\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let q = json!({"query": "été"});
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Été"]);
    assert_eq!(s.run("search.setIgnoreAccents", &json!({})).unwrap()["ignoreAccents"], true);
    let r = s.run("search.global", &q).unwrap();
    // (Names sort as a reader expects: « Été » among the E's, before « Rien ».)
    assert_eq!(names(&r), ["Été", "Rien"]);
    let reopened = s.run("vault.open", &json!({"path": dir.to_str().unwrap()}));
    assert!(reopened.is_ok());
    assert!(s.options.search.ignore_accents, "kept with the vault's options");
    s.run("search.setIgnoreAccents", &json!({"value": false})).unwrap();
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Été"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_names_sort_by_stem_then_number_as_the_explorer_does() {
    let (dir, mut s) = temp_vault("search-name-order");
    for name in ["Alpha 10", "Alpha", "Alpha 2", "Alpha 1"] {
        std::fs::write(dir.join(format!("notes/{name}.md")), "entropy\n").unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let q = json!({"query": "entropy", "sort": "nameAsc"});
    // The same order as the explorer's: « Alpha » < « Alpha 1 » < « Alpha 2 » < « Alpha 10 ».
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Alpha", "Alpha 1", "Alpha 2", "Alpha 10"]);
    let _ = std::fs::remove_dir_all(&dir);
}
