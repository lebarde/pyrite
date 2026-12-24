//! What surrounds the notes: title bar, ribbon, status bar, zoom, full screen, extra windows, and
//! what the window does at rest.

use super::*;

/// Every node the UI asks the theme for is in the style tree's vocabulary: the editor in
/// each view, the panels, the palette.
#[test]
fn the_ui_only_paints_nodes_of_the_vocabulary() {
    let dir = fresh_dir("vocab");
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    let note =
        "---\ntags: [a]\ndue: 2026-11-05\n---\n# Title\n[[Other]] #tag\n- [x] done\n| a | b |\n|---|---|\n| 1 | 2 |";
    std::fs::write(dir.join("Note.md"), note).unwrap();
    std::fs::write(dir.join("Other.md"), "back to [[Note]]").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("Note.md").to_str().unwrap()})).unwrap();
    s.run("workspace.showProperties", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    for mode in ["source", "reading", "livePreview"] {
        h.state_mut().session.run("workspace.setViewMode", &json!({"mode": mode})).unwrap();
        h.run();
    }
    h.state_mut().session.run("select.all", &json!({})).unwrap();
    h.state_mut().session.run("workspace.newTab", &json!({})).unwrap();
    h.run();
    h.state_mut().session.run("workspace.prevTab", &json!({})).unwrap();
    h.state_mut().palette = Some(Palette::default());
    h.run();
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mod+= and Mod+- zoom the whole window, Mod+0 puts it back; over the graph, they zoom the graph
/// instead. Keep the Window on Top asks the window to.
#[test]
fn the_window_zooms_and_stays_on_top() {
    let (dir, mut s) = vault("winzoom");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
    h.run();
    assert_eq!(h.state().session.appearance.zoom, 1.1);
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 0.001, "{}", h.ctx.zoom_factor());
    // `+` with Mod, Shift or not (an AZERTY keyboard's, the keypad's), zooms in too.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Plus);
    h.run();
    assert_eq!(h.state().session.appearance.zoom, 1.25);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
    h.run();
    assert!(h.state().session.appearance.zoom > 1.25, "{}", h.state().session.appearance.zoom);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Minus);
    h.run();
    assert_eq!(h.state().session.appearance.zoom, 0.9);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    assert!((h.ctx.zoom_factor() - 1.0).abs() < 0.001);
    // Over the graph, the graph zooms and the window stays.
    h.state_mut().session.run("graph.openGlobal", &json!({})).unwrap();
    h.run_steps(5);
    let before = h.state().graph.zoom();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
    h.run_steps(30);
    assert_eq!(h.state().session.appearance.zoom, 1.0);
    assert!(h.state().graph.zoom() > before * 1.2, "the graph zoomed");
    h.state_mut().session.run("window.toggleAlwaysOnTop", &json!({})).unwrap();
    h.run_steps(1);
    let asked = h
        .output()
        .viewport_output
        .values()
        .any(|v| v.commands.contains(&egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop)));
    assert!(asked || h.state().on_top, "the window is asked to stay on top");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug: F11 asks the window for full screen, the panels staying; Mod+F11, Shift+F11 or both
