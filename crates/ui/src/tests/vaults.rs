//! Choosing a vault, on a desktop and on a phone.

use super::*;

/// Without a vault, "Open a vault…" shows the folder picker. Its field takes a path: the
/// folders completing it are listed, Tab goes into the one chosen, Enter opens it as the
/// vault (owner's request, 2026-10: the picker works from the keyboard).
#[test]
fn the_vault_picker_opens_a_folder() {
    let (dir, _) = vault("picker");
    std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.get_by_label("Open a vault…").click();
    h.run();
    assert!(h.state().picker.is_some());
    // A folder of our own: the home folder may hold anything.
    h.state_mut().browse(Some(dir.to_str().unwrap().to_string()));
    h.run();
    h.get_by_label("other");
    h.input_mut().events.push(egui::Event::Text("su".into()));
    h.run();
    assert!(h.query_by_label("other").is_none(), "only the folders holding \"su\"");
    h.key_press(Key::Tab);
    h.run();
    let input = h.state().picker.as_ref().unwrap().input.clone();
    assert!(input.ends_with(&format!("sub{}", std::path::MAIN_SEPARATOR)), "{input}");
    h.get_by_label("deeper");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().picker.is_none());
    assert_eq!(h.state().session.vault_root.as_deref(), Some(dir.join("sub").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A few frames, until the system's dialog (on its own thread) has answered.
fn wait_for_dialog(h: &mut Harness<'static, App>) {
    for _ in 0..100 {
        h.step();
        if h.state().picking.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
}

/// With the system's folder dialog, the picker offers it: the folder it gives opens as the
/// vault; cancelling it leaves the picker open. It runs on its own thread, so the window
/// keeps answering meanwhile.
#[test]
fn the_vault_picker_offers_the_system_dialog() {
    let mut h = harness(Session::new(sample_document()));
    h.state_mut().pick_folder = Some(|_| None);
    h.state_mut().browse(None);
    h.run();
    h.get_by_label("Open folder as vault…").click();
    wait_for_dialog(&mut h);
    assert!(h.state().picker.is_some() && h.state().session.vault_root.is_none());
    h.state_mut().pick_folder = Some(|_| {
        let (dir, _) = vault("system-dialog");
        Some(dir)
    });
    h.get_by_label("Open folder as vault…").click();
    wait_for_dialog(&mut h);
    assert!(h.state().picker.is_none());
    let root = h.state().session.vault_root.clone().unwrap();
    assert!(root.to_string_lossy().contains("system-dialog"), "{root:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The picker lists the vaults opened lately first: a click reopens one; "Remove from list"
/// forgets it (its folder stays).
#[test]
fn the_vault_picker_offers_the_recent_vaults() {
    let (dir, _) = vault("recent");
    let list = dir.with_extension("cache").join(pyrite_engine::recent::FILE);
    let _ = std::fs::remove_dir_all(list.parent().unwrap());
    let mut s = Session::new(sample_document());
    s.recent_vaults = Some(list.clone());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.vault_root = None;
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open a vault…").click();
    h.run();
    let name = dir.file_name().unwrap().to_str().unwrap().to_string();
    assert!(h.query_by_label("Recent vaults").is_some());
    h.get_all_by_label(&name).next().unwrap().click();
    h.run();
    assert!(h.state().picker.is_none());
    assert_eq!(h.state().session.vault_root.as_deref(), Some(dir.as_path()));
    // The left panel's vault switcher: Manage vaults… is the picker.
    h.get_by_label("Switch vault").click();
    h.run();
    h.get_by_label("Manage vaults…").click();
    h.run();
    assert!(h.query_by_label(&format!("{name}   (open)")).is_some());
    h.get_by_label("Remove from list").click();
    h.run();
    assert!(h.query_by_label("Recent vaults").is_none());
    assert!(dir.is_dir());
    let _ = std::fs::remove_dir_all(list.parent().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone (owner's bug, 2026-12-15), the vault picker fits the window: a recent vault
/// whose path is 200 characters long shows that path elided, its name and buttons stay on
/// the screen.
#[test]
fn on_a_phone_the_vault_picker_fits_a_long_path() {
    let base = temp_root().join(format!("pyrite-ui-long-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("d".repeat(60)).join("e".repeat(60)).join("f".repeat(60)).join("Coffre");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    assert!(dir.to_str().unwrap().chars().count() >= 200);
    let list = base.join("recent.json");
    let mut s = Session::new(sample_document());
    s.recent_vaults = Some(list);
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.vault_root = None;
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.state_mut().browse(None);
    h.run();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 900.0));
    for node in [h.get_by_label("Coffre"), h.get_by_label("Remove from list"), h.get_by_label("Create new vault…")] {
        let rect = node.rect();
        assert!(screen.contains_rect(rect), "{rect:?} is off the screen {screen:?}");
    }
    let path = h.get_by_label(dir.to_str().unwrap()).rect();
    assert!(screen.contains_rect(path), "the path {path:?} is off the screen {screen:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// On a wide window (1200 points), a recent vault in the picker is one row: its name, its path
/// and « Remove from list » lie side by side, not stacked as on a phone.
#[test]
fn on_a_wide_window_a_recent_vault_is_one_row() {
    let base = temp_root().join(format!("pyrite-ui-wide-row-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("Coffre");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    let mut s = Session::new(sample_document());
    s.recent_vaults = Some(base.join("recent.json"));
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.vault_root = None;
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    );
    h.state_mut().browse(None);
    h.run();
    let name = h.get_by_label("Coffre").rect();
    let path = h.get_by_label(dir.to_str().unwrap()).rect();
    let remove = h.get_by_label("Remove from list").rect();
    let same_row = |a: egui::Rect, b: egui::Rect| a.min.y < b.max.y && b.min.y < a.max.y;
    assert!(same_row(name, path) && same_row(path, remove), "one row: {name:?} {path:?} {remove:?}");
    assert!(name.max.x <= path.min.x && path.max.x <= remove.min.x, "in that order, left to right");
    let _ = std::fs::remove_dir_all(&base);
}

/// Found on a phone (2026-12-15): a vault whose files Android refused until the access to all
/// files came was only listed again then; its settings and saved tabs, never read, were later
/// written over. Given the access, the window reloads the vault: its tabs come back.
#[cfg(unix)]
#[test]
fn the_access_to_all_files_given_brings_the_vaults_tabs_back() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_root().join(format!("pyrite-ui-access-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".pyrite")).unwrap();
    std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
    let file = dir.join(".pyrite/workspace.json");
    std::fs::write(&file, r#"{"tabs": [{"path": "A.md"}], "active": 0}"#).unwrap();
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        // Run as root: nothing is refused.
        mode(0o644);
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.remember_workspace();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen().own_folders(vec![temp_root().join("pyrite-app-own")]),
    );
    h.state_mut().files_access_granted(false);
    h.run();
    assert!(h.state().session.tab_is_empty());
    mode(0o644);
    h.state_mut().files_access_granted(true);
    h.run();
    let titles: Vec<String> = h.state().session.tabs().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone's vault in the device's storage (#35, M35): without the system's access to all
/// files the window asks for it, says why, and Allow… asks the app to open the system's
/// setting; given, it doesn't ask any more. A vault in the app's own folders needs none.
#[test]
fn a_vault_outside_the_apps_folders_asks_for_access_to_all_files() {
    let (dir, s) = vault("files-access");
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen().own_folders(vec![temp_root().join("pyrite-app-own")]),
    );
    h.run();
    assert!(h.query_by_label("Access to your files").is_none(), "not told yet");
    h.state_mut().files_access_granted(false);
    h.run();
    h.get_by_label("Access to your files");
    h.get_by_label("Allow…").click();
    h.run();
    assert!(h.state_mut().take_files_access_request());
    assert!(!h.state_mut().take_files_access_request(), "once");
    h.state_mut().files_access_granted(true);
    h.run();
    assert!(h.query_by_label("Access to your files").is_none());

    // The app's own vault.
    let (dir2, s) = vault("files-access-own");
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen().own_folders(vec![dir2.clone()]),
    );
    h.state_mut().files_access_granted(false);
    h.run();
    assert!(h.query_by_label("Access to your files").is_none());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// Create new vault (#35, M35, as Obsidian's): on a computer, from the vault picker, in the
/// folder it names; the name typed, the window says which folder it makes; Enter makes the
/// vault and opens it. Escape goes back to the picker.
#[test]
fn a_new_vault_is_created_from_the_picker() {
    let (dir, s) = vault("new-vault");
    let mut h = harness(s);
    h.state_mut().browse(Some(dir.display().to_string()));
    h.run();
    h.get_by_label("Create new vault…").click();
    h.run();
    h.get_by_label("Create new vault");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Create new vault").is_none() && h.query_by_label("Open a vault").is_some(), "back");
    h.get_by_label("Create new vault…").click();
    h.run();
    h.event(egui::Event::Text("Projets".into()));
    h.run();
    let made = dir.join("Projets");
    h.get_by_label(&format!("Pyrite creates the folder {}.", made.display()));
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().picker.is_none(), "done");
    assert_eq!(h.state().session.vault_root.as_deref(), Some(made.as_path()));
    assert!(made.join(".pyrite").is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone, a new vault goes in the device's storage (recommended) or the app's own folder.
/// The device's needs the access to all files: without it, Create asks for it and makes
/// nothing; the app's folder needs none.
#[test]
fn a_phones_new_vault_goes_in_its_device_or_app_storage() {
    let (dir, s) = vault("new-vault-phone");
    let (device, own) = (dir.join("Documents"), dir.join("own"));
    std::fs::create_dir_all(&own).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s)
            .touch_screen()
            .own_folders(vec![own.clone(), dir.clone()])
            .vault_places(Some(device.clone()), Some(own.clone())),
    );
    h.state_mut().files_access_granted(false);
    h.state_mut().browse(None);
    h.run();
    h.get_by_label("Create new vault…").click();
    h.run();
    h.event(egui::Event::Text("Carnet".into()));
    h.run();
    h.get_by_label("Device storage");
    h.get_by_label("Create").click();
    h.run();
    assert!(h.state_mut().take_files_access_request(), "the access asked");
    assert!(!device.exists(), "nothing made");
    h.get_by_label("App storage").click();
    h.run();
    h.get_by_label("Create").click();
    h.run();
    let made = own.join("Carnet");
    assert_eq!(h.state().session.vault_root.as_deref(), Some(made.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}
