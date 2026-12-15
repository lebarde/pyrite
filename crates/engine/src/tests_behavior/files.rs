//! The file explorer and the settings about files (gap #28): several files selected and moved
//! at once, folders folded, the note revealed, opened to the right; excluded files, deleted
//! files, the file types listed, the settings folder, the cache rebuilt.

use super::*;

fn write(dir: &std::path::Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn refresh(s: &mut Session) {
    s.run("vault.rebuildCache", &json!({})).unwrap();
}

#[test]
fn several_files_selected_move_into_a_folder_with_their_links() {
    let (dir, mut s) = temp_vault("files-move");
    write(&dir, "a.md", "see [[Old/c]]");
    write(&dir, "b.md", "");
    write(&dir, "Old/c.md", "");
    write(&dir, "Archive/keep.md", "");
    refresh(&mut s);

    s.run("files.select", &json!({"paths": ["a.md", "Old"]})).unwrap();
    let r = s.run("files.select", &json!({"paths": ["Old/c.md", "b.md"], "mode": "toggle"})).unwrap();
    assert_eq!(r["selected"], json!(["Old", "Old/c.md", "a.md", "b.md"]));
    s.run("files.select", &json!({"paths": ["b.md"], "mode": "toggle"})).unwrap();

    // The selection moves; `Old/c.md` goes with its folder.
    let r = s.run("files.moveDragged", &json!({"folder": "Archive"})).unwrap();
    assert_eq!(r["moved"].as_array().unwrap().len(), 2, "{r}");
    assert!(dir.join("Archive/a.md").exists() && dir.join("Archive/Old/c.md").exists());
    assert!(dir.join("b.md").exists());
    // Automatically update internal links is off (the default): the link stays, counted for
    // the question; once asked, it follows its note, written in the note that moved with it.
    assert_eq!(r["linksLeft"], json!({"links": 1, "notes": 1}), "{r}");
    assert_eq!(std::fs::read_to_string(dir.join("Archive/a.md")).unwrap(), "see [[Old/c]]");
    let u = s.run("vault.updateMovedLinks", &json!({})).unwrap();
    assert_eq!((u["links"].as_u64(), u["notes"].as_u64()), (Some(1), Some(1)), "{u}");
    assert_eq!(std::fs::read_to_string(dir.join("Archive/a.md")).unwrap(), "see [[Archive/Old/c]]");
    assert!(s.run("vault.updateMovedLinks", &json!({})).is_err(), "done once");
    assert!(s.explorer.selected.is_empty());

    // A folder can't go inside itself; a file already there stays.
    assert!(s.run("files.moveDragged", &json!({"paths": ["Archive"], "folder": "Archive/Old"})).is_err());
    let r = s.run("files.moveDragged", &json!({"paths": ["Archive/a.md", "b.md"], "folder": "Archive"})).unwrap();
    assert_eq!(r["moved"], json!([{"from": "b.md", "to": "Archive/b.md"}]));
    assert!(s.run("files.select", &json!({"paths": ["nothing.md"]})).is_err());
}

#[test]
fn folders_fold_all_at_once_and_reveal_opens_the_way() {
    let (dir, mut s) = temp_vault("files-fold");
    write(&dir, "A/B/deep.md", "");
    write(&dir, "C/x.md", "");
    refresh(&mut s);
    s.run("files.collapseAll", &json!({})).unwrap();
    let folded: Vec<&str> = s.explorer.collapsed.iter().map(String::as_str).collect();
    assert_eq!(folded, ["A", "A/B", "C", "notes"]);
    s.run("file.revealInNavigation", &json!({"path": "A/B/deep.md"})).unwrap();
    let folded: Vec<&str> = s.explorer.collapsed.iter().map(String::as_str).collect();
    assert_eq!(folded, ["C", "notes"]);
    assert_eq!(s.explorer.revealed.as_deref(), Some("A/B/deep.md"));
    let r = s.run("files.toggleFolder", &json!({"path": "C"})).unwrap();
    assert_eq!(r["open"], json!(true));
    s.run("files.expandAll", &json!({})).unwrap();
    assert!(s.explorer.collapsed.is_empty());
    assert!(s.run("files.toggleFolder", &json!({"path": "A/B/deep.md"})).is_err());
}

#[test]
fn deleted_files_go_where_the_setting_says() {
    let (dir, mut s) = temp_vault("files-delete");
    for n in ["a.md", "b.md", "c.md", "d.md", "F/e.md"] {
        write(&dir, n, "");
    }
    refresh(&mut s);
    // The vault's .trash, by default; several at once, a folder with what it holds.
    s.run("file.delete", &json!({"paths": ["a.md", "F", "F/e.md"]})).unwrap();
    assert!(dir.join(".trash/a.md").exists() && dir.join(".trash/F/e.md").exists());
    assert!(s.graph.resolve("e").is_none());

    // The system's trash, where Pyrite reaches it (not yet on Windows: the setting says so).
    if !crate::system_trash::supported() {
        assert!(matches!(
            s.run("files.setDeletedLocation", &json!({"location": "system"})),
            Err(crate::CmdError::Disabled(_))
        ));
    } else {
        s.system_trash = Some(dir.join("SystemTrash"));
        s.run("files.setDeletedLocation", &json!({"location": "system"})).unwrap();
        s.run("file.delete", &json!({"path": "b.md"})).unwrap();
        if cfg!(target_os = "macos") {
            assert!(dir.join("SystemTrash/b.md").exists());
        } else {
            assert!(
                dir.join("SystemTrash/files/b.md").exists() && dir.join("SystemTrash/info/b.md.trashinfo").exists()
            );
        }
        // A session without it says so, and keeps the file.
        s.system_trash = None;
        assert!(s.run("file.delete", &json!({"path": "c.md"})).is_err());
        assert!(dir.join("c.md").exists());
    }

    // For good.
    s.run("files.setDeletedLocation", &json!({"location": "permanent"})).unwrap();
    s.run("file.delete", &json!({"path": "c.md"})).unwrap();
    assert!(!dir.join("c.md").exists() && !dir.join(".trash/c.md").exists());
    // The setting is kept with the vault; `permanent` deletes for good whatever it says.
    s.run("files.setDeletedLocation", &json!({"location": "vault"})).unwrap();
    s.run("file.delete", &json!({"path": "d.md", "permanent": true})).unwrap();
    assert!(!dir.join(".trash/d.md").exists());
    let saved = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(saved.contains("\"deletedLocation\": \"vault\""), "{saved}");
}

#[test]
fn excluded_files_leave_search_and_the_graph_and_come_last_in_suggestions() {
    let (dir, mut s) = temp_vault("files-excluded");
    write(&dir, "Archive/Plan old.md", "plan [[Plan]]");
    write(&dir, "Plan.md", "plan");
    write(&dir, "Plans.excalidraw.md", "plan");
    refresh(&mut s);
    assert!(s.run("files.setExcluded", &json!({"paths": ["/[/"]})).is_err());
    s.run("files.setExcluded", &json!({"paths": ["Archive/", "/\\.excalidraw/", ""]})).unwrap();

    let r = s.run("search.global", &json!({"query": "plan"})).unwrap();
    let paths: Vec<&str> = r["results"].as_array().unwrap().iter().filter_map(|x| x["path"].as_str()).collect();
    assert_eq!(paths, ["Plan.md"]);

    let r = s.run("graph.data", &json!({"layout": false})).unwrap();
    let ids: Vec<&str> = r["nodes"].as_array().unwrap().iter().filter_map(|n| n["id"].as_str()).collect();
    assert!(ids.contains(&"Plan.md") && !ids.iter().any(|i| i.starts_with("Archive")), "{ids:?}");

    let r = s.run("nav.quickSwitcher", &json!({"query": "plan"})).unwrap();
    assert_eq!(r["notes"][0], json!("Plan.md"));
    assert_eq!(r["notes"].as_array().unwrap().len(), 3);

    let r = s.run("link.mentions", &json!({"path": "Plan.md"})).unwrap();
    assert_eq!(r["unlinked"], json!([]), "{r}");
    assert_eq!(r["linked"][0]["path"], json!("Archive/Plan old.md"), "backlinks still show");
}

#[test]
fn only_the_known_types_when_all_types_are_off() {
    let (dir, mut s) = temp_vault("files-types");
    write(&dir, "a.md", "");
    write(&dir, "b.zip", "");
    write(&dir, "c.png", "");
    let names = |s: &mut Session| s.run("vault.tree", &json!({})).unwrap()["tree"].to_string();
    assert!(names(&mut s).contains("b.zip"));
    s.run("files.setShowAllTypes", &json!({"value": false})).unwrap();
    let tree = names(&mut s);
    assert!(!tree.contains("b.zip") && tree.contains("c.png") && tree.contains("a.md"), "{tree}");
}

/// Confirm file deletion is on by default, and its setting is saved in the vault's options.
#[test]
fn confirm_file_deletion_is_on_and_saved() {
    let (dir, mut s) = temp_vault("files-confirm");
    assert!(s.options.confirm_delete, "on by default");
    s.run("files.setConfirmDelete", &json!({"value": false})).unwrap();
    let saved = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(saved.contains("\"confirmDelete\": false"), "{saved}");
    let mut again = Session::new(Document::new());
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(!again.options.confirm_delete, "reopened without asking");
    again.run("files.setConfirmDelete", &json!({"value": true})).unwrap();
    assert!(again.options.confirm_delete);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn another_settings_folder_for_this_device() {
    let (dir, mut s) = temp_vault("files-config");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    s.config_folders_file = Some(cache.join(crate::recent::CONFIG_FOLDERS_FILE));
    for bad in ["pyrite", ".", "..x", "./x", ".a/b"] {
        assert!(s.run("files.setConfigFolder", &json!({"folder": bad})).is_err(), "{bad}");
    }
    s.run("files.setConfigFolder", &json!({"folder": ".laptop"})).unwrap();
    s.run("files.setConfirmDelete", &json!({"value": false})).unwrap();
    assert!(dir.join(".laptop/options.json").exists());
    assert!(!dir.join(".pyrite/options.json").exists());

    // The vault opens again on this device: the same folder, the same settings.
    let mut again = Session::new(Document::new());
    again.config_folders_file = s.config_folders_file.clone();
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(again.config_folder.as_deref(), Some(".laptop"));
    assert!(!again.options.confirm_delete);
    // Back to `.pyrite`: its own settings, the defaults here.
    again.run("files.setConfigFolder", &json!({"folder": ""})).unwrap();
    assert!(again.options.confirm_delete);
}

#[test]
fn the_cache_is_rebuilt_from_the_files() {
    let (dir, mut s) = temp_vault("files-cache");
    write(&dir, "Outside.md", "#tag");
    assert!(s.graph.resolve("Outside").is_none());
    let r = s.run("vault.rebuildCache", &json!({})).unwrap();
    assert_eq!(r["index"]["notes"], json!(1));
    assert!(s.graph.resolve("Outside").is_some());
}

#[test]
fn open_to_the_right_and_in_the_default_app() {
    let (dir, mut s) = temp_vault("files-right");
    write(&dir, "a.md", "A");
    write(&dir, "b.md", "B");
    s.run("file.open", &json!({"path": "a.md"})).unwrap();
    let r = s.run("file.openToRight", &json!({"path": "b.md"})).unwrap();
    assert_eq!(r["split"], json!(true));
    assert_eq!(s.panes().pane_count(), 2);
    assert_eq!(s.tab.doc.plain_text(), "B");
    let r = s.run("file.openInDefaultApp", &json!({"path": "a.md"})).unwrap();
    assert!(r["path"].as_str().unwrap().ends_with("a.md"));
    assert!(s.run("file.openInDefaultApp", &json!({"path": "none.md"})).is_err());
}

/// Share (#35, M10): a note goes to another app as its name and its Markdown, the open one as
/// it stands (unsaved changes included); a picture isn't shared; a very long note is cut at a
/// line's end, and the answer says so.
#[test]
fn a_note_is_shared_as_its_name_and_text() {
    let (dir, mut s) = temp_vault("files-share");
    write(&dir, "Plan.md", "# Plan\n\nsaved");
    write(&dir, "Other.md", "other text\n");
    write(&dir, "photo.png", "not text");
    refresh(&mut s);
    s.run("file.open", &json!({"path": "Plan.md"})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let open = s.run("file.share", &json!({})).unwrap();
    assert_eq!(open["title"], "Plan");
    let text = open["text"].as_str().unwrap();
    assert!(text.contains("# Plan") && text.contains('!'), "as it stands: {text:?}");
    assert_eq!(open["cut"], false);
    let other = s.run("file.share", &json!({"path": "Other.md"})).unwrap();
    assert_eq!((other["title"].as_str(), other["text"].as_str()), (Some("Other"), Some("other text\n")));
    assert!(s.run("file.share", &json!({"path": "photo.png"})).is_err());

    let line = "a line of the long note\n";
    write(&dir, "Long.md", &line.repeat(crate::desktop::SHARE_MAX / line.len() + 10));
    let long = s.run("file.share", &json!({"path": "Long.md"})).unwrap();
    let text = long["text"].as_str().unwrap();
    assert!(text.len() <= crate::desktop::SHARE_MAX && text.ends_with('\n'), "{}", text.len());
    assert_eq!(long["cut"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Quick Switcher's options, as Obsidian's (#35, M16): the attachments show with the notes
/// (Show attachments, on), the canvases and bases always; the names links give that no note has
/// come after them (Show existing only, off), not a missing picture.
#[test]
fn the_quick_switcher_lists_attachments_and_names_not_created() {
    let (dir, mut s) = temp_vault("files-switcher-options");
    write(&dir, "Plan.md", "[[Planning]] [[Draft/Plane]] ![[plant.png]]");
    write(&dir, "Plan board.canvas", "{}");
    write(&dir, "pictures/plan.png", "");
    write(&dir, "plan.zip", "");
    refresh(&mut s);
    let list = |s: &mut Session, key: &str| -> Vec<String> {
        let r = s.run("nav.quickSwitcher", &json!({"query": "plan"})).unwrap();
        r[key].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
    };
    assert_eq!(list(&mut s, "notes"), ["Plan.md", "pictures/plan.png", "Plan board.canvas"]);
    assert_eq!(list(&mut s, "unresolved"), ["Draft/Plane", "Planning"]);

    s.run("switcher.setShowAttachments", &json!({"value": false})).unwrap();
    s.run("switcher.setExistingOnly", &json!({})).unwrap();
    assert_eq!(list(&mut s, "notes"), ["Plan.md", "Plan board.canvas"]);
    assert!(list(&mut s, "unresolved").is_empty());
    let saved = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(saved.contains("\"switcherExistingOnly\": true") && saved.contains("\"switcherAttachments\": false"));

    // A file added by a command is listed at once.
    s.run("switcher.setShowAttachments", &json!({"value": true})).unwrap();
    s.run("file.duplicate", &json!({"path": "pictures/plan.png"})).unwrap();
    assert!(list(&mut s, "notes").contains(&"pictures/plan 1.png".to_string()), "{:?}", list(&mut s, "notes"));
}

/// Settings › Canvas › Default location for new canvas files (#35, M18), as Obsidian's: the
/// vault's root, the open file's folder, or a folder chosen.
#[test]
fn a_new_canvas_goes_where_the_setting_says() {
    let (dir, mut s) = temp_vault("canvas-location");
    write(&dir, "Projects/Plan.md", "plan");
    refresh(&mut s);
    let created = |s: &mut Session| s.run("canvas.new", &json!({})).unwrap()["created"].as_str().unwrap().to_string();
    assert_eq!(created(&mut s), "Untitled.canvas");
    s.run("file.open", &json!({"path": "Projects/Plan.md"})).unwrap();
    s.run("canvas.setOptions", &json!({"location": "current"})).unwrap();
    assert_eq!(created(&mut s), "Projects/Untitled.canvas");
    s.run("canvas.setOptions", &json!({"location": "folder", "folder": "/Boards/"})).unwrap();
    assert_eq!(created(&mut s), "Boards/Untitled.canvas");
    assert!(s.run("canvas.setOptions", &json!({"folder": "../out"})).is_err());
    let desc = s.run("workspace.openSettings", &json!({})).unwrap();
    let canvas = desc["sections"].as_array().unwrap().iter().find(|x| x["id"] == "canvas").unwrap();
    let ids: Vec<&str> = canvas["settings"].as_array().unwrap().iter().filter_map(|x| x["id"].as_str()).collect();
    assert_eq!(ids, ["canvasLocation", "canvasFolder", "canvasWheel", "snapGrid", "snapObjects"]);
    let saved = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(saved.contains("\"canvasFolder\": \"Boards\""), "{saved}");
}
