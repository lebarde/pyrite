//! The file explorer follows the note shown (owner's requests).

use super::*;

/// A vault of 80 notes in folders `F0`…`F7`, and `Z/deep/End.md` last.
fn big_vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = crate::tests::temp_root().join(format!("pyrite-ui-x-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for f in 0..8 {
        std::fs::create_dir_all(dir.join(format!("F{f}"))).unwrap();
        for i in 0..10 {
            std::fs::write(dir.join(format!("F{f}/N{f}{i}.md")), "x\n").unwrap();
        }
    }
    std::fs::create_dir_all(dir.join("Z/deep")).unwrap();
    std::fs::write(dir.join("Z/deep/End.md"), "x\n").unwrap();
    std::fs::write(dir.join("A.md"), "x\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

/// The explorer's row named `name`, if drawn in view.
fn row(h: &Harness<'_, App>, name: &str) -> Option<egui::Rect> {
    h.query_all_by_label(name).map(|n| n.rect()).find(|r| r.left() < 260.0 && r.top() > 60.0 && r.bottom() < 570.0)
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.run();
    }
}

/// The note shown in another tab, a note opened or made: its row is in view.
#[test]
fn the_explorer_follows_tabs_and_new_notes() {
    let (dir, s) = big_vault("tabs");
    let mut h = harness(s);
    settle(&mut h);
    h.state_mut().run("file.open", json!({"path": "Z/deep/End.md"}));
    settle(&mut h);
    assert!(row(&h, "End").is_some(), "a note opened");
    h.state_mut().run("workspace.newTab", json!({}));
    settle(&mut h);
    h.state_mut().run("file.open", json!({"path": "F0/N00.md"}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "a note opened in a new tab");
    assert!(row(&h, "End").is_none());
    h.state_mut().run("workspace.prevTab", json!({}));
    settle(&mut h);
    assert!(row(&h, "End").is_some(), "back to the tab before");
    // Scrolled away by hand, then to the other tab.
    wheel(&mut h, 4000.0);
    assert!(row(&h, "N00").is_none());
    h.state_mut().run("workspace.nextTab", json!({}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "the tab after");
    // A note made, then named from its title.
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    settle(&mut h);
    assert!(row(&h, "Untitled").is_some(), "a note made");
    h.input_mut().events.push(egui::Event::Text("Zzz".into()));
    h.run();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(row(&h, "Zzz").is_some(), "the note named");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-12-02): the file explorer shown again (from another view of the
/// sidebar, or the sidebar shown again) is on the open note, though the list was scrolled away.
#[test]
fn the_explorer_shown_again_is_on_the_open_note() {
    let (dir, s) = big_vault("again");
    let mut h = harness(s);
    settle(&mut h);
    h.state_mut().run("file.open", json!({"path": "F0/N00.md"}));
    settle(&mut h);
    wheel(&mut h, 4000.0);
    assert!(row(&h, "N00").is_none(), "scrolled away");
    h.state_mut().run("workspace.showSearch", json!({}));
    settle(&mut h);
    h.state_mut().run("workspace.showFiles", json!({}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "the view chosen again");
    // Scrolled by hand while shown: the list stays where it is put.
    wheel(&mut h, 4000.0);
    settle(&mut h);
    assert!(row(&h, "N00").is_none(), "left where it was scrolled");
    h.state_mut().run("workspace.toggleLeftSidebar", json!({}));
    settle(&mut h);
    h.state_mut().run("workspace.toggleLeftSidebar", json!({}));
    settle(&mut h);
    assert!(row(&h, "N00").is_some(), "the sidebar shown again");
    let _ = std::fs::remove_dir_all(&dir);
}

fn wheel(h: &mut Harness<'_, App>, dy: f32) {
    h.hover_at(egui::pos2(150.0, 300.0));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -dy),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(60);
}

/// The explorer's sort orders (#5): from its button; folders stay first; the choice is the
/// vault's.
#[test]
fn the_explorer_sorts_its_files() {
    use std::time::{Duration, SystemTime};
    let (dir, s) = vault("sort");
    std::fs::write(dir.join("zebra.md"), "z").unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(dir.join("zebra.md")).unwrap().set_modified(old).unwrap();
    let mut s = s;
    s.run("vault.refresh", &json!({})).unwrap();
    let names = |s: &mut Session| -> Vec<String> {
        let t = s.run("vault.tree", &json!({})).unwrap();
        t["tree"]["children"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(names(&mut s), ["sub", "A.md", "zebra.md"], "case doesn't count");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Sort Files").click();
    h.run();
    h.get_by_label("Name (Z to A)").click();
    h.run();
    assert_eq!(names(&mut h.state_mut().session), ["sub", "zebra.md", "A.md"]);
    let born = |name: &str| std::fs::metadata(dir.join(name)).and_then(|m| m.created()).ok();
    // (Not every file system dates a file's creation: some answer with its last change.)
    let dated = born("zebra.md") >= born("A.md");
    let created = dated.then_some(("createdNew", ["sub", "zebra.md", "A.md"]));
    let orders = [("modifiedOld", ["sub", "zebra.md", "A.md"]), ("modifiedNew", ["sub", "A.md", "zebra.md"])];
    for (order, want) in orders.into_iter().chain(created) {
        h.state_mut().run("files.setSort", json!({"order": order}));
        assert_eq!(names(&mut h.state_mut().session), want, "{order}");
    }
    let options = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(options.contains(if dated { "createdNew" } else { "modifiedNew" }), "{options}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The explorer's header: the vault's name, then icon buttons (new note, new folder, fold or
/// unfold every folder) where it had text buttons (owner's review, 2026-11-04).
#[test]
fn the_explorer_folds_every_folder_from_its_header() {
    let (dir, s) = vault("fold-all");
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("B").is_some(), "sub/ is open");
    h.get_by_label("Fold All").click();
    h.run();
    assert!(h.query_by_label("B").is_none(), "sub/ is folded");
    h.get_by_label("Unfold All").click();
    h.run();
    assert!(h.query_by_label("B").is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New folder");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The explorer's New note button creates `Untitled.md` and opens it; Delete asks first and
/// sends the note to the vault's trash.
#[test]
fn notes_are_created_and_deleted_from_the_explorer() {
    let (dir, s) = vault("manage");
    let mut h = harness(s);
    h.run();
    h.get_by_label("New note").click();
    h.run();
    assert!(dir.join("Untitled.md").exists());
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Untitled.md")));
    h.state_mut().panel_ask(Ask::Delete("A.md".into()));
    h.run();
    assert!(dir.join("A.md").exists(), "deleted before confirming");
    h.get_by_label("Delete").click();
    h.run();
    assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The explorer (#28): Alt+click selects, a row dragged onto a folder moves into it (with the
/// rows selected with it), deleting asks only when the setting says so.
#[test]
fn explorer_rows_are_selected_dragged_and_deleted() {
    let (dir, mut s) = vault("explorer-drag");
    std::fs::write(dir.join("C.md"), "").unwrap();
    s.run("vault.rebuildCache", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let selected =
        |h: &Harness<'static, App>| -> Vec<String> { h.state().session.explorer.selected.iter().cloned().collect() };
    h.state_mut().run("file.open", json!({"path": "A.md"}));
    h.run();
    h.get_by_label("C").click_modifiers(Modifiers::ALT);
    h.run();
    assert_eq!(selected(&h), ["C.md"], "the open note isn't taken along");
    h.state_mut().run("files.select", json!({"paths": ["A.md"], "mode": "add"}));
    h.run();
    assert_eq!(selected(&h), ["A.md", "C.md"]);
    // Dragged onto `sub`: both go.
    let (from, to) = (h.get_by_label("C").rect().center(), h.get_by_label("sub").rect().center());
    drag(&mut h, from, to);
    h.run();
    assert!(dir.join("sub/A.md").exists() && dir.join("sub/C.md").exists(), "moved into sub/");
    assert!(selected(&h).is_empty());

    // Without confirmation, at once.
    h.state_mut().session.run("files.setConfirmDelete", &json!({"value": false})).unwrap();
    h.state_mut().panel_ask(crate::shell::Ask::Delete("sub/C.md".into()));
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join(".trash/C.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #35, M11: a file's menu (a long press in the file explorer), as Obsidian's: its name, when
/// it was changed and made, and Make a copy among the rest.
#[test]
fn a_files_menu_shows_its_dates_and_makes_a_copy() {
    let (dir, s) = vault("file-menu");
    let mut h = harness(s);
    h.run();
    let row = top_most(&h, "A").rect().center();
    secondary_at(&mut h, row);
    for prefix in ["Last modified at ", "Created at "] {
        let by = egui_kittest::kittest::by().label_contains(prefix);
        assert!(h.query_all(by).next().is_some(), "{prefix}");
    }
    h.get_by_label("Make a copy").click();
    h.run();
    assert!(dir.join("A 1.md").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The note shown (another tab, a file opened) scrolls the file explorer to its row (owner's
/// request, 2026-11-14), about a third of the way down, without switching the left sidebar to
/// the explorer; switched to it later, the row is there.
#[test]
fn the_explorer_follows_the_note_shown_without_taking_the_sidebar() {
    let (dir, mut s) = vault("follow");
    for i in 0..80 {
        std::fs::write(dir.join(format!("N{i:02}.md")), "x\n").unwrap();
    }
    s.run("vault.refresh", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    // The explorer's row (the tab has the same name, in the title bar).
    let row = |h: &Harness<'_, App>, name: &str| {
        h.query_all_by_label(name).map(|n| n.rect()).find(|r| r.left() < 260.0 && r.top() > 60.0)
    };
    let panel = h.get_by_label("A").rect();
    let (top, bottom) = (panel.top(), 600.0 - 30.0);
    assert!(row(&h, "N70").is_none_or(|r| r.top() > bottom), "out of view at first");
    h.state_mut().run("file.open", json!({"path": "N70.md"}));
    h.run();
    let r = row(&h, "N70").expect("drawn");
    assert!(r.top() > top && r.bottom() < bottom, "in view: {r:?}");
    let third = top + (bottom - top) / 3.0;
    assert!((r.center().y - third).abs() < 60.0, "a third of the way down: {r:?}");

    // Another view in the sidebar: it stays; the explorer follows when it comes back.
    h.state_mut().run("workspace.showSearch", json!({}));
    h.run();
    h.state_mut().run("file.open", json!({"path": "N05.md"}));
    h.run();
    assert_eq!(h.state().session.workspace.left_view, pyrite_engine::LeftView::Search);
    h.state_mut().run("workspace.showFiles", json!({}));
    h.run();
    let r = row(&h, "N05").expect("drawn");
    assert!(r.top() > top && r.bottom() < bottom, "in view: {r:?}");

    // A row in view, clicked: the list doesn't move under the finger.
    let near = row(&h, "N08").expect("in view");
    h.get_all_by_label("N08").find(|n| n.rect() == near).unwrap().click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("N08.md")));
    assert_eq!(row(&h, "N08"), Some(near), "where it was");
    let _ = std::fs::remove_dir_all(&dir);
}

/// New folder, as Obsidian's (the owner's request, 2026-11-24): made at once as "Untitled",
/// its name edited in its row, selected whole; Enter renames it, Escape keeps its name.
#[test]
fn a_new_folder_is_named_in_its_row() {
    let (dir, s) = vault("new-folder");
    let mut h = harness(s);
    h.run();
    h.get_by_label("New folder").click();
    h.run();
    assert!(dir.join("Untitled").is_dir(), "made at once");
    let field = h.get_by_role(egui::accesskit::Role::TextInput);
    assert!(field.is_focused());
    assert_eq!(field.value().as_deref(), Some("Untitled"));
    // Typed to whatever has the keyboard: the field took it.
    h.event(egui::Event::Text("Projet".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(dir.join("Projet").is_dir() && !dir.join("Untitled").exists());
    assert!(h.query_by_role(egui::accesskit::Role::TextInput).is_none(), "named");

    h.get_by_label("New folder").click();
    h.run();
    h.event(egui::Event::Text("Autre".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(dir.join("Untitled").is_dir() && !dir.join("Autre").exists(), "Escape keeps its name");
    assert!(h.query_by_role(egui::accesskit::Role::TextInput).is_none(), "and ends the editing");
    let _ = std::fs::remove_dir_all(&dir);
}