/// go to Focus Mode: only the note shows, its other paragraphs dimmed when asked; Escape leaves
/// it.
#[test]
fn focus_mode_shows_only_the_note() {
    let (dir, mut s) = vault("focusmode");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("focus.setDimParagraphs", &json!({"value": true})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("New Note");
    h.key_press(Key::F11);
    h.run();
    assert!(h.state().session.workspace.fullscreen && !h.state().session.focus_mode(), "F11 alone");
    h.get_by_label("New Note");
    h.key_press(Key::F11);
    h.run();
    for mods in [Modifiers::SHIFT, Modifiers::COMMAND | Modifiers::SHIFT] {
        h.key_press_modifiers(mods, Key::F11);
        h.run();
        assert!(h.state().session.focus_mode(), "{mods:?}");
        h.key_press(Key::Escape);
        h.run();
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::F11);
    h.run();
    assert!(h.state().session.focus_mode());
    let asked =
        h.output().viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Fullscreen(true)));
    assert!(asked || h.state().fullscreen, "the window is asked for full screen");
    assert!(h.query_by_label("New Note").is_none(), "no toolbar");
    assert!(h.query_by_label("Backlinks").is_none(), "no panels");
    assert!(h.state().editor.dim);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().session.workspace.fullscreen);
    h.get_by_label("New Note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The status bar puts a line between its parts only, and shows a note's word count and view
/// only for a note (owner's review, 2026-11-04: a line after the view led to nothing, and the
/// graph showed "0 words · Source").
#[test]
fn the_status_bar_shows_what_belongs_to_the_tab() {
    let (dir, mut s) = vault("status");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    s.status.clear();
    let mut h = harness(s);
    h.run();
    assert_eq!(h.state().status_parts(), ["2 words", "Live Preview"]);
    h.state_mut().session.status = "Saved".into();
    assert_eq!(h.state().status_parts(), ["2 words", "Live Preview", "Saved"]);
    h.state_mut().session.status.clear();
    h.state_mut().run("graph.openGlobal", json!({}));
    h.run_steps(3);
    assert!(h.state().status_parts().is_empty(), "{:?}", h.state().status_parts());
    h.state_mut().run("workspace.newTab", json!({}));
    h.run();
    assert!(h.state().status_parts().is_empty(), "{:?}", h.state().status_parts());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The shortcut hints keep clear of the status bar's left end in a narrow window: only those
/// that fit are shown (seen on 2026-12-14 at 800 points: « Live Preview » ran into the first
/// hint, egui's spacing between widgets having gone uncounted).
#[test]
fn the_hints_leave_the_status_bars_left_end_clear() {
    for width in (640..=1000).step_by(30) {
        let (dir, mut s) = vault(&format!("hints-{width}"));
        s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
        let mut h = Harness::builder().with_size(egui::vec2(width as f32, 500.0)).build_ui_state(frame, App::new(s));
        h.run();
        let left_end = h.get_by_label("Live Preview").rect().right();
        let first_hint = h.query_all_by_label_contains("Ctrl+").map(|n| n.rect().left()).fold(f32::MAX, f32::min);
        // At least a separator's room: they ran 4.5 points apart before.
        let gap = first_hint - left_end;
        assert!(gap >= 12.0, "{width}: the hints start {gap} points after the view's name");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The status bar's view is Obsidian's editing status (#35, M27): a click lists the views, the
/// one shown checked, and the one picked shows.
#[test]
fn the_status_bar_changes_the_view() {
    let (dir, mut s) = vault("status-mode");
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Live Preview").click();
    h.run();
    h.get_by_label("Source").click();
    h.run();
    assert_eq!(h.state().session.appearance.mode, Mode::Source);
    assert!(h.state().status_parts().iter().any(|p| p == "Source"), "{:?}", h.state().status_parts());
    h.get_by_label("Source").click();
    h.run();
    h.get_by_label("Reading").click();
    h.run();
    assert_eq!(h.state().session.appearance.mode, Mode::Reading);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Merged top bar »: one bar at the top holds the left panel's toggle, the
/// tabs and the right panel's toggle; the toggles collapse the panels (commands) and the
/// ribbon stays, down the left side under the left toggle, with Settings and Help at its
/// foot while the panel is collapsed.
#[test]
fn the_title_bar_holds_the_tabs_and_the_panel_toggles() {
    let (dir, mut s) = vault("titlebar");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let bar = h.state().title_rect.unwrap().bottom();
    // The tab is in the title bar, right of the explorer (the explorer has an "A" too).
    let tab_of = |h: &Harness<'static, App>| {
        let top: Vec<egui::Rect> =
            h.get_all_by_label("A").map(|n| n.rect()).filter(|r| r.bottom() <= bar + 0.5).collect();
        assert_eq!(top.len(), 1, "{top:?}");
        top[0]
    };
    let tab = tab_of(&h);
    assert!(tab.bottom() <= bar + 0.5, "the tab {tab:?} is in the title bar ({bar})");
    assert!(tab.left() > 200.0, "{tab:?}");
    let new_tab = h.get_by_label("New tab").rect();
    assert!(new_tab.bottom() <= bar + 0.5);
    // The left toggle is above the ribbon, whose buttons run down.
    let toggle = h.get_by_label("Toggle Left Sidebar").rect();
    let ribbon: Vec<egui::Rect> = ["New Note", "Undo", "Redo", "Open Quick Switcher", "Open Today's Daily Note"]
        .iter()
        .map(|l| h.get_by_label(l).rect())
        .collect();
    assert!(toggle.bottom() <= bar + 0.5);
    for (above, below) in std::iter::once(&toggle).chain(&ribbon).zip(&ribbon) {
        assert!((above.center().x - below.center().x).abs() < 1.0, "{above:?} over {below:?}");
        assert!(above.bottom() <= below.top(), "{above:?} over {below:?}");
    }
    for label in ["New Canvas", "Open Command Palette", "Open Graph", "Toggle Right Sidebar", "Toggle Reading View"] {
        h.get_by_label(label);
    }
    // Settings and Help: once each, at the left panel's foot.
    assert_eq!(h.get_all_by_label("Open Settings").count(), 1);
    assert!(h.get_by_label("Open Help").rect().top() > 400.0);
    // Collapse the left panel: the ribbon stays, Settings and Help go to its foot.
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    assert!(!h.state().session.workspace.left_sidebar);
    assert!(h.query_by_label("Manage vaults…").is_none());
    let foot = h.get_by_label("Open Settings").rect();
    assert!((foot.center().x - toggle.center().x).abs() < 1.0 && foot.top() > 400.0, "{foot:?}");
    assert!((h.get_by_label("New Note").rect().center().x - toggle.center().x).abs() < 1.0);
    // The tab follows its pane, now along the ribbon.
    assert!(tab_of(&h).left() < 160.0);
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    assert!(h.state().session.workspace.left_sidebar);
    h.get_by_label("Toggle Right Sidebar").click();
    h.run();
    assert!(!h.state().session.workspace.right_sidebar);
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Panes side by side both have their tabs in the title bar; a pane under another keeps
/// its own tab bar.
#[test]
fn panes_along_the_top_have_their_tabs_in_the_title_bar() {
    let (dir, mut s) = vault("titlebar-panes");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.splitVertical", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let bar = h.state().title_rect.unwrap().bottom();
    // The New Tab buttons (square; the split's empty tab is called "New tab" too).
    let buttons = |h: &Harness<'static, App>| -> Vec<egui::Rect> {
        h.get_all_by_label("New tab").map(|n| n.rect()).filter(|r| r.width() < 40.0).collect()
    };
    let tops = buttons(&h);
    assert_eq!(tops.len(), 2);
    assert!(tops.iter().all(|r| r.bottom() <= bar + 0.5), "{tops:?}");
    h.state_mut().session.run("workspace.splitHorizontal", &json!({})).unwrap();
    h.run();
    let mut all = buttons(&h);
    all.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(all.len(), 3);
    assert!(all[1].bottom() <= bar + 0.5 && all[2].top() > bar + 50.0, "{all:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The ribbon's daily note and canvas buttons: today's note (YYYY-MM-DD), a new board.
#[test]
fn the_ribbon_opens_the_daily_note_and_a_new_canvas() {
    let (dir, s) = vault("ribbon");
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open Today's Daily Note").click();
    h.run();
    let name = h.state().session.tab.path.as_ref().and_then(|p| p.file_name()).unwrap().to_string_lossy().into_owned();
    let date = name.strip_suffix(".md").unwrap();
    assert!(date.len() == 10 && date.chars().nth(4) == Some('-') && date.chars().nth(7) == Some('-'), "{name}");
    assert!(dir.join(&name).exists());
    h.get_by_label("New Canvas").click();
    h.run();
    assert!(h.state().session.tab.canvas.is_some());
    assert!(dir.join("Untitled.canvas").exists());
    h.get_by_label("Open Quick Switcher").click();
    h.run();
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-04): the vault switcher says a vault is temporary, and what it
/// means.
#[test]
fn the_vault_switcher_says_a_vault_is_temporary() {
    let (dir, mut s) = vault("temporary");
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap(), "temporary": true})).unwrap();
    let mut h = harness(s);
    h.run();
    // The switcher (its value) and the file explorer's heading.
    let shown = format!("{name} (temporary)");
    assert!(h.query_all_by_value(&shown).count() > 0);
    assert!(h.query_all_by_label(&shown).count() > 0);
    // Opened as an ordinary vault, its name alone.
    h.state_mut().session.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    h.run();
    assert_eq!(h.query_all_by_value(&shown).count() + h.query_all_by_label(&shown).count(), 0);
    assert!(h.query_all_by_value(&name).count() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The left panel's foot: the vault switcher lists the vaults opened, then Manage vaults…
/// (the vault picker); Help opens its window, which runs a command it names.
#[test]
fn the_left_panel_ends_with_the_vault_switcher_help_and_settings() {
    let (dir, mut s) = vault("footer");
    let other = fresh_dir("footer-other");
    s.recent_vaults = Some(other.join("vaults.json"));
    s.run("vault.open", &json!({"path": other.to_str().unwrap()})).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    // The switcher is as tall as Help and Settings, on the same line (owner's bug).
    let (switch, help, settings) = (
        h.get_by_label("Switch vault").rect(),
        h.get_by_label("Open Help").rect(),
        h.get_by_label("Open Settings").rect(),
    );
    assert!((switch.height() - help.height()).abs() < 0.5, "{switch:?} {help:?}");
    assert!((switch.center().y - help.center().y).abs() < 0.5 && (help.top() - settings.top()).abs() < 0.5);
    h.get_by_label("Switch vault").click();
    h.run();
    let other_name = other.file_name().unwrap().to_string_lossy().into_owned();
    h.get_by_label(&other_name).click();
    h.run();
    assert_eq!(h.state().session.vault_root.as_deref(), Some(other.as_path()));
    // The other vault's note is gone with its vault (bug "changer de coffre").
    assert!(h.state().session.tab.path.is_none() && h.state().session.tab_is_empty());
    assert_eq!(h.state().session.tab_count(), 1);
    h.get_by_label("Switch vault").click();
    h.run();
    h.get_by_label("Manage vaults…").click();
    h.run();
    assert!(h.state().picker.is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().picker.is_none());
    h.get_by_label("Open Help").click();
    h.run();
    assert!(h.state().help.is_some());
    h.get_by_label(&crate::bars::key_label("Mod+P"));
    h.get_all_by_label("Open Command Palette").last().unwrap().click();
    h.run();
    assert!(h.state().help.is_none());
    assert!(h.state().palette.is_some());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

/// Without the system's frame, the title bar has the window's buttons; each is a command
/// the window carries out.
#[test]
fn the_window_buttons_minimize_maximize_and_close() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    assert!(h.query_by_label("Minimize Window").is_none(), "only without the system's frame");
    h.state_mut().frameless = true;
    h.run();
    for (label, want) in [
        ("Minimize Window", egui::ViewportCommand::Minimized(true)),
        ("Maximize or Restore Window", egui::ViewportCommand::Maximized(true)),
        ("Close Window", egui::ViewportCommand::Close),
    ] {
        h.get_by_label(label).click();
        h.step();
        h.step();
        let sent = &h.output().viewport_output.get(&egui::ViewportId::ROOT).unwrap().commands;
        assert!(sent.contains(&want), "{label}: {sent:?}");
        h.run();
    }
}

/// Regression (review of 2026-10-23): `vault.tree` was flagged as changing files, so the file
/// explorer, which reads the tree again when files change, read the whole vault from disk at
/// every frame, forever (40 ms a frame on 20,000 notes). Idle frames change nothing now.
#[test]
fn idle_frames_read_nothing_again() {
    let dir = fresh_dir("idle");
    std::fs::write(dir.join("A.md"), "[[B]]").unwrap();
    std::fs::write(dir.join("B.md"), "back").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run_steps(3);
    let version = h.state().session.files_version;
    h.run_steps(5);
    assert_eq!(h.state().session.files_version, version, "an idle frame told the views to read the files again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cause of the bug above: moving the window by its title bar hands the pointer to the
/// window manager, and GNOME never sends the button's release. The next clicks still reach
/// the tab clicked (the app releases the button itself).
#[test]
fn clicks_after_moving_the_window_reach_their_tab() {
    let (dir, mut s) = vault("tabgrab");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md", "newTab": true})).unwrap();
    let mut h = harness(s);
    h.state_mut().frameless = true;
    h.run();
    // Drag the title bar's empty part, right of the tabs; the release never comes.
    let (_, hi) = h.state().title_room.expect("a title bar");
    let y = h.state().title_rect.expect("a title bar").center().y;
    let ground = egui::pos2(hi - 6.0, y);
    pointer(&mut h, ground, None);
    pointer(&mut h, ground, Some(true));
    for dx in [10.0, 20.0, 30.0] {
        pointer(&mut h, ground - egui::vec2(dx, 0.0), None);
    }
    assert!(h.ctx.input(|i| !i.pointer.primary_down()), "the app released the button itself");
    let a = h.get_all_by_label("A").last().expect("tab A").rect().center();
    real_click(&mut h, a);
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\nalpha");
    let b = h.get_all_by_label("B").last().expect("tab B").rect().center();
    real_click(&mut h, b);
    assert_eq!(h.state().session.tab.doc.plain_text(), "see [[A]]");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only the title bar's bare ground moves the window: a press on a tab that slips a little
/// doesn't hand the pointer to the window manager.
#[test]
fn only_the_bare_title_bar_moves_the_window() {
    let (dir, mut s) = vault("tabslip");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.state_mut().frameless = true;
    h.run();
    let drag = |h: &mut Harness<'static, App>, from: egui::Pos2| {
        let e = |pressed| egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        h.input_mut().events.extend([egui::Event::PointerMoved(from), e(true)]);
        h.run();
        for dx in [10.0, 20.0, 30.0] {
            h.input_mut().events.push(egui::Event::PointerMoved(from + egui::vec2(dx, 0.0)));
            h.run();
        }
        let grabbed = std::mem::take(&mut h.state_mut().grabbed);
        h.input_mut().events.push(e(false));
        h.run();
        grabbed
    };
    let tab = h.get_all_by_label("A").last().expect("tab A").rect().center();
    assert!(!drag(&mut h, tab), "a press on a tab");
    let (_, hi) = h.state().title_room.expect("a title bar");
    let y = h.state().title_rect.expect("a title bar").center().y;
    assert!(drag(&mut h, egui::pos2(hi - 40.0, y)), "a press on the ground");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-03): after switching vaults the notes painted garbage glyphs. egui
/// rebuilds its glyph atlas when it is 80 % full (a new vault's text fills it) or the scale
/// changes; the editor kept galleys pointing into the old atlas. A rebuilt atlas now lays
/// the lines out again.
#[test]
fn a_rebuilt_glyph_atlas_lays_the_text_out_again() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.run();
    assert_eq!(h.state().editor.laid_out, 0, "the layouts are cached");
    // The atlas was fuller at the last frame than now: egui rebuilt it.
    let scale = h.ctx.pixels_per_point();
    h.state_mut().look.note_atlas((1.0, scale));
    h.step();
    assert!(h.state().editor.laid_out > 0, "the lines were laid out again");
    h.step();
    assert_eq!(h.state().editor.laid_out, 0, "and cached again");
    // A new scale is a new atlas too.
    h.state_mut().look.note_atlas((0.0, scale * 2.0));
    h.step();
    assert!(h.state().editor.laid_out > 0);
}

/// Owner's bug (2026-11-03): the side panels' edges needed aiming. The pointer catches the
/// left panel's edge across 12 points.
#[test]
fn the_side_panels_edge_is_easy_to_catch() {
    let (dir, s) = vault("grab");
    let mut h = harness(s);
    h.run();
    let mut caught = Vec::new();
    for x in 150..450 {
        let at = egui::pos2(x as f32, 300.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.step();
        if h.output().platform_output.cursor_icon == egui::CursorIcon::ResizeColumn {
            caught.push(x);
        }
    }
    assert!(caught.len() >= 11, "{caught:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-10): under XFCE (X11, no cursor theme installed as `default`) the
/// pointer kept its arrow over the side panels' edges. Without a theme X11 has only its core
/// cursors, and none of the names tried for egui's `ResizeHorizontal` (`ew-resize`,
/// `h_double_arrow`, `size_hor`) is one of them: a frame never leaves such a cursor to the
/// system, it asks for one that falls back on a core cursor.
#[test]
fn resize_cursors_have_a_core_x11_cursor_to_fall_back_on() {
    use egui::CursorIcon as C;
    for (asked, shown) in [
        (C::ResizeHorizontal, C::ResizeColumn),
        (C::ResizeVertical, C::ResizeRow),
        (C::ResizeNwSe, C::ResizeSouthEast),
        (C::ResizeNeSw, C::ResizeNorthEast),
        (C::ResizeEast, C::ResizeEast),
        (C::Text, C::Text),
    ] {
        assert_eq!(crate::look::portable_cursor(asked), shown, "{asked:?}");
    }
    let (dir, s) = vault("cursors");
    let mut h = harness(s);
    h.run();
    for x in 0..1200 {
        h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(x as f32, 300.0)));
        h.step();
        let icon = h.output().platform_output.cursor_icon;
        assert_eq!(crate::look::portable_cursor(icon), icon, "at x = {x}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The status bar shows the shortcuts useful where the user is (owner's request,
/// 2026-11-03); a click on one runs it; the setting hides them.
#[test]
fn the_status_bar_teaches_the_shortcuts() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let palette = format!("{} Commands", crate::bars::key_label("Mod+P"));
    h.get_by_label(&palette).click();
    h.run();
    assert!(h.state().palette.is_some(), "the hint ran its command");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().run("select.all", json!({}));
    h.run();
    h.get_by_label(&format!("{} Bold", crate::bars::key_label("Mod+B")));
    h.state_mut().run("appearance.toggleHints", json!({"value": false}));
    h.run();
    assert!(h.query_by_label(&format!("{} Bold", crate::bars::key_label("Mod+B"))).is_none());
}

/// An error in the status bar goes by itself after ten seconds (as a toast), and a message set
/// again later shows again for its own ten seconds.
#[test]
fn an_error_in_the_status_bar_goes_after_ten_seconds() {
    let (dir, s) = vault("status-time");
    let mut h = harness(s);
    h.input_mut().time = Some(10.0);
    h.run();
    h.state_mut().run("file.open", json!({"path": "Missing.md"}));
    h.run();
    let shown = |h: &Harness<'_, App>| h.state().status_parts().iter().any(|p| p.contains("Missing.md"));
    assert!(shown(&h), "the error shows: {:?}", h.state().status_parts());
    h.input_mut().time = Some(19.0);
    h.run();
    assert!(shown(&h), "still shown before ten seconds");
    h.input_mut().time = Some(20.5);
    h.run();
    assert!(!shown(&h), "gone after ten seconds: {:?}", h.state().status_parts());
    assert!(h.state().session.status.is_empty());
    h.state_mut().run("file.open", json!({"path": "Missing.md"}));
    h.input_mut().time = Some(25.0);
    h.run();
    assert!(shown(&h), "the same error set again shows again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings › General › Slow startup alert (#35, M38), off as in Obsidian: on, a start longer
/// than 3 s says how long in the status bar; a quick one says nothing.
#[test]
fn a_slow_start_is_told_when_asked() {
    let mut h = harness(no_properties());
    h.run();
    h.state_mut().session.status.clear();
    h.state_mut().startup_alert(Some(4.25));
    assert!(h.state().session.status.is_empty(), "off at first");
    h.state_mut().session.run("app.setSlowStartupAlert", &json!({"value": true})).unwrap();
    h.state_mut().startup_alert(Some(1.0));
    assert!(h.state().session.status.is_empty(), "quick: nothing");
    h.state_mut().startup_alert(Some(4.25));
    assert_eq!(h.state().session.status, "Pyrite took 4.2 s to start");
}

/// An atlas rebuilt between two frames' starts, both seeing it nearly empty, is still noticed
/// by what the frame between them put in it (the web version's first screen, its text garbled).
#[test]
fn an_atlas_rebuilt_early_is_noticed() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text("text").unwrap()));
    h.run();
    let look = &mut h.state_mut().look;
    let before = look.fonts_key();
    look.note_atlas((0.01, 1.0));
    let same = look.fonts_key();
    look.note_fill(0.3);
    look.note_atlas((0.01, 1.0));
    assert_ne!(look.fonts_key(), same, "{before}");
    look.note_fill(0.3);
    look.note_atlas((0.3, 1.0));
    let steady = look.fonts_key();
    look.note_fill(0.3);
    look.note_atlas((0.3, 1.0));
    assert_eq!(look.fonts_key(), steady, "nothing rebuilt");
}

/// Keys never reach a note hidden behind a window: with Local History or Agent Control open,
/// typing changes nothing.
#[test]
fn a_window_over_the_note_keeps_the_keys_from_it() {
    let (dir, mut s) = vault("keys-behind");
    s.snapshots = Some(dir.join(".cache-recovery"));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let before = h.state().session.tab.doc.plain_text();
    h.state_mut().run("recovery.list", json!({}));
    h.run();
    assert!(h.state().history.is_some());
    h.event(egui::Event::Text("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before, "Local History");
    h.state_mut().history = None;
    h.state_mut().run("tools.agentControl", json!({}));
    h.run();
    assert!(h.state().agent_window);
    h.event(egui::Event::Text("x".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before, "Agent Control");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every label the code gives a menu's command row (`menu::command(…, Some("…"))`) is in every
/// catalog: the engine's test sees the commands' own labels, not these (#35, M11: "Move file
/// to…", "Delete file" were left in English).
#[test]
fn every_menu_rows_label_is_translated() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = Vec::new();
    let mut dirs = vec![root.join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.ends_with("tests") {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                sources.push(std::fs::read_to_string(path).unwrap());
            }
        }
    }
    let mut labels = std::collections::BTreeSet::new();
    for text in &sources {
        for call in text.split("command(ui, look, s, ").chain(text.split("command_with(ui, look, s, ")).skip(1) {
            let call: String = call.chars().take(200).collect();
            let Some(rest) = call.split_once("Some(").map(|(_, r)| r.trim_start_matches("tr(")) else { continue };
            if let Some(label) = rest.strip_prefix('"').and_then(|r| r.split_once('"')).map(|(l, _)| l) {
                labels.insert(label.to_string());
            }
        }
    }
    assert!(labels.contains("Delete file"), "{labels:?}");
    let locales = root.join("../i18n/locales");
    for entry in std::fs::read_dir(locales).unwrap().flatten() {
        // A Windows checkout may turn the catalogs' lines into CRLF.
        let po = std::fs::read_to_string(entry.path()).unwrap().replace("\r\n", "\n");
        let missing: Vec<_> = labels.iter().filter(|l| !po.contains(&format!("\nmsgid \"{l}\"\n"))).collect();
        assert!(missing.is_empty(), "{:?}: {missing:?}", entry.path().file_name());
    }
}

/// The ribbon shows the buttons the user keeps, and none when it is hidden.
#[test]
fn the_ribbon_shows_the_buttons_kept() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let count = |h: &Harness<'static, App>, label: &str| {
        h.query_all_by_label(label).filter(|n| n.rect().left() < 60.0 && n.rect().top() > 30.0).count()
    };
    assert_eq!(count(&h, "Open Command Palette"), 1);
    h.state_mut()
        .session
        .run("appearance.setRibbon", &json!({"button": "workspace.commandPalette", "shown": false}))
        .unwrap();
    h.run();
    assert_eq!(count(&h, "Open Command Palette"), 0);
    assert_eq!(count(&h, "Redo"), 1);
    h.state_mut().session.run("appearance.setRibbon", &json!({"visible": false})).unwrap();
    h.run();
    assert_eq!(count(&h, "Redo"), 0);
}

/// Window Frame Style: the system's frame takes the window's buttons out of the title bar
/// and asks the window for its decorations; Pyrite's title bar puts them back.
#[test]
fn the_window_frame_follows_the_setting() {
    let mut h = harness(Session::new(sample_document()));
    h.state_mut().own_frame = true;
    h.state_mut().frameless = true;
    h.run();
    assert!(h.query_by_label("Minimize Window").is_some());
    h.state_mut().session.run("appearance.setFrame", &json!({"style": "native"})).unwrap();
    h.run();
    assert!(!h.state().frameless);
    assert!(h.query_by_label("Minimize Window").is_none(), "the system's frame has them");
    h.state_mut().session.run("appearance.setFrame", &json!({})).unwrap();
    h.run();
    assert!(h.state().frameless && h.query_by_label("Minimize Window").is_some());
}

/// Custom app icon: the desktop window takes the vault's picture chosen, then Pyrite's again.
#[test]
fn the_window_takes_the_custom_icon() {
    let (dir, s) = vault("app-icon");
    image::RgbaImage::from_pixel(32, 32, image::Rgba([10, 200, 90, 255])).save(dir.join("logo.png")).unwrap();
    let mut h = harness(s);
    h.state_mut().own_frame = true;
    h.run();
    assert_eq!(h.state().icon_shown, Some(None));
    h.state_mut().session.run("appearance.setAppIcon", &json!({"path": "logo.png"})).unwrap();
    h.run();
    assert_eq!(h.state().icon_shown, Some(Some("logo.png".to_string())));
    h.state_mut().session.run("appearance.setAppIcon", &json!({"path": ""})).unwrap();
    h.run();
    assert_eq!(h.state().icon_shown, Some(None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A core plugin turned off takes its ribbon button away, as in Obsidian (#35, M41); on again,
/// the button is back and works.
#[test]
fn a_core_plugin_turned_off_turns_its_buttons_off() {
    let (dir, mut s) = vault("core-plugin-off");
    s.run("plugins.setCorePlugin", &json!({"plugin": "canvas", "on": false})).unwrap();
    let mut h = harness(s);
    h.run();
    let in_ribbon = |h: &Harness<'static, App>| h.query_all_by_label("New Canvas").any(|n| n.rect().left() < 60.0);
    let click = |h: &mut Harness<'static, App>| {
        h.get_all_by_label("New Canvas").find(|n| n.rect().left() < 60.0).expect("the ribbon's button").click();
    };
    assert!(!in_ribbon(&h), "off: not in the ribbon");
    h.state_mut().session.run("plugins.setCorePlugin", &json!({"plugin": "canvas"})).unwrap();
    h.run();
    click(&mut h);
    h.run();
    assert!(h.state().session.tab.canvas.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tab moved to a window of its own: the window shows it with its tab bar, the main window
/// keeps the others; going to a tab of either window makes it active, a click too; the
/// window closed, its tab comes back to the main window.
#[test]
fn a_tab_goes_to_a_window_of_its_own() {
    let (dir, s) = open_tabs("windows", &["WinA", "WinB"]);
    let mut h = harness(s);
    h.run();
    h.state_mut().session.run("workspace.moveToWindow", &json!({})).unwrap();
    h.run();
    h.run();
    let window = h.state().session.active_window();
    assert_ne!(window, pyrite_engine::windows::MAIN);
    let main = h.state().main_panes().order();
    let win_b = h.state().session.tab_id();
    assert!(!main.contains(&win_b), "WinB left the main window");
    // Each window paints its tab: WinA in the main title bar, WinB in its own window's bar.
    assert!(h.query_by_label("Close WinA").is_some());
    assert!(h.query_by_label("Close WinB").is_some());
    // (Drawn inside the main window here, the other window covers its title bar.)
    h.state_mut().session.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    h.run();
    assert_eq!(h.state().session.active_window(), pyrite_engine::windows::MAIN);
    assert_ne!(h.state().session.tab_id(), win_b);
    top_most(&h, "WinB").click();
    h.run();
    assert_eq!((h.state().session.active_window(), h.state().session.tab_id()), (window, win_b));
    h.state_mut().session.run("workspace.closeWindow", &json!({})).unwrap();
    h.run();
    assert!(h.state().session.other_windows().is_empty());
    assert_eq!(h.state().main_panes().order().len(), 2);
    assert_eq!(h.state().session.tab_id(), win_b, "the active tab stays active");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Walks a window on `s` through its settings, menus, panels, views and forms, in the language
/// set: `see` looks at each frame it stops at.
fn tour(s: Session, see: &mut dyn FnMut(&Harness<'static, App>)) {
    use pyrite_i18n::tr;
    fn run(h: &mut Harness<'static, App>, id: &str, params: serde_json::Value) {
        h.state_mut().run(id, params);
        // (Steps, not a run: a graph moves while it settles.)
        h.run_steps(3);
    }
    let mut h = harness(s);
    h.run_steps(3);
    see(&h);
    // The settings, each section.
    run(&mut h, "workspace.openSettings", json!({}));
    let sections =
        pyrite_engine::cmd::settings::describe(&h.state().session)["sections"].as_array().map_or(0, Vec::len);
    for i in 0..sections {
        h.state_mut().settings.as_mut().unwrap().section = i;
        h.run_steps(3);
        see(&h);
    }
    h.state_mut().settings = None;
    // The commands, nothing typed, then a word, then a command's form.
    run(&mut h, "workspace.commandPalette", json!({}));
    see(&h);
    h.event(egui::Event::Text("lien".into()));
    h.run_steps(3);
    see(&h);
    h.key_press(Key::Escape);
    h.run_steps(3);
    let form = h.state_mut().form("search.global", "{}");
    h.state_mut().palette = Some(Palette { params: Some(("search.global", form)), ..Palette::default() });
    h.run_steps(3);
    see(&h);
    h.state_mut().palette = None;
    // The editor's menu and its submenus.
    run(&mut h, "editor.contextMenu", json!({}));
    for sub in ["Format", "Paragraph", "Insert"] {
        h.get_by_label(tr(sub)).hover();
        h.run_steps(3);
        see(&h);
    }
    h.key_press(Key::Escape);
    h.run_steps(3);
    // The panels, each.
    for panel in
        ["Backlinks", "Outgoing", "Outline", "Properties", "Footnotes", "LocalGraph", "Tags", "Bookmarks", "Files"]
    {
        run(&mut h, &format!("workspace.show{panel}"), json!({}));
        see(&h);
    }
    run(&mut h, "workspace.showSearch", json!({"query": "alpha"}));
    see(&h);
    // The help, the graph.
    run(&mut h, "workspace.openHelp", json!({}));
    see(&h);
    h.key_press(Key::Escape);
    run(&mut h, "graph.open", json!({}));
    see(&h);
    // A base and its menus.
    if h.state().session.vault_root.is_none() {
        return;
    }
    run(&mut h, "bases.new", json!({"name": "Livres"}));
    see(&h);
    for menu in ["Sort", "Properties", "Group By", "Filter"] {
        h.get_by_label(tr(menu)).click();
        h.run_steps(3);
        see(&h);
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
}

/// The window in French asks `tr` for no text the catalog lacks: the settings (every section),
/// the commands, the editor's menu and its submenus, every panel, the help, the graph, a base
/// and its menus. The gate sees only the texts written as `tr("…")`; this sees those given as
/// lists and descriptions.
#[test]
fn the_window_in_french_lacks_no_translation() {
    use pyrite_i18n::Lang;
    pyrite_i18n::set_language(Lang::Fr);
    pyrite_i18n::record_misses();
    let (dir, mut s) = vault("french");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    tour(s, &mut |_| ());
    tour(Session::new(sample_document()), &mut |_| ());
    pyrite_i18n::set_language(Lang::En);
    // A key's name and a placeholder that is a default value (a folder, a date's format) are
    // looked up in their context and stay as they are where the language has nothing else.
    let by_design = |k: &&String| k.starts_with("key\u{4}") || k.starts_with("placeholder\u{4}");
    let missed: Vec<String> = pyrite_i18n::misses().iter().filter(|k| !by_design(k)).cloned().collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(missed.is_empty(), "{} texts without a French translation: {missed:#?}", missed.len());
}

/// In Arabic, several words in Latin letters are a text never given to `tr`: the French walk
/// above sees only those that were.
#[test]
fn the_window_in_arabic_shows_no_english() {
    use pyrite_i18n::Lang;
    let mut english = std::collections::BTreeSet::new();
    let mut see = |h: &Harness<'static, App>| {
        // A command's form shows its parameters as agents read them, in English.
        if h.state().palette.as_ref().is_some_and(|p| p.params.is_some()) {
            return;
        }
        for shape in super::transition::shapes(h) {
            let egui::Shape::Text(t) = shape else { continue };
            let text = t.galley.text();
            let arabic = text.chars().any(|c| ('\u{600}'..'\u{700}').contains(&c));
            let words = text.split_whitespace().filter(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic()));
            // (Windows' two shells, a field's hint: the names of programs.)
            if !arabic && words.count() > 1 && text != "pwsh / powershell" {
                english.insert(text.to_string());
            }
        }
    };
    let (dir, mut s) = vault("arabic");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("app.setLanguage", &json!({"language": "ar"})).unwrap();
    tour(s, &mut see);
    tour(Session::new(pyrite_engine::model::Document::new()), &mut see);
    pyrite_i18n::set_language(Lang::En);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(english.is_empty(), "{english:#?}");
}
