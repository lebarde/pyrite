//! A note as a file: saved, renamed, moved, merged, split, deleted, and the questions asked
//! before.

use super::*;

/// Leaving the app saves the open note at once, without a frame: Android suspends the window
/// and runs none (the phone's bug, 2026-12-15: text typed, then Home within 2 s, was lost).
#[test]
fn leaving_saves_the_typed_note_without_a_frame() {
    let (dir, mut s) = vault("leave");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().session.run("caret.docEnd", &json!({})).unwrap();
    h.state_mut().session.run("text.insert", &json!({"text": " beta"})).unwrap();
    // No frame runs here: the save on leaving must not wait for one.
    h.state_mut().save_on_exit();
    let on_disk = std::fs::read_to_string(dir.join("A.md")).unwrap();
    assert!(on_disk.contains("alpha beta"), "{on_disk:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// File recovery: Open Local History lists the note's snapshots and puts one back.
#[test]
fn local_history_restores_a_snapshot() {
    let (dir, mut s) = vault("history");
    s.snapshots = Some(dir.join(".cache-recovery"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " beta"})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("recovery.list", json!({}));
    h.run();
    // The note before Pyrite saved it (the save itself is within the 5-minute interval, and
    // is the file on disk anyway).
    let n = h.state().history.as_ref().map(|w| w.snapshots.len());
    assert_eq!(n, Some(1));
    let oldest = h.state().history.as_ref().and_then(|w| w.snapshots.last().map(|s| s.0));
    h.state_mut().history.as_mut().unwrap().selected = oldest;
    h.run();
    h.get_by_label("Restore this version").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    assert!(h.state().history.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Rename »: renaming shows the current name (greyed) and the new name selected
/// whole, so typing replaces it; no JSON. F2 asks the same about the open note.
#[test]
fn rename_asks_for_a_name_not_json() {
    let (dir, mut s) = vault("rename-dialog");
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press(Key::F2);
    h.run();
    h.run();
    assert!(h.state().palette.is_none(), "no JSON form");
    let r = h.state().rename.as_ref().expect("the dialog");
    assert_eq!((r.from.as_str(), r.name.as_str()), ("sub/B.md", "B"));
    // The new name is selected: typing replaces it.
    h.event(egui::Event::Text("Bee".into()));
    h.run();
    assert_eq!(h.state().rename.as_ref().map(|r| r.new_name.as_str()), Some("Bee"));
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().rename.is_none());
    assert!(dir.join("sub/Bee.md").exists() && !dir.join("sub/B.md").exists());
    // From the explorer's menu, about another note.
    h.state_mut().panel_ask(Ask::Rename("A.md".into()));
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().rename.is_none() && dir.join("A.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Rename »: the note's name shows on top as an H1 title, without `.md`; editing
/// it renames the file (Escape gives up); the setting hides it.
#[test]
fn the_inline_title_renames_the_note() {
    let (dir, mut s) = vault("inline-title");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let rect = h.state().editor.title_rect.expect("a title on top");
    click(&mut h, rect.center());
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("Alpha".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(dir.join("Alpha.md").exists() && !dir.join("A.md").exists());
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha", "the text is untouched");
    assert!(!h.state().session.tab.dirty);
    h.state_mut().run("appearance.toggleInlineTitle", json!({"value": false}));
    h.state_mut().editor.title_rect = None;
    h.run();
    assert!(h.state().editor.title_rect.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « File name: a slash must not be typed in » — a `/` (or `:`…) typed
/// in the title never entered it; before, the rename failed on Enter and the title went
/// back to the old name, losing what was typed.
#[test]
fn the_inline_title_refuses_a_slash() {
    let (dir, mut s) = vault("title-slash");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let rect = h.state().editor.title_rect.expect("a title on top");
    click(&mut h, rect.center());
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("Plan/B".into()));
    h.run();
    h.event(egui::Event::Text(": v2".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(dir.join("PlanB v2.md").exists(), "renamed without the refused characters");
    assert!(!dir.join("A.md").exists() && !dir.join("Plan").exists());
    if cfg!(windows) {
        // (Windows has no such names.)
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // A name made elsewhere with a `:` stays as it is when the title is only visited.
    std::fs::write(dir.join("Q: old.md"), "text").unwrap();
    h.state_mut().run("vault.refresh", json!({}));
    h.state_mut().run("file.open", json!({"path": "Q: old.md"}));
    h.run();
    let rect = h.state().editor.title_rect.expect("a title on top");
    click(&mut h, rect.center());
    h.run();
    click(&mut h, rect.center() + egui::vec2(0.0, 120.0));
    h.run();
    h.run();
    assert!(dir.join("Q: old.md").exists(), "not renamed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mod+O: the Quick Switcher finds a note by name, Enter opens it.
#[test]
fn the_quick_switcher_opens_a_note() {
    let (dir, s) = vault("switcher");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes));
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("b");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("sub/B.md")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Typing in a note with a file saves it once typing pauses.
#[test]
fn notes_are_saved_after_a_pause_in_typing() {
    let (dir, mut s) = vault("autosave");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.step();
    assert!(h.state().session.tab.dirty);
    h.input_mut().time = Some(11.0);
    h.step();
    assert!(h.state().session.tab.dirty, "saved too early");
    h.input_mut().time = Some(12.5);
    h.step();
    assert!(!h.state().session.tab.dirty);
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha!\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command run from the palette's form of parameters is the window's like any other: its
/// edit is saved once typing pauses (it bypassed the window's rules, and stayed unsaved).
#[test]
fn an_edit_from_the_palettes_form_is_saved_after_a_pause() {
    let (dir, mut s) = vault("form-autosave");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.state_mut().ask_params("text.insert", r#"{"text": "?"}"#);
    h.run();
    h.key_press(Key::Enter);
    h.step();
    assert!(h.state().palette.is_none(), "the form ran and closed");
    assert!(h.state().session.tab.dirty);
    h.input_mut().time = Some(12.5);
    h.step();
    assert!(!h.state().session.tab.dirty);
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\nalpha?\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « A note changed outside Pyrite »: autosave never writes over a change made
/// by another program; the window asks, and "Keep both" keeps each version.
#[test]
fn autosave_asks_before_overwriting_an_outside_change() {
    let (dir, mut s) = vault("outside");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.event(egui::Event::Text("!".into()));
    h.step();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("A.md"), "theirs\n").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
    std::fs::File::options().write(true).open(dir.join("A.md")).unwrap().set_modified(later).unwrap();
    h.input_mut().time = Some(12.5);
    h.step();
    h.step();
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "theirs\n");
    assert!(h.state().session.disk.conflict.is_some());
    h.get_by_label("Keep both").click();
    h.run();
    assert!(h.state().session.disk.conflict.is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "theirs");
    let copies: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str().map(String::from))
        .filter(|n| n.contains("(conflict"))
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read_to_string(dir.join(&copies[0])).unwrap(), "# A\nalpha!\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-10): New Note puts the caret in the inline title with its name
/// selected; typing replaces "Untitled", Enter renames the file.
#[test]
fn a_new_note_selects_its_title() {
    let (dir, s) = vault("newtitle");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::N);
    h.run();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Untitled.md")));
    h.input_mut().events.push(egui::Event::Text("Plan".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let s = &h.state().session;
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("Plan.md")), "{:?}", s.tab.path);
    assert!(dir.join("Plan.md").exists() && !dir.join("Untitled.md").exists());
    assert_eq!(s.tab.doc.plain_text(), "", "nothing was typed in the note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bugs (2026-12-07): a name typed in the note's title, then a click elsewhere (a note
/// of the explorer, the note's own text) renames the note it was typed for.
#[test]
fn a_name_typed_in_the_title_is_kept_on_a_click_elsewhere() {
    let (dir, mut s) = vault("title-click");
    // Notes no link names (a renamed note named by a link asks about its links).
    std::fs::write(dir.join("C.md"), "# C\ngamma\n").unwrap();
    std::fs::write(dir.join("D.md"), "delta\n").unwrap();
    s.run("vault.rebuildCache", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.run();
    let retitle = |h: &mut Harness<'static, App>, name: &str| {
        let title = h.state().editor.title_rect.expect("a title");
        click(h, title.center());
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run();
        h.input_mut().events.push(egui::Event::Text(name.into()));
        h.run();
    };
    // A click on the note's own text.
    retitle(&mut h, "C2");
    let text = h.state().editor.caret_on_screen(&h.state().session.tab.doc, pyrite_engine::model::Pos::new(1, 2));
    click(&mut h, text.expect("on screen").center());
    h.run();
    h.run();
    assert!(dir.join("C2.md").exists(), "renamed on a click in its text");
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("C2.md")));
    // A click on another note of the explorer.
    retitle(&mut h, "C3");
    let row = h.query_all_by_label("D").map(|n| n.rect()).find(|r| r.left() < 260.0).expect("D's row");
    click(&mut h, row.center());
    h.run();
    h.run();
    assert!(dir.join("C3.md").exists(), "renamed on a click in the explorer");
    assert!(dir.join("D.md").exists(), "the note opened keeps its name");
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("D.md")), "and is open");
    assert!(!h.state().dialog_open());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-03): a confirmation opens with its default button focused, so
/// Enter confirms; Tab then Enter takes the other button (Pyrite works with the keyboard alone).
#[test]
fn confirmations_have_their_default_button_focused() {
    let (dir, s) = vault("confirmfocus");
    let mut h = harness(s);
    h.run();
    h.state_mut().confirm_delete = Some((vec!["A.md".into()], json!({"path": "A.md"})));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join("A.md").exists(), "Tab, Enter: Cancel");
    h.state_mut().confirm_delete = Some((vec!["A.md".into()], json!({"path": "A.md"})));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().confirm_delete.is_none());
    assert!(!dir.join("A.md").exists(), "Enter: Delete");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (found on the phone, 2026-12-15): the palette preselects the last command, so
/// palette and Enter deleted the open note. Deleting a file asks first, from the palette too;
/// Escape cancels and the file stays.
#[test]
fn deleting_from_the_palette_asks_first() {
    let (dir, mut s) = vault("palettedelete");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().expect("the palette's field").type_text("Delete file");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.is_none());
    assert_eq!(h.state().confirm_delete.as_ref().map(|(names, _)| names.clone()), Some(vec!["A.md".to_string()]));
    assert!(dir.join("A.md").exists(), "not yet deleted");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join("A.md").exists(), "Escape: Cancel");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The dialog's Delete (its default button, so Enter) sends the file to the vault's .trash, and
/// the note's own run keeps its effects (the tab closes).
#[test]
fn the_delete_dialog_moves_the_file_to_the_trash() {
    let (dir, mut s) = vault("deletedialog");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.delete", json!({"path": "A.md"}));
    h.run();
    assert!(h.state().confirm_delete.is_some() && dir.join("A.md").exists());
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().confirm_delete.is_none());
    assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists(), "Enter: Delete, to .trash");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Don't ask again" in the delete dialog turns Confirm file deletion off, so the next delete
/// runs at once.
#[test]
fn dont_ask_again_turns_the_confirmation_off() {
    let (dir, mut s) = vault("dontaskdelete");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.delete", json!({"path": "A.md"}));
    h.run();
    h.get_by_label("Don't ask again").click();
    h.run();
    // Clicked, not Enter: the checkbox has the keyboard now.
    h.get_by_label("Delete").click();
    h.run();
    assert!(!dir.join("A.md").exists() && dir.join(".trash/A.md").exists());
    assert!(!h.state().session.options.confirm_delete, "the setting is off");
    h.state_mut().run("file.delete", json!({"path": "sub/B.md"}));
    h.run();
    assert!(h.state().confirm_delete.is_none() && dir.join(".trash/B.md").exists(), "no dialog this time");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Default file to open: choosing a specific file lets the user pick the note; the other
/// choices pick nothing.
#[test]
fn a_specific_default_file_is_picked() {
    let (dir, s) = vault("startupfile");
    let mut h = harness(s);
    h.run();
    h.state_mut().run("files.setDefaultFile", json!({"open": "daily"}));
    h.run();
    assert!(h.state().palette.is_none(), "nothing to pick");
    h.state_mut().run("files.setDefaultFile", json!({"open": "file"}));
    h.run();
    let items = h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone());
    assert_eq!(items, Some(vec!["sub/B.md".to_string(), "A.md".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Delete attachments with the note asks (Obsidian 1.15.1's default): once the note is deleted,
/// the window asks whether the attachments only it used go too; Enter deletes them, Escape
/// keeps them.
#[test]
fn deleting_a_note_asks_about_its_attachments() {
    let (dir, mut s) = vault("askattach");
    for f in ["a.png", "b.png"] {
        std::fs::write(dir.join(f), b"png").unwrap();
    }
    std::fs::write(dir.join("C.md"), "![[a.png]]").unwrap();
    std::fs::write(dir.join("D.md"), "![[b.png]]").unwrap();
    s.run("vault.rebuildCache", &json!({})).unwrap();
    s.run("files.setConfirmDelete", &json!({"value": false})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.delete", json!({"path": "C.md"}));
    h.run();
    assert_eq!(h.state().question, Some(crate::dialogs::Question::DeleteAttachments(vec!["a.png".into()])));
    h.get_by_label("Also delete the attachments that only this note used?");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().question.is_none() && !dir.join("a.png").exists() && dir.join(".trash/a.png").exists());
    h.state_mut().run("file.delete", json!({"path": "D.md"}));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().question.is_none() && dir.join("b.png").exists(), "Escape keeps them");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Automatically update internal links is off (Obsidian 1.15.1's default): a rename asks
/// whether the links follow, with Update focused; Escape leaves them.
#[test]
fn a_rename_asks_whether_the_links_follow() {
    let (dir, s) = vault("asklinks");
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.rename", json!({"from": "A.md", "to": "N.md"}));
    h.run();
    assert_eq!(h.state().question, Some(crate::dialogs::Question::UpdateLinks { links: 1, notes: 1 }));
    h.get_by_label("Update 1 link to the new place?");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().question.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("sub/B.md")).unwrap(), "see [[N]]\n");
    h.state_mut().run("file.rename", json!({"from": "N.md", "to": "O.md"}));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().question.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("sub/B.md")).unwrap(), "see [[N]]\n", "Escape leaves them");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Note composer's Confirm file merge (#35, M34), on as in Obsidian: the window asks first;
/// Cancel keeps both notes, Merge merges.
#[test]
fn a_merge_is_confirmed_first() {
    let (dir, mut s) = vault("confirm-merge");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.merge", json!({"path": "sub/B.md"}));
    h.run();
    h.get_by_label("Merge “A” into “B”?");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(dir.join("A.md").exists() && h.query_by_label("Merge “A” into “B”?").is_none());
    h.state_mut().run("file.merge", json!({"path": "sub/B.md"}));
    h.run();
    h.get_by_label("Merge").click();
    h.run();
    assert!(!dir.join("A.md").exists());
    assert!(std::fs::read_to_string(dir.join("sub/B.md")).unwrap().contains("alpha"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Export to PDF from the window asks for its options first, as Obsidian does; Escape asks no
/// more; the choices are kept for the next time.
#[test]
fn export_to_pdf_asks_for_its_options() {
    let (dir, mut s) = vault("export-pdf");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.exportPdf", json!({}));
    h.run();
    assert!(!dir.join("A.pdf").exists(), "it asks first");
    h.get_by_label("Landscape").click();
    h.run();
    h.get_by_label("Page numbers").click();
    h.run();
    use egui_kittest::kittest::NodeT;
    let is_button = |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == egui::accesskit::Role::Button;
    h.query_all_by_label("Export to PDF").rfind(is_button).unwrap().click();
    h.run();
    let pdf = String::from_utf8_lossy(&std::fs::read(dir.join("A.pdf")).unwrap()).into_owned();
    assert!(pdf.contains("/MediaBox [0 0 841.89 595.28]"), "on its side");
    assert!(h.query_by_label("Page numbers").is_none(), "the dialog closed");
    // Again: the same choices, ticked; Escape closes without exporting.
    std::fs::remove_file(dir.join("A.pdf")).unwrap();
    h.state_mut().run("file.exportPdf", json!({}));
    h.run();
    assert_eq!(NodeT::accesskit_node(&h.get_by_label("Landscape")).toggled(), Some(egui::accesskit::Toggled::True));
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Page numbers").is_none() && !dir.join("A.pdf").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-12): Move File asks where with the same folder list from the
/// palette as from a file's menu (it gave a form of its parameters).
#[test]
fn move_file_asks_for_a_folder_from_the_palette_as_from_the_menu() {
    let (dir, mut s) = vault("movepicker");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("vault.moveFile", json!({}));
    h.run();
    let folders = |h: &Harness<'static, App>| {
        h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| (c.command, c.folders, c.items.clone()))
    };
    let (command, is_folders, items) = folders(&h).expect("a folder to choose");
    assert_eq!((command, is_folders), ("vault.moveFile", true));
    assert!(items.iter().any(|f| f == "sub"), "{items:?}");
    h.state_mut().palette = None;
    h.state_mut().ask_move("A.md".into());
    h.run();
    assert_eq!(folders(&h).map(|f| (f.0, f.1)), Some(("vault.moveFile", true)), "the menu's is the same");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Open a File from Outside the Vault, from the palette: the system's file dialog asks, the
/// file it gives opens in a tab; cancelled, nothing happens.
#[test]
fn a_file_from_outside_opens_through_the_system_dialog() {
    let (dir, s) = vault("outside-dialog");
    let mut h = harness(s);
    h.state_mut().pick_file = Some(|_| None);
    h.state_mut().run("file.openOutside", json!({}));
    for _ in 0..100 {
        h.step();
        if h.state().picking_file.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(h.state().session.tab_is_empty(), "cancelled: nothing opened");
    h.state_mut().pick_file = Some(|_| {
        let file = temp_root().join(format!("pyrite-ui-outside-{}.md", std::process::id()));
        std::fs::write(&file, "from elsewhere").unwrap();
        Some(file)
    });
    h.state_mut().run("file.openOutside", json!({}));
    for _ in 0..100 {
        h.step();
        if h.state().picking_file.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    let path = h.state().session.tab.path.clone().expect("the file opened");
    assert!(path.to_string_lossy().contains("pyrite-ui-outside"), "{path:?}");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Quick Switcher, as Obsidian's on a phone (#35, M14): a name no note has offers a last
/// row that creates it (in the folder typed before a `/`), the only row Enter takes; a name
/// that exists doesn't.
#[test]
fn the_quick_switcher_creates_a_note_it_doesnt_find() {
    let (dir, s) = vault("switcher-create");
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("A");
    h.run();
    assert!(h.query_by_label("Create A").is_none(), "A exists");
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("lbum/Idea");
    h.run();
    h.get_by_label("Create Idea");
    h.key_press(Key::Enter);
    h.run();
    assert!(dir.join("Album/Idea.md").is_file());
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Album/Idea.md")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Quick Switcher lists the names links give that no note has (#35, M16, Show existing only
/// off), as Obsidian: picked, the note is made; a picture shows with its own icon.
#[test]
fn the_quick_switcher_offers_a_linked_name_not_created() {
    let (dir, mut s) = vault("switcher-unresolved");
    std::fs::write(dir.join("Links.md"), "[[Zebra crossing]]").unwrap();
    std::fs::write(dir.join("zebra.png"), "").unwrap();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("zebra");
    h.run();
    // The picture: in the file explorer, and in the Quick Switcher.
    assert_eq!(h.query_all_by_label("zebra.png").count(), 2);
    assert!(h.query_by_label("Create zebra").is_some(), "the name typed is still offered");
    h.get_by_label("Zebra crossing").click();
    h.run();
    assert!(dir.join("Zebra crossing.md").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Moving a file (the owner's request, 2026-11-24): the arrows write the folder reached in the
/// field, the list staying as it was; typed on, a folder the vault hasn't is a last row that
/// asks before creating it, showing it whole and what moves; Escape goes back to the field,
/// Enter creates it and moves the file into it.
#[test]
fn moving_a_file_creates_the_folder_typed_once_confirmed() {
    let (dir, mut s) = vault("move-new-folder");
    std::fs::create_dir_all(dir.join("01_projets")).unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().ask_move(dir.join("A.md").display().to_string());
    h.run();
    let folders = |h: &Harness<'_, App>| {
        h.state().palette.as_ref().and_then(|p| p.choices.as_ref()).map(|c| c.items.clone()).unwrap_or_default()
    };
    let at = folders(&h).iter().position(|f| f == "01_projets").expect("listed");
    for _ in 0..at {
        h.key_press(Key::ArrowDown);
        h.run();
    }
    let query = |h: &Harness<'_, App>| h.state().palette.as_ref().map(|p| p.query.clone());
    assert_eq!(query(&h).as_deref(), Some("01_projets/"));
    assert!(h.query_all_by_label("sub").count() >= 2, "the list as it was (and the explorer)");
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("mon-nouveau-projet");
    h.run();
    assert_eq!(query(&h).as_deref(), Some("01_projets/mon-nouveau-projet"));
    h.get_by_label("Create folder 01_projets/mon-nouveau-projet/");
    h.key_press(Key::Enter);
    h.run();
    h.get_by_label("Create this folder and move A.md into it?");
    h.get_by_label("01_projets/mon-nouveau-projet/");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(query(&h).as_deref(), Some("01_projets/mon-nouveau-projet"), "back to the field");
    assert!(!dir.join("01_projets/mon-nouveau-projet").exists());
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(dir.join("01_projets/mon-nouveau-projet/A.md").is_file());
    assert!(h.state().palette.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Split Note by Headings asks first (owner's request, 2026-12-14): the notes it will make
/// are named; Cancel leaves everything, Split splits.
#[test]
fn a_split_is_confirmed_first() {
    let (dir, mut s) = vault("confirm-split");
    std::fs::write(dir.join("Cours.md"), "Intro\n\n## Bach\nCantates\n\n## Mozart\nRequiem").unwrap();
    s.run("file.open", &json!({"path": "Cours.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.state_mut().run("file.splitByHeadings", json!({}));
    h.run();
    h.get_by_label("Split “Cours” into these notes, in its folder?");
    h.get_by_label("• Bach");
    h.get_by_label("• Mozart");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(!dir.join("Bach.md").exists() && h.query_by_label("• Bach").is_none());
    h.state_mut().run("file.splitByHeadings", json!({}));
    h.run();
    h.get_by_label("Split").click();
    h.run();
    assert_eq!(std::fs::read_to_string(dir.join("Bach.md")).unwrap(), "Cantates");
    assert_eq!(std::fs::read_to_string(dir.join("Mozart.md")).unwrap(), "Requiem");
    assert_eq!(h.state().session.tab.doc.plain_text(), "Intro\n\n[[Bach]]\n\n[[Mozart]]");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The name of a file moved, as the confirmation shows it: after the last `/`, or the last `\`
/// of a Windows path (the question named the whole path there).
#[test]
fn a_moved_files_name_is_its_last_part_on_every_system() {
    use crate::palette::moved;
    assert_eq!(moved(&json!({"from": "/vault/A.md"})), Some(Some("A.md".to_string())));
    assert_eq!(moved(&json!({"from": r"C:\Users\me\Vault\A.md"})), Some(Some("A.md".to_string())));
    assert_eq!(moved(&json!({"paths": [r"D:\Notes\B.md"]})), Some(Some("B.md".to_string())));
    assert_eq!(moved(&json!({"paths": ["a.md", "b.md"]})), Some(None));
}
