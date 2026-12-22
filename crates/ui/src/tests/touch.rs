//! A finger on the note: scrolling, selecting, the handles, the text bar.

use super::*;

/// On a touch screen (#32), a finger dragged on the note scrolls it, as on every phone: it
/// doesn't select. A long touch selects the word under it, for the menu that opens.
#[test]
fn a_finger_scrolls_the_note_and_a_long_touch_selects_a_word() {
    let (dir, mut s) = vault("finger-scroll");
    let long: String = (1..80).map(|i| format!("Paragraph {i} with some words.\n\n")).collect();
    std::fs::write(dir.join("Long.md"), long).unwrap();
    s.run("file.open", &json!({"path": "Long.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    // The last line laid out: further on once the note scrolled (the caret's line, out of
    // view, is laid out too).
    let first = |h: &Harness<'_, App>| h.state().editor.lines.iter().map(|l| l.block).max();
    let before = (first(&h), h.state().session.tab.sel);
    let (from, to) = (egui::pos2(200.0, 600.0), egui::pos2(200.0, 200.0));
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    };
    h.event(touch(egui::TouchPhase::Start, from));
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=8 {
        let p = from + (to - from) * (k as f32 / 8.0);
        h.event(touch(egui::TouchPhase::Move, p));
        h.event(egui::Event::PointerMoved(p));
        h.step();
    }
    h.event(touch(egui::TouchPhase::End, to));
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.event(egui::Event::PointerGone);
    h.run();
    assert_eq!(h.state().session.tab.sel, before.1, "nothing selected");
    assert!(first(&h) > before.0, "scrolled: {:?} {:?}", first(&h), before.0);

    // A long touch on a word.
    let line = h
        .state()
        .editor
        .lines
        .iter()
        .find(|l| l.screen_rect().top() > 300.0)
        .map(|l| (l.block, l.screen_rect()))
        .unwrap();
    let at = egui::pos2(line.1.left() + 20.0, line.1.center().y);
    h.event(touch(egui::TouchPhase::Start, at));
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    // Half a second and more, the finger still.
    for _ in 0..60 {
        h.step();
    }
    let sel = h.state().session.tab.sel;
    assert_eq!((sel.anchor.block, sel.anchor.off, sel.focus.off), (line.0, 0, "Paragraph".len()), "{sel:?}");
    // Not on a link: the text bar shows over the word (#35, M13), not the menu.
    assert!(h.query_by_label("Cut").is_some(), "the text bar");
    assert!(h.query_by_label("Copy link to block").is_none(), "no menu");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone (`touch_screen`) showing `text` as a note, 400 × 800.
fn on_a_phone(name: &str, text: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let (dir, mut s) = vault(name);
    std::fs::write(dir.join("Note.md"), text).unwrap();
    s.run("file.open", &json!({"path": "Note.md"})).unwrap();
    let h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    (dir, h)
}

/// The selection by touch (#35, M13), as Android's: a handle under each end of the selection,
/// dragged, moves that end; the text bar over it cuts, copies, pastes, selects all; used, it
/// goes away. With a mouse, neither shows.
#[test]
fn a_phone_selects_with_handles_and_a_text_bar() {
    use pyrite_engine::Selection;
    use pyrite_engine::model::Pos;
    let (dir, mut h) = on_a_phone("touch-select", "alpha beta gamma delta epsilon\n");
    h.state_mut().session.tab.sel = Selection { anchor: Pos::new(0, 6), focus: Pos::new(0, 10) };
    h.run();
    let knobs = h.state().editor.touch_handles().to_vec();
    assert_eq!(knobs.len(), 2, "two handles: {knobs:?}");
    assert!(knobs[0].x < knobs[1].x, "start left of end: {knobs:?}");
    for label in ["Cut", "Copy", "Paste", "Select All"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // The end's handle dragged right, over "gamma": the selection grows to it.
    let end = knobs[1];
    let to = end + egui::vec2(50.0, 0.0);
    drag(&mut h, end, to);
    let sel = h.state().session.tab.sel;
    assert_eq!(sel.anchor, Pos::new(0, 6), "{sel:?}");
    assert!(sel.focus.off > 10, "grew: {sel:?}");
    // The start's handle dragged past the end: the end stays, the start follows the finger.
    let knobs = h.state().editor.touch_handles().to_vec();
    drag(&mut h, knobs[0], knobs[0] - egui::vec2(40.0, 0.0));
    let after = h.state().session.tab.sel;
    assert_eq!(after.ordered().1, sel.focus, "the end stays: {after:?}");
    assert!(after.ordered().0.off < 6, "the start moved left: {after:?}");
    // Copy: the text on the clipboard, the bar put away.
    let text = h.state().session.selected_text();
    h.get_by_label("Copy").click();
    h.run();
    assert_eq!(h.state().session.clipboard, text);
    assert!(h.query_by_label("Cut").is_none(), "put away");
    // Select All brings it back with the whole note.
    h.state_mut().session.tab.sel = Selection { anchor: Pos::new(0, 0), focus: Pos::new(0, 5) };
    h.run();
    h.get_by_label("Select All").click();
    h.run();
    assert_eq!(h.state().session.selected_text(), "alpha beta gamma delta epsilon");
    let _ = std::fs::remove_dir_all(&dir);

    // With a mouse: no handles, no bar.
    let (dir, mut s) = vault("mouse-select");
    std::fs::write(dir.join("Note.md"), "alpha beta\n").unwrap();
    s.run("file.open", &json!({"path": "Note.md"})).unwrap();
    s.tab.sel = Selection { anchor: Pos::new(0, 0), focus: Pos::new(0, 5) };
    let mut h = harness(s);
    h.run();
    assert!(h.state().editor.touch_handles().is_empty());
    assert!(h.query_by_label("Select All").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A selection's handle dragged sideways by a finger is the selection's (the owner's bug on a
/// phone, 2026-12-18): it grows, and the left drawer, which a finger swiped right over the note
/// pulls out, stays in; nor does a long touch (which selects a word) then dragged sideways. A
/// finger swiped on the text, away from the handles, still pulls it out.
#[test]
fn a_finger_on_a_selection_handle_opens_no_drawer() {
    use pyrite_engine::Selection;
    use pyrite_engine::model::Pos;
    let (dir, mut h) = on_a_phone("touch-select-drawer", "alpha beta gamma delta epsilon\n\n\n\n\n\n\n\n\n\nend\n");
    h.state_mut().session.tab.sel = Selection { anchor: Pos::new(0, 6), focus: Pos::new(0, 10) };
    h.run();
    let end = h.state().editor.touch_handles().get(1).copied().expect("the end's handle");
    finger_frames(&mut h, end, egui::pos2(390.0, end.y), 0.0);
    let sel = h.state().session.tab.sel;
    assert!(sel.ordered().1.off > 10, "the selection grew: {sel:?}");
    let drawers = |h: &Harness<'_, App>| {
        let w = h.state().session.workspace;
        (w.left_sidebar, w.right_sidebar)
    };
    assert_eq!(drawers(&h), (false, false), "no drawer for the handle");
    // Away from the handles, lower in the note: a long touch, then sideways.
    let y = h.state().editor.lines.iter().find(|l| l.block == 6).map(|l| l.screen_rect().center().y).unwrap();
    h.state_mut().session.tab.sel = Selection::caret(Pos::new(10, 0));
    h.run();
    let word = h.state().editor.lines.iter().find(|l| l.block == 10).map(|l| l.screen_rect()).unwrap();
    let at = egui::pos2(word.left() + 8.0, word.center().y);
    finger_frames(&mut h, at, at + egui::vec2(270.0, 0.0), 1.0);
    let sel = h.state().session.tab.sel;
    assert_eq!(sel.ordered(), (Pos::new(10, 0), Pos::new(10, 3)), "the long touch selected the word");
    assert_eq!(drawers(&h), (false, false), "no drawer after a long touch");
    // A swipe.
    h.state_mut().session.tab.sel = Selection::caret(Pos::new(10, 0));
    h.run();
    finger_frames(&mut h, egui::pos2(60.0, y), egui::pos2(330.0, y), 0.0);
    assert!(h.state().session.workspace.left_sidebar, "a swipe on the text pulls the left drawer out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tap on a phone places the caret with its handle under it (#35, M13); dragged, the caret
/// follows; tapped, the bar offers Paste; typing puts the handle away.
#[test]
fn a_phone_moves_the_caret_by_its_handle() {
    let (dir, mut h) = on_a_phone("touch-caret", "alpha beta gamma delta epsilon\n");
    h.run();
    let line = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.screen_rect()).unwrap();
    click(&mut h, egui::pos2(line.left() + 2.0, line.center().y));
    h.run();
    let knobs = h.state().editor.touch_handles().to_vec();
    assert_eq!(knobs.len(), 1, "the caret's handle: {knobs:?}");
    let before = h.state().session.tab.sel;
    assert!(before.is_collapsed());
    drag(&mut h, knobs[0], knobs[0] + egui::vec2(60.0, 0.0));
    let moved = h.state().session.tab.sel;
    assert!(moved.is_collapsed() && moved.focus.off > before.focus.off, "{before:?} → {moved:?}");
    // Tapped, the bar: Paste, but nothing to cut.
    let knob = h.state().editor.touch_handles()[0];
    click(&mut h, knob);
    h.run();
    assert!(h.query_by_label("Paste").is_some(), "the bar at the caret");
    assert!(h.query_by_label("Cut").is_none());
    // Typing: the handle and the bar go.
    h.state_mut().session.run("text.insert", &json!({"text": "x"})).unwrap();
    h.run();
    assert!(h.state().editor.touch_handles().is_empty(), "put away");
    assert!(h.query_by_label("Paste").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Share (#35, M10): where the system has a share sheet (a phone), a note's menu and the
/// palette offer Share, which hands the note's name and text to the app; elsewhere neither.
#[test]
fn a_note_is_shared_where_the_system_has_a_share_sheet() {
    for sheet in [true, false] {
        let (dir, mut s) = vault(if sheet { "share" } else { "no-share" });
        s.share_sheet = sheet;
        let mut h = harness(s);
        h.run();
        let listed = h.state().palette_commands("share").iter().any(|c| c.id == "file.share");
        assert_eq!(listed, sheet, "palette");
        h.get_by_label("A").click_secondary();
        h.run();
        assert_eq!(h.query_by_label("Share").is_some(), sheet, "menu");
        if sheet {
            h.get_by_label("Share").click();
            h.run();
            let shared = h.state_mut().take_share_request().expect("handed to the app");
            assert_eq!(shared.title, "A");
            assert!(h.state_mut().take_share_request().is_none(), "once");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A touch screen has no keyboard to teach (#32): the status bar's shortcut hints and an empty
/// tab's shortcuts aren't shown.
#[test]
fn a_touch_screen_shows_no_shortcuts() {
    let (dir, mut s) = vault("no-keys");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = narrow_harness(s);
    h.run();
    assert!(h.query_by_label_contains("Commands").is_some(), "with a keyboard");
    let mut h = Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new({
            let mut s = vault("no-keys-touch").1;
            s.run("file.open", &json!({"path": "A.md"})).unwrap();
            s
        })
        .touch_screen(),
    );
    h.run();
    assert!(h.query_by_label_contains("Commands").is_none());
    let session = &h.state().session;
    assert!(crate::panes::empty_tab_actions(session, true).iter().all(|(_, key, _)| key.is_empty()));
    // A touch screen's, as Obsidian's on a phone (#35, M36): a new note, base or canvas.
    let ids: Vec<_> = crate::panes::empty_tab_actions(session, true).into_iter().map(|(_, _, id)| id).collect();
    assert_eq!(ids, ["file.new", "bases.new", "canvas.new", "nav.quickSwitcher"]);
    assert!(crate::panes::empty_tab_actions(session, false).iter().any(|(_, key, _)| !key.is_empty()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(temp_root().join(format!("pyrite-ui-no-keys-touch-{}", std::process::id())));
}

/// On a touch screen (#32), what a finger touches is big enough for it, as phones ask: the
/// toolbar's and the title bar's buttons, a panel's buttons, the navigation bar are at least
/// 44 points across (Android's 48 dp, Apple's 44 pt); a panel's rows (files, tags, bookmarks)
/// are at least 40 (the owner's request, 2026-12-18: at 44 the phone's drawer wasted its room).
/// The icons keep their size.
#[test]
fn a_touch_screen_has_targets_for_a_finger() {
    let (dir, mut s) = vault("finger");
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
    let big = |h: &Harness<'_, App>, label: &str, least: f32| {
        let r = h.get_by_label(label).rect();
        assert!(r.height() >= least, "{label}: {r:?}");
    };
    // The navigation bar shows while the keyboard is down.
    big(&h, "Navigate Back", crate::look::FINGER);
    // The editing toolbar shows over the keyboard, which a touch on the note asks for.
    let note = h.state().editor.lines.first().map(|l| l.screen_rect().center()).unwrap();
    click(&mut h, note);
    h.state_mut().soft_keyboard_shown(true);
    h.run();
    for label in ["Bold", "Undo", "Toggle Left Sidebar"] {
        big(&h, label, crate::look::FINGER);
    }
    h.get_by_label("Toggle Left Sidebar").click();
    h.run();
    big(&h, "sub", crate::look::FINGER_ROW);
    // A panel's row asks only the finger's row, not a button's 44: the drawer shows more rows.
    let row = h.get_by_label("sub").rect().height();
    assert!(row < crate::look::FINGER, "a panel's row is {row} tall, a button's {}", crate::look::FINGER);
    big(&h, "New note", crate::look::FINGER);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A finger dragged from `from` to `to` in steps, each touch in the same frame as the pointer
/// events it brings (as egui-winit sends them on a phone; `Harness::event` gives each event a
/// frame of its own), after holding it still `hold` seconds where it touched.
fn finger_frames(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2, hold: f64) {
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(4),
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
    let frame = |h: &mut Harness<'static, App>, events: Vec<egui::Event>| {
        h.input_mut().events.extend(events);
        h.step();
    };
    frame(h, vec![touch(egui::TouchPhase::Start, from), egui::Event::PointerMoved(from), button(from, true)]);
    if hold > 0.0 {
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + hold);
        frame(h, Vec::new());
    }
    for k in 1..=8 {
        let p = from + (to - from) * (k as f32 / 8.0);
        frame(h, vec![touch(egui::TouchPhase::Move, p), egui::Event::PointerMoved(p)]);
    }
    frame(h, vec![touch(egui::TouchPhase::End, to), button(to, false), egui::Event::PointerGone]);
    // Long enough for a drawer let go to get where it goes.
    h.run_steps(60);
}

/// On a phone, the blank room under a short note is the note's (owner's request, 2026-11-26),
/// as in Obsidian: touched anywhere there, the caret goes to the note's end and the keyboard
/// may show.
#[test]
fn a_touch_under_a_short_note_writes_at_its_end() {
    use pyrite_engine::model::Pos;
    let (dir, mut h) = on_a_phone("touch-below", "alpha\nbeta");
    h.run();
    let at = egui::pos2(60.0, 600.0);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run();
    }
    let sel = h.state().session.tab.sel;
    assert!(sel.is_collapsed() && sel.focus == Pos::new(1, 4), "{sel:?}");
    assert!(h.state().editor.touched, "the keyboard may show");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-12-07): on a phone, a new note is empty and its title has the keyboard; a
/// touch anywhere under it puts the caret in the note, and what is typed goes there. A finger's
/// touch: moved there and pressed in one frame, lifted the next, then gone.
#[test]
fn a_touch_in_a_new_notes_blank_room_writes_in_it() {
    let (dir, mut h) = on_a_phone("touch-new", "x");
    h.run();
    h.state_mut().run("file.new", json!({}));
    h.state_mut().soft_keyboard_shown(true);
    h.run();
    h.run();
    for y in [300.0, 600.0] {
        let p = egui::pos2(200.0, y);
        let button = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.event(egui::Event::PointerMoved(p));
        h.event(button(true));
        h.step();
        h.event(button(false));
        h.event(egui::Event::PointerGone);
        h.step();
        h.step();
        assert!(h.state().editor.touched, "the note touched at {y}");
        assert!(h.output().platform_output.ime.is_some(), "the keyboard asked for at {y}");
        assert!(h.ctx.memory(|m| m.focused()).is_none(), "the title left at {y}");
    }
    h.input_mut().events.push(egui::Event::Text("Bonjour".into()));
    h.run();
    assert_eq!(h.state().session.tab.doc.plain_text(), "Bonjour");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a phone, the apps that act on a selected text (Translate…) are under the text bar's ⋮, as
/// in Android's: one touched gets the selection (the app hands it on), then the note's menu.
#[test]
fn a_phone_hands_a_selection_to_an_app() {
    use pyrite_engine::Selection;
    use pyrite_engine::model::Pos;
    let (dir, mut h) = on_a_phone("text-apps", "alpha beta gamma\n");
    h.state_mut().session.text_apps = vec!["Translate".into(), "Read aloud".into()];
    h.state_mut().session.tab.sel = Selection { anchor: Pos::new(0, 6), focus: Pos::new(0, 10) };
    h.run();
    assert!(h.query_by_label("Translate").is_none(), "under ⋮");
    h.get_by_label("More options").click();
    h.run();
    h.get_by_label("Translate").click();
    h.run();
    let asked = h.state_mut().take_text_action().expect("handed");
    assert_eq!((asked.app, asked.text.as_str(), asked.editable), (0, "beta", true));
    assert!(h.query_by_label("Read aloud").is_none(), "the bar put away");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-12-15, found testing on the owner's phone): with a word selected and the
/// text bar's ⋮ list open, the system's Back said « Press Back again to exit » and a second one
/// left the app with the list still open. As docs/android.md says, Back closes what is open over
/// the note first: the ⋮ list, then the selection (its bar with it), then it goes back in the tab.
#[test]
fn back_closes_the_text_bars_menu_then_the_selection() {
    use pyrite_engine::Selection;
    use pyrite_engine::model::Pos;
    let (dir, mut h) = on_a_phone("back-selection", "alpha beta gamma\n");
    h.state_mut().session.text_apps = vec!["Translate".into(), "Read aloud".into()];
    h.state_mut().session.tab.sel = Selection { anchor: Pos::new(0, 6), focus: Pos::new(0, 10) };
    h.run();
    h.get_by_label("More options").click();
    h.run();
    assert!(h.query_by_label("Translate").is_some(), "the ⋮ list is open");
    let closed = |h: &Harness<'_, App>| {
        h.output()
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.commands.contains(&egui::ViewportCommand::Close))
    };
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(h.query_by_label("Translate").is_none(), "the ⋮ list closes first");
    assert!(!h.state().session.tab.sel.is_collapsed(), "the selection stays");
    assert!(h.query_by_label("Press Back again to exit").is_none(), "no notice");
    assert!(!closed(&h), "the app stays open");
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(h.state().session.tab.sel.is_collapsed(), "then the selection goes");
    assert_eq!(h.state().session.tab.sel.focus, Pos::new(0, 10), "the caret stays where it was");
    assert!(h.query_by_label("More options").is_none(), "the bar goes with it");
    assert!(h.state().session.tab.path.as_ref().is_some_and(|p| p.ends_with("Note.md")), "still in the note");
    assert!(!closed(&h), "the app stays open");
    let _ = std::fs::remove_dir_all(&dir);
}
