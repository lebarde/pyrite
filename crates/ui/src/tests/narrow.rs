//! A narrow window, as a phone's: its drawers, its bars, its sheets, and Back.

use super::*;

/// On a phone (owner's bug, 2026-12-15), the explorer's New note button makes the note and
/// opens it, so the left drawer it was pressed from closes over the new note, as opening a
/// note from it does.
#[test]
fn on_a_phone_new_note_from_the_drawer_closes_it() {
    let (dir, s) = vault("new-note-phone");
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    h.state_mut().run("workspace.toggleLeftSidebar", json!({"value": true}));
    h.run();
    assert!(h.state().session.workspace.left_sidebar, "the drawer is open");
    h.get_by_label("New note").click();
    h.run();
    assert!(dir.join("Untitled.md").exists());
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Untitled.md")));
    assert!(!h.state().session.workspace.left_sidebar, "the drawer closed over the new note");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone (owner's bug, 2026-12-15), the graph's panel of filters and settings fits the
/// window: its labels and sliders are on the screen, in French too (where « profondeur » ran
/// past the right edge).
#[test]
fn on_a_phone_the_graph_settings_fit_the_window() {
    let (dir, mut s) = vault("graph-phone");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(412.0, 900.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    pyrite_i18n::set_language(pyrite_i18n::Lang::Fr);
    h.run();
    h.state_mut().run("graph.openLocal", json!({}));
    h.run_steps(3);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 900.0));
    // The graph's area is the screen less its margins: every label and field of the panel lies
    // in it, the depth's name too (it ran past the edge, « profondeu… »).
    let graph = screen.shrink(8.0);
    let labels: Vec<egui::Rect> = h.get_all_by_role(egui::accesskit::Role::Label).map(|n| n.rect()).collect();
    assert!(labels.iter().any(|r| r.width() > 50.0), "the labels are there");
    for rect in labels.into_iter().chain(h.get_all_by_role(egui::accesskit::Role::TextInput).map(|n| n.rect())) {
        assert!(
            rect.right() <= graph.right() + 0.5 && rect.left() >= graph.left() - 0.5,
            "{rect:?} runs past {graph:?}"
        );
    }
    pyrite_i18n::set_language(pyrite_i18n::Lang::En);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A narrow window (a phone, #32): the note takes the width; the side panels are drawers over
/// it, closed at first, the ribbon in the left one; opening a note from it closes it.
#[test]
fn a_narrow_window_shows_the_side_panels_as_drawers() {
    let (dir, s) = vault("narrow");
    let mut h = narrow_harness(s);
    h.run();
    let w = h.state().session.workspace;
    assert!(!w.left_sidebar && !w.right_sidebar);
    assert!(h.query_by_label("A").is_none());
    assert!(h.query_by_label("Open Graph").is_none());
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    assert!(h.state().session.workspace.left_sidebar);
    assert!(h.query_by_label("Open Graph").is_some());
    h.get_by_label("A").click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    assert!(!h.state().session.workspace.left_sidebar);
    assert!(h.query_by_label("Open Graph").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drawer closes when the note beside it is touched; one at a time: opening the other
/// closes it.
#[test]
fn a_drawer_closes_from_outside_and_one_shows_at_a_time() {
    let (dir, s) = vault("drawers");
    // Upright, a drawer takes the whole width (the owner's request, 2026-11-24).
    let mut h = narrow_harness(s);
    h.run();
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    let drawer = h.ctx.memory(|m| m.area_rect(egui::Id::new(("drawer", true)))).expect("shown");
    assert_eq!(drawer.width(), 400.0);
    let (dir2, s) = vault("drawers-sideways");
    // Turned sideways, at most 400 points, the note beside it.
    let mut h = Harness::builder().with_size(egui::vec2(580.0, 400.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    );
    h.run();
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    assert!(h.state().session.workspace.left_sidebar);
    let drawer = h.ctx.memory(|m| m.area_rect(egui::Id::new(("drawer", true)))).expect("shown");
    assert_eq!(drawer.width(), 400.0, "capped at 400 points (83 % of 580 is more)");
    // Beside the drawer, at the window's right edge.
    let at = egui::pos2(570.0, 200.0);
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
    assert!(!h.state().session.workspace.left_sidebar);
    h.state_mut().session.run("workspace.toggleLeftSidebar", &json!({})).unwrap();
    h.run();
    h.state_mut().session.run("workspace.toggleRightSidebar", &json!({})).unwrap();
    h.run();
    let w = h.state().session.workspace;
    assert!(!w.left_sidebar && w.right_sidebar);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// A finger dragged from `from` by `dx` sideways, in steps, as a touch screen sends it.
fn swipe(h: &mut Harness<'static, App>, from: egui::Pos2, dx: f32) {
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(7),
        phase,
        pos,
        force: None,
    };
    h.event(touch(egui::TouchPhase::Start, from));
    h.run();
    for step in 1..=4 {
        h.event(touch(egui::TouchPhase::Move, from + egui::vec2(dx * step as f32 / 4.0, 0.0)));
        h.run();
    }
    h.event(touch(egui::TouchPhase::End, from + egui::vec2(dx, 0.0)));
    h.run();
}

/// A finger swiped over the note (#35, M42), as in Obsidian on a phone: toward the right it
/// pulls the left drawer out, swiped back it closes it; toward the left, the right drawer. The
/// drawer follows the finger (the owner's request, 2026-11-24): let go slowly before its middle,
/// it goes back. On a computer's touch screen, the docked panels the same way.
#[test]
fn a_swipe_opens_and_closes_the_side_panels() {
    let (dir, mut s) = vault("swipe");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    let sides = |h: &Harness<'_, App>| {
        let w = h.state().session.workspace;
        (w.left_sidebar, w.right_sidebar)
    };
    swipe(&mut h, egui::pos2(60.0, 400.0), 100.0);
    assert_eq!(sides(&h), (false, false), "not halfway: back");
    swipe(&mut h, egui::pos2(60.0, 400.0), 250.0);
    assert_eq!(sides(&h), (true, false));
    swipe(&mut h, egui::pos2(330.0, 400.0), -250.0);
    assert_eq!(sides(&h), (false, false));
    swipe(&mut h, egui::pos2(330.0, 400.0), -250.0);
    assert_eq!(sides(&h), (false, true));
    swipe(&mut h, egui::pos2(60.0, 400.0), 250.0);
    assert_eq!(sides(&h), (false, false));

    // A computer's window: the docked panels, both open at first.
    let (dir2, mut s) = vault("swipe-docked");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    assert_eq!(sides(&h), (true, true));
    swipe(&mut h, egui::pos2(400.0, 300.0), 120.0);
    assert_eq!(sides(&h), (true, false), "the right panel pushed away");
    swipe(&mut h, egui::pos2(500.0, 300.0), -120.0);
    assert_eq!(sides(&h), (false, false));
    swipe(&mut h, egui::pos2(300.0, 300.0), 120.0);
    assert_eq!(sides(&h), (true, false));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// A quick sideways swipe that starts on a phone's formatting toolbar only scrolls the toolbar
/// (the owner's bug, 2026-12-15): no drawer opens, either way. The same swipe on the note still
/// pulls the left drawer out, so the gesture itself works.
#[test]
fn a_swipe_on_the_toolbar_opens_no_drawer() {
    let (dir, mut s) = vault("swipe-toolbar");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    let sides = |h: &Harness<'_, App>| {
        let w = h.state().session.workspace;
        (w.left_sidebar, w.right_sidebar)
    };
    // The toolbar shows over the keyboard only (a phone's): the keyboard is up for the note.
    let note = h.state().editor.lines.first().map(|l| l.screen_rect().center()).unwrap();
    click(&mut h, note);
    h.state_mut().soft_keyboard_shown(true);
    h.run();
    let bar = h.get_by_label("Undo").rect().center();
    swipe(&mut h, bar, 250.0);
    assert_eq!(sides(&h), (false, false), "toward the right: the toolbar scrolls, no drawer");
    swipe(&mut h, bar, -250.0);
    assert_eq!(sides(&h), (false, false), "toward the left: no drawer");
    swipe(&mut h, note, 250.0);
    assert_eq!(sides(&h), (true, false), "the note still pulls the left drawer out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A note pulled down from its top runs the quick action (#35, M3), as in Obsidian on a phone:
/// the command palette at first, else the command chosen.
#[test]
fn a_note_pulled_down_runs_the_quick_action() {
    let (dir, mut s) = vault("pull");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    pull(&mut h, egui::pos2(200.0, 300.0), 120.0);
    assert!(h.state().palette.as_ref().is_some_and(|p| !p.notes), "the palette");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().session.run("appearance.setQuickAction", &json!({"command": "nav.quickSwitcher"})).unwrap();
    pull(&mut h, egui::pos2(200.0, 300.0), 120.0);
    assert!(h.state().palette.as_ref().is_some_and(|p| p.notes), "the Quick Switcher");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The system's Back button (a phone's, #32), as Obsidian's: it closes what is open over the
/// note (a drawer, the palette), else goes back in the tab, else leaves the app once pressed
/// twice (#35, M6: the first press says so in a notice).
#[test]
fn the_back_button_closes_then_goes_back_then_leaves() {
    let (dir, mut s) = vault("back");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    let shows =
        |h: &Harness<'_, App>, name: &str| h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with(name));
    let closed = |h: &Harness<'_, App>| {
        h.output()
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.commands.contains(&egui::ViewportCommand::Close))
    };
    h.state_mut().session.run("workspace.toggleLeftSidebar", &json!({"value": true})).unwrap();
    h.run();
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(!h.state().session.workspace.left_sidebar, "the drawer first");
    assert!(shows(&h, "B.md"));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().palette.is_some());
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(h.state().palette.is_none(), "the palette next");
    assert!(shows(&h, "B.md"));
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(shows(&h, "A.md"), "then back in the tab");
    assert!(!closed(&h));
    // The press alone: kittest draws a frame for each event, and the output is the last one's.
    h.event(egui::Event::Key {
        key: Key::BrowserBack,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert!(!closed(&h), "not at once");
    assert!(h.query_by_label("Press Back again to exit").is_some(), "it says so first");
    h.event(egui::Event::Key {
        key: Key::BrowserBack,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert!(closed(&h), "then out of the app, pressed again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Back takes one layer per press, the query included (the phone's bug, 2026-12-16: with
/// « terminal » typed in the settings' search, Back cleared the query and the settings stayed
/// open): the commands and the settings close at once, whatever is typed in them; a section's
/// page goes back to the list first.
#[test]
fn back_takes_one_layer_per_press_whatever_the_query() {
    let (dir, mut s) = vault("back-layers");
    s.run("vault.refresh", &json!({})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    for query in ["tabl", "terminal"] {
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        h.run();
        h.event(egui::Event::Text(query.into()));
        h.run();
        assert_eq!(h.state().palette.as_ref().map(|p| p.query.as_str()), Some(query));
        h.key_press(Key::BrowserBack);
        h.run();
        assert!(h.state().palette.is_none(), "{query:?}: one Back closes the commands");
    }
    for query in ["tabl", "terminal"] {
        h.state_mut().settings = Some(crate::settings::Dialog::searching(query));
        h.run();
        h.key_press(Key::BrowserBack);
        h.run();
        assert!(h.state().settings.is_none(), "{query:?}: one Back closes the settings");
    }
    let at = crate::settings::Dialog::at(&h.state().session, "textFont");
    h.state_mut().settings = Some(at);
    h.run();
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(h.state().settings.is_some(), "a section's page goes back to the list");
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(h.state().settings.is_none(), "then the settings close");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a narrow window (#32), the formatting bar is the phone's toolbar, as in Obsidian: under
/// the note (over the keyboard, which the window shrinks above), on one row that scrolls
/// sideways, with Undo, Redo, Indent and Unindent; it acts on the note.
#[test]
fn a_narrow_window_has_the_toolbar_under_the_note() {
    let (dir, mut s) = vault("toolbar");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    let row = h.get_by_label("Bold").rect().center().y;
    assert!(row > 700.0, "under the note: {row}");
    for label in ["Undo", "Redo", "Insert Wikilink", "Indent", "Unindent"] {
        let y = h.get_by_label(label).rect().center().y;
        assert!((y - row).abs() < 1.0, "{label} on the same row: {y} {row}");
    }
    let before = h.state().session.tab.doc.plain_text();
    h.get_by_label("Bold").click();
    h.run();
    assert_ne!(h.state().session.tab.doc.plain_text(), before);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), before);
    // Its buttons are the user's (#35, M4), and its last one opens them in the settings.
    h.state_mut()
        .session
        .run("appearance.setMobileToolbar", &json!({"items": ["format.italic", "edit.undo"]}))
        .unwrap();
    h.run();
    assert!(h.query_by_label("Bold").is_none());
    let (italic, undo) = (h.get_by_label("Italic").rect().center().x, h.get_by_label("Undo").rect().center().x);
    assert!(italic < undo, "in their order");
    h.get_by_label("Configure Mobile Toolbar").click();
    h.run();
    assert!(h.query_by_label("Mobile toolbar").is_some(), "the settings, at the list");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a narrow window (#32), the title bar shows the note's title and, as Obsidian on a phone,
/// Quick font size adjustment (#35, M28), as Obsidian's: off at first; on, a pinch or
/// Ctrl+wheel over the note makes its text larger or smaller, a pixel at a time.
#[test]
fn a_pinch_over_the_note_changes_its_text_size_when_asked() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    h.hover_at(egui::pos2(500.0, 300.0));
    h.run();
    let size = |h: &Harness<'static, App>| h.state().session.appearance.settings.font_size;
    let before = size(&h);
    h.event(egui::Event::Zoom(1.3));
    h.run();
    assert_eq!(size(&h), before, "off at first");
    h.state_mut().session.run("appearance.toggleQuickFontSize", &json!({"value": true})).unwrap();
    h.event(egui::Event::Zoom(1.3));
    h.run();
    let larger = size(&h).expect("a size set");
    h.event(egui::Event::Zoom(0.7));
    h.run();
    assert_eq!(size(&h), Some(larger - 1.0));
}

/// Full screen on scroll (#35, M5), as Obsidian's on a phone: the bars hide while the note
/// scrolls down and come back when it scrolls up; off, they stay.
#[test]
fn a_narrow_windows_bars_hide_while_the_note_scrolls_down() {
    let text: String = (0..200).map(|i| format!("Line {i}\n\n")).collect();
    let doc = pyrite_engine::model::Document::from_text(&text).unwrap();
    let mut h = narrow_harness(Session::new(doc));
    h.run();
    let wheel = |h: &mut Harness<'static, App>, dy: f32| {
        h.hover_at(egui::pos2(200.0, 400.0));
        for _ in 0..3 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            });
            h.run();
        }
    };
    assert!(h.query_by_label("Navigate Back").is_some());
    wheel(&mut h, -200.0);
    assert!(h.query_by_label("Navigate Back").is_none(), "hidden, scrolling down");
    assert!(h.query_by_label("Toggle Left Sidebar").is_none(), "the title bar too");
    wheel(&mut h, 100.0);
    assert!(h.query_by_label("Navigate Back").is_some(), "back, scrolling up");
    h.state_mut().session.run("appearance.toggleFullScreenOnScroll", &json!({"value": false})).unwrap();
    wheel(&mut h, -200.0);
    assert!(h.query_by_label("Navigate Back").is_some(), "off: they stay");
}

/// On a narrow window the palette is at the bottom, as Obsidian's on a phone (#35, M14): its
/// field under the list, the width of the window.
#[test]
fn a_narrow_window_has_the_palette_at_the_bottom() {
    let (dir, mut s) = vault("palette-bottom");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().rect();
    assert!(field.bottom() > 700.0, "at the bottom: {field:?}");
    assert!(field.width() > 300.0, "the window's width: {field:?}");
    h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().type_text("open graph");
    h.run();
    let row = h.get_all_by_label_contains("Open Graph").last().unwrap().rect();
    assert!(row.bottom() <= field.top(), "the list above the field: {row:?} {field:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A narrow window's navigation (#35, M1), as Obsidian's on a phone: back, forward, the Quick
/// Switcher, a new tab, the tabs and the ribbon's menu, in a pill over the foot of the note
/// (not in the title bar); hidden while the keyboard shows; a bar at the bottom when Floating
/// navigation is off.
#[test]
fn a_narrow_window_has_its_navigation_at_the_bottom() {
    let (dir, mut s) = vault("navbar");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    let back = h.get_by_label("Navigate Back").rect();
    assert!(back.center().y > 600.0, "at the bottom: {back:?}");
    for label in ["Navigate Forward", "Open Quick Switcher", "New Tab", "List Tabs", "Ribbon"] {
        let y = h.get_by_label(label).rect().center().y;
        assert!((y - back.center().y).abs() < 1.0, "{label} in the same row");
    }
    h.get_by_label("Navigate Back").click();
    h.run();
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    // The ribbon's menu runs its buttons.
    h.get_by_label("Ribbon").click();
    h.run();
    h.get_by_label("Open Command Palette").click();
    h.run();
    assert!(h.state().palette.is_some());
    h.key_press(Key::Escape);
    h.run();
    // The keyboard takes the room.
    h.state_mut().soft_keyboard_shown(true);
    h.run();
    assert!(h.query_by_label("Navigate Back").is_none());
    h.state_mut().soft_keyboard_shown(false);
    // Docked: a bar across the bottom.
    h.state_mut().session.run("appearance.toggleFloatingNavigation", &json!({"value": false})).unwrap();
    h.run();
    let (back, ribbon) = (h.get_by_label("Navigate Back").rect(), h.get_by_label("Ribbon").rect());
    assert!(back.left() < 60.0 && ribbon.right() > 340.0, "across the width: {back:?} {ribbon:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #35, M9: on a narrow window a menu is a sheet, as Obsidian's on a phone: across the window
/// at its foot; a submenu takes its place, its name on top leading back; a command chosen, or
/// a tap outside, puts it away.
#[test]
fn a_narrow_windows_menus_rise_from_its_foot_as_sheets() {
    let (dir, mut s) = vault("sheets");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("select.text", &json!({"text": "alpha"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    let line = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.screen_rect()).expect("alpha");
    let at = egui::pos2(line.left() + 12.0, line.center().y);
    secondary_at(&mut h, at);
    let format = h.get_by_label("Format").rect();
    assert!(format.width() > 340.0, "across the window: {format:?}");
    assert!(h.get_by_label("Paste").rect().bottom() > 700.0, "at its foot");
    h.get_by_label("Format").click();
    h.run();
    assert!(h.query_by_label("Paste").is_none(), "the submenu in its place");
    // Its name on top leads back.
    h.get_by_label("Format").click();
    h.run();
    h.get_by_label("Paste");
    h.get_by_label("Format").click();
    h.run();
    h.get_all_by_label("Bold").max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).unwrap().click();
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\n**alpha**");
    assert!(h.query_by_label("Paste").is_none(), "put away");
    // A tap outside puts it away, and does nothing else.
    secondary_at(&mut h, at);
    h.get_by_label("Paste");
    click(&mut h, egui::pos2(200.0, 60.0));
    h.run();
    assert!(h.query_by_label("Paste").is_none());
    assert_eq!(h.state().session.tab.doc.plain_text(), "# A\n**alpha**");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #35, M2: ≡'s quick access item, as Obsidian's: a tap runs it (≡ shows its icon), a long
/// press opens the ribbon's menu.
#[test]
fn the_ribbon_menus_quick_access_item_runs_on_a_tap() {
    let (dir, mut s) = vault("quick-access");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("appearance.setRibbonQuickAccess", &json!({"command": "workspace.commandPalette"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    assert!(h.query_by_label("Ribbon").is_none());
    h.get_by_label("Open Command Palette").click();
    h.run();
    assert!(h.state().palette.is_some());
    h.key_press(Key::Escape);
    h.run();
    let quick = h.get_by_label("Open Command Palette").rect().center();
    secondary_at(&mut h, quick);
    h.get_by_label("Open Settings").click();
    h.run();
    assert!(h.state().settings.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// a button with the number of tabs: it lists them, to go to one, close one or open a new one.
#[test]
fn a_narrow_window_lists_its_tabs_from_a_button() {
    let (dir, mut s) = vault("tab-list");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.newTab", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "sub/B.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    let shows =
        |h: &Harness<'_, App>, name: &str| h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with(name));
    assert!(h.query_by_label("B").is_some(), "the note's title");
    assert!(h.query_by_label("A").is_none(), "no strip of tabs");
    h.get_by_label("List Tabs").click();
    h.run();
    h.get_by_label("A").click();
    h.run();
    assert!(shows(&h, "A.md"));
    h.get_by_label("List Tabs").click();
    h.run();
    // The list's own (a sheet, across the window), not the navigation bar's.
    h.get_all_by_label("New Tab").max_by(|a, b| a.rect().width().total_cmp(&b.rect().width())).unwrap().click();
    h.run();
    assert_eq!(h.state().session.tabs().len(), 3);
    // Back to a note: the new tab's own Close button goes.
    h.get_by_label("List Tabs").click();
    h.run();
    h.get_by_label("A").click();
    h.run();
    h.get_by_label("List Tabs").click();
    h.run();
    let closes = h.get_all_by_label("Close").count();
    assert_eq!(closes, 3, "one for each tab");
    h.get_all_by_label("Close").next().unwrap().click();
    h.run();
    assert_eq!(h.state().session.tabs().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone turned sideways keeps a phone's window (#32), as Obsidian: on a touch screen the
/// shorter side of the window decides (a tablet's, 600 points or more, gets the computer's);
/// with a mouse, the width.
#[test]
fn a_phone_turned_sideways_keeps_its_window() {
    for touch in [true, false] {
        let (dir, s) = vault(if touch { "sideways-touch" } else { "sideways" });
        let app = if touch { App::new(s).touch_screen() } else { App::new(s) };
        let mut h = Harness::builder().with_size(egui::vec2(860.0, 400.0)).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run();
        assert_eq!(h.state().compact, touch);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// On a touch screen (the owner's request, 2026-12-18), the built-in theme packs the side
/// panels — the file explorer, Tags and Bookmarks drawers showed wide margins on a phone:
/// the built-in theme answers the root's `.is-mobile` with tighter margins, and a row asks
/// no more than the finger needs.
#[test]
fn the_phone_packs_the_side_panels() {
    let mut look = crate::look::Look::new(Session::new(sample_document()).appearance.theme().clone());
    let item = [crate::shell::EXPLORER, pyrite_engine::style::Node::new("item")];
    let (panel, row) = (look.style(&[crate::shell::EXPLORER]).padding.left, look.style(&item).padding.left);
    assert_eq!((panel, row), (8.0, 6.0), "the desktop panel");
    look.finger = true;
    let (panel, row) = (look.style(&[crate::shell::EXPLORER]).padding.left, look.style(&item).padding.left);
    assert_eq!((panel, row), (6.0, 4.0), "the phone panel");
    assert_eq!(look.row_target(20.0), crate::look::FINGER_ROW, "a row for a finger");
    assert_eq!(look.target(20.0), crate::look::FINGER, "a button for a finger");
}

/// A finger dragged from `from` to `to` in steps, with the pointer events a touch screen sends
/// along; whether something was picked up on the way (a row, to drop elsewhere).
fn finger_drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) -> bool {
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(3),
        phase,
        pos,
        force: None,
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(touch(egui::TouchPhase::Start, from));
    h.event(egui::Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    let mut picked = false;
    for k in 1..=8 {
        let p = from + (to - from) * (k as f32 / 8.0);
        h.event(touch(egui::TouchPhase::Move, p));
        h.event(egui::Event::PointerMoved(p));
        h.step();
        picked |= egui::DragAndDrop::has_any_payload(&h.ctx);
    }
    h.event(touch(egui::TouchPhase::End, to));
    h.event(button(to, false));
    h.event(egui::Event::PointerGone);
    h.run();
    picked
}

/// On a phone (#35), a finger dragged up or down the file explorer's drawer scrolls it, as in
/// Obsidian: the row under it isn't picked up (a file moves from its menu, Move file to…).
#[test]
fn a_finger_scrolls_the_explorers_drawer() {
    let (dir, mut s) = vault("drawer-scroll");
    for i in 0..80 {
        std::fs::write(dir.join(format!("N{i:02}.md")), "x\n").unwrap();
    }
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    h.state_mut().run("workspace.toggleLeftSidebar", json!({"value": true}));
    h.run();
    let row = |h: &Harness<'_, App>| h.query_all_by_label("N04").map(|n| n.rect()).find(|r| r.left() < 340.0);
    let before = row(&h).expect("in view");
    let from = before.center();
    let picked = finger_drag(&mut h, from, from - egui::vec2(0.0, 300.0));
    assert!(!picked, "no file picked up");
    assert!(row(&h).is_none_or(|r| r.top() < before.top() - 100.0), "scrolled: {:?} {before:?}", row(&h));
    assert!(h.state().session.workspace.left_sidebar, "the drawer still open");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The drawer follows the finger (the owner's request, 2026-11-24), as in Obsidian on a phone:
/// its edge stays under the finger while it holds it, out and back; let go, it goes where it is
/// nearer.
#[test]
fn a_drawer_follows_the_finger() {
    let (dir, mut s) = vault("drawer-follows");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    let touch = |phase, x: f32| egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(9),
        phase,
        pos: egui::pos2(x, 400.0),
        force: None,
    };
    let edge = |h: &Harness<'_, App>| h.ctx.memory(|m| m.area_rect(egui::Id::new(("drawer", true)))).map(|r| r.right());
    h.event(touch(egui::TouchPhase::Start, 40.0));
    h.run();
    for x in [80.0, 140.0] {
        h.event(touch(egui::TouchPhase::Move, x));
        h.run();
        let e = edge(&h).expect("drawn while held");
        assert!((e - (x - 40.0)).abs() < 2.0, "under the finger: {e} at {x}");
    }
    h.event(touch(egui::TouchPhase::Move, 100.0));
    h.run();
    assert!(edge(&h).is_some_and(|e| (e - 60.0).abs() < 2.0), "back with it");
    assert!(!h.state().session.workspace.left_sidebar, "not open while held");
    h.event(touch(egui::TouchPhase::End, 100.0));
    for _ in 0..3 {
        h.run();
    }
    assert!(!h.state().session.workspace.left_sidebar);
    let drawer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new(("drawer", true)));
    assert!(!h.ctx.memory(|m| m.areas().is_visible(&drawer)), "gone back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A window opened from a drawer (Help, Settings) shows: the drawer, over everything, gives way
/// to it, else it hid the window and the swipes it waits for (owner's bug on a phone,
/// 2026-11-26: Help opened from the drawer, nothing showed and nothing answered).
#[test]
fn a_window_opened_from_a_drawer_shows() {
    let (dir, s) = vault("drawer-window");
    let mut h = narrow_harness(s);
    h.run();
    for id in ["workspace.openHelp", "workspace.openSettings"] {
        h.get_by_label("Toggle Left Sidebar").click();
        h.run();
        assert!(h.state().session.workspace.left_sidebar);
        let label = h.state().session.registry().get(id).unwrap().label;
        h.get_by_label(label).click();
        h.run();
        h.run();
        assert!(!h.state().session.workspace.left_sidebar, "{id}: the drawer gave way");
        let drawer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new(("drawer", true)));
        assert!(!h.ctx.memory(|m| m.areas().is_visible(&drawer)), "{id}: the drawer gone");
        if id == "workspace.openHelp" {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 800.0));
            let close = h.get_all_by_label("Close").map(|n| n.rect());
            for shown in close.chain([h.get_by_label_contains("Pyrite ").rect()]) {
                assert!(screen.contains_rect(shown), "{shown:?}");
            }
        }
        h.key_press(egui::Key::Escape);
        h.run();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone the Quick Switcher's field is at the bottom, over the keyboard, and its rows go
/// up from it: the best one nearest the field, as the commands' at the right (owner's request,
/// 2026-12-12); Up goes on to the next.
#[test]
fn a_phones_switcher_puts_the_best_row_by_its_field() {
    let (dir, s) = vault("phone-switcher");
    let mut h = narrow_harness(s);
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::O);
    h.run();
    let field = h.get_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().rect();
    let pal = h.state().palette.as_ref().expect("the switcher");
    assert_eq!(pal.selected, 0);
    let (a, b) = (h.get_by_label("A").rect(), h.get_by_label("B").rect());
    assert!(a.bottom() <= field.top() && b.bottom() <= field.top(), "over the field");
    // The first row is nearest the field.
    let (first, second) = if a.top() > b.top() { (a, b) } else { (b, a) };
    assert!(first.top() > second.top() && field.top() - first.bottom() < 20.0, "{first:?} {field:?}");
    h.key_press(egui::Key::ArrowUp);
    h.run();
    assert_eq!(h.state().palette.as_ref().map(|p| p.selected), Some(1));
    std::fs::remove_dir_all(dir).unwrap();
}
