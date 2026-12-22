//! A phone's sheets (2026-12-16, as Obsidian's): the ☰ menu and the note's ⋮ rise from the foot
//! of the window, their rows as tall as a finger touches; a tap on the dimmed window, Back or a
//! swipe down on the grip closes them; an entry runs its command. The vault switcher of the
//! left drawer is a sheet too.
#![cfg(not(target_arch = "wasm32"))]

use egui::{Key, Modifiers, Pos2, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::Session;
use serde_json::json;

use crate::App;

/// The window of a phone, 412 × 900 points, touched.
pub(super) const PHONE: (f32, f32) = (412.0, 900.0);
/// The least a touched row is tall (Android's 48 dp).
const FINGER: f32 = 48.0;

/// A phone showing the session's vault and note.
pub(super) fn phone(s: Session) -> Harness<'static, App> {
    Harness::builder().with_size(egui::vec2(PHONE.0, PHONE.1)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    )
}

/// A vault on disk: `A.md`, and `Other.md` (for a second vault, in the list of vaults).
pub(super) fn vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = crate::tests::temp_root().join(format!("pyrite-ui-sheet-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    (dir, s)
}

/// A tap at `p`: a press and a release there.
pub(super) fn tap(h: &mut Harness<'static, App>, p: Pos2) {
    h.hover_at(p);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
}

/// A drag from `from` down by `down` points, released.
pub(super) fn swipe_down(h: &mut Harness<'static, App>, from: Pos2, down: f32) {
    h.hover_at(from);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(from + egui::vec2(0.0, down * k as f32 / 6.0)));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: from + egui::vec2(0.0, down),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
}

/// The rectangle of the labelled node, taken by its label exactly (the last one shown: a title
/// bar's button can share a command's label).
pub(super) fn rect_of(h: &Harness<'static, App>, label: &str) -> Rect {
    h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no {label:?}")).rect()
}

#[test]
fn the_ribbon_menu_rises_as_a_sheet_of_finger_sized_rows() {
    let (dir, s) = vault("ribbon");
    let mut h = phone(s);
    h.run();
    assert!(h.query_by_label("Open Command Palette").is_none(), "shut at first");
    h.get_by_label("Ribbon").click();
    h.run();
    let row = rect_of(&h, "Open Command Palette");
    assert!(row.height() >= FINGER, "a row is {} tall, not a finger's {FINGER}", row.height());
    assert!(row.center().y > PHONE.1 / 2.0, "the sheet stands at the foot: {row:?}");
    // An entry runs its command, and the sheet goes.
    h.get_by_label("Open Command Palette").click();
    h.run();
    assert!(h.state().palette.is_some(), "the entry ran");
    h.key_press(Key::Escape);
    h.run();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tap_on_the_dimmed_window_or_back_closes_the_ribbon_menu() {
    let (dir, s) = vault("dim");
    let mut h = phone(s);
    h.run();
    h.get_by_label("Ribbon").click();
    h.run();
    assert!(h.query_by_label("Open Command Palette").is_some());
    // The title bar is dimmed, not the sheet: a tap there closes the sheet.
    tap(&mut h, Pos2::new(200.0, 30.0));
    h.run();
    assert!(h.query_by_label("Open Command Palette").is_none(), "the dim closed the sheet");
    h.get_by_label("Ribbon").click();
    h.run();
    h.key_press(Key::BrowserBack);
    h.run();
    assert!(h.query_by_label("Open Command Palette").is_none(), "Back closed the sheet");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_swipe_down_on_the_grip_closes_the_sheet() {
    let (dir, s) = vault("swipe");
    let mut h = phone(s);
    h.run();
    h.get_by_label("Ribbon").click();
    h.run();
    // The sheet's topmost row: the grip is the strip above it.
    let top = h
        .get_all_by_role(egui::accesskit::Role::Button)
        .map(|n| n.rect())
        .filter(|r| r.bottom() <= PHONE.1 && r.top() > PHONE.1 * 0.45)
        .map(|r| r.top())
        .fold(f32::MAX, f32::min);
    assert!(top < PHONE.1 * 0.75, "the sheet's top is {top}");
    let grip = Pos2::new(PHONE.0 / 2.0, top - 12.0);
    swipe_down(&mut h, grip, 120.0);
    h.run();
    assert!(h.query_by_label("Open Command Palette").is_none(), "the swipe closed the sheet");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_note_menu_is_a_sheet_whose_entries_run_their_commands() {
    let (dir, s) = vault("more");
    let mut h = phone(s);
    h.run();
    h.get_by_label("Open the menu").click();
    h.run();
    let row = rect_of(&h, "Toggle Live Preview/Source Mode");
    assert!(row.height() >= FINGER, "a row is {} tall", row.height());
    assert!(rect_of(&h, "Close Active Tab").height() >= FINGER);
    h.get_all_by_label("Toggle Live Preview/Source Mode").last().unwrap().click();
    h.run();
    assert_eq!(h.state().session.appearance.mode, pyrite_engine::render::Mode::Source, "the entry ran");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A finger that starts on the sheet's grip and goes down does not pull the note down (the
/// command palette the quick action opens): the sheet takes it, as the dim and Back do.
#[test]
fn a_finger_on_the_sheet_does_not_pull_the_note_down() {
    let (dir, s) = vault("pull-over");
    let mut h = phone(s);
    h.run();
    h.get_by_label("Open the menu").click();
    h.run();
    let top = h
        .get_all_by_role(egui::accesskit::Role::Button)
        .map(|n| n.rect())
        .filter(|r| r.bottom() <= PHONE.1 && r.top() > PHONE.1 * 0.45)
        .map(|r| r.top())
        .fold(f32::MAX, f32::min);
    let from = Pos2::new(PHONE.0 / 2.0, top - 12.0);
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(9),
        phase,
        pos,
        force: None,
    };
    h.event(touch(egui::TouchPhase::Start, from));
    h.run();
    for step in 1..=6 {
        h.event(touch(egui::TouchPhase::Move, from + egui::vec2(0.0, 200.0 * step as f32 / 6.0)));
        h.run();
    }
    h.event(touch(egui::TouchPhase::End, from + egui::vec2(0.0, 200.0)));
    h.run();
    assert!(h.state().palette.is_none(), "the pull down opened the palette under the sheet");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_vault_switcher_is_a_sheet_and_picking_a_vault_opens_it() {
    let (dir, mut s) = vault("switch");
    let other = crate::tests::temp_root().join(format!("pyrite-ui-sheet-other-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&other);
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("B.md"), "# B\n").unwrap();
    s.recent_vaults = Some(other.with_extension("json"));
    s.run("vault.open", &json!({"path": other.to_str().unwrap()})).unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let mut h = phone(s);
    h.run();
    h.state_mut().run("workspace.toggleLeftSidebar", json!({"value": true}));
    h.run();
    h.get_by_label("Switch vault").click();
    h.run();
    let other_name = other.file_name().unwrap().to_string_lossy().into_owned();
    let row = rect_of(&h, &other_name);
    assert!(row.height() >= FINGER, "a vault's row is {} tall", row.height());
    let manage = rect_of(&h, "Manage vaults…");
    assert!(manage.height() >= FINGER && manage.top() > row.top(), "Manage vaults… is the last row");
    h.get_all_by_label(&other_name).last().unwrap().click();
    h.run();
    assert_eq!(h.state().session.vault_root.as_deref(), Some(other.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
    let _ = std::fs::remove_file(other.with_extension("json"));
}

/// A finger pulled down from `from` by 200 points, as a phone sends it: touches, and the
/// pointer they move.
fn pull_down(h: &mut Harness<'static, App>, from: Pos2) {
    let events = |phase, pos| {
        let touch =
            egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(9), phase, pos, force: None };
        let mut events = vec![touch, egui::Event::PointerMoved(pos)];
        if phase != egui::TouchPhase::Move {
            let pressed = phase == egui::TouchPhase::Start;
            let button = egui::PointerButton::Primary;
            events.push(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
        }
        events
    };
    for e in events(egui::TouchPhase::Start, from) {
        h.event(e);
    }
    h.step();
    for step in 1..=6 {
        for e in events(egui::TouchPhase::Move, from + egui::vec2(0.0, 200.0 * step as f32 / 6.0)) {
            h.event(e);
        }
        h.step();
    }
    for e in events(egui::TouchPhase::End, from + egui::vec2(0.0, 200.0)) {
        h.event(e);
    }
    h.event(egui::Event::PointerGone);
    h.run();
}

/// Owner's bugs (2026-12-16, on the phone): a finger going down over an open drawer, left or
/// right, or over the list of tabs, opened the command palette, as if it pulled the note down.
/// Over them, it only scrolls them; over the note alone, it still pulls.
#[test]
fn a_finger_down_over_a_drawer_or_the_tabs_does_not_pull_the_note_down() {
    let (dir, s) = vault("pull-drawer");
    let mut h = phone(s);
    h.run();
    let from = Pos2::new(PHONE.0 / 2.0, PHONE.1 * 0.3);
    for side in ["workspace.toggleLeftSidebar", "workspace.toggleRightSidebar"] {
        h.state_mut().run(side, json!({"value": true}));
        h.run();
        pull_down(&mut h, from);
        assert!(h.state().palette.is_none(), "{side}: the pull down opened the palette over the drawer");
        h.state_mut().run(side, json!({"value": false}));
        h.run();
    }
    h.get_by_label("List Tabs").click();
    h.run();
    assert!(egui::Popup::is_any_open(&h.ctx), "the tabs are listed");
    pull_down(&mut h, Pos2::new(PHONE.0 / 2.0, PHONE.1 * 0.7));
    assert!(h.state().palette.is_none(), "the pull down opened the palette over the tabs");
    h.key_press(Key::BrowserBack);
    h.run();
    pull_down(&mut h, from);
    assert!(h.state().palette.is_some(), "over the note alone, the pull opens the palette");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-12-16, on the phone): a long note scrolled by a finger seemed to go at one
/// speed, then stop short (egui's glide loses the same speed every second). Flung, it glides on
/// as the lists do, faster at first, slowing down all the way.
#[test]
fn a_long_note_flung_glides_and_slows_down() {
    let (dir, s) = vault("note-glide");
    let long: String = (0..400).map(|i| format!("Line {i}\n")).collect();
    std::fs::write(dir.join("Long.md"), long).unwrap();
    let mut s = s;
    s.run("file.open", &json!({"path": "Long.md"})).unwrap();
    // A phone's frames: sixty a second.
    let mut h = Harness::builder().with_size(egui::vec2(PHONE.0, PHONE.1)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    let offset = |h: &Harness<'static, App>| h.state().editor.last_offset.map_or(0.0, |(_, y, _)| y);
    let from = Pos2::new(PHONE.0 / 2.0, PHONE.1 * 0.7);
    let events = |phase, pos| {
        let touch =
            egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(4), phase, pos, force: None };
        let mut events = vec![touch, egui::Event::PointerMoved(pos)];
        if phase != egui::TouchPhase::Move {
            let pressed = phase == egui::TouchPhase::Start;
            let button = egui::PointerButton::Primary;
            events.push(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
        }
        events
    };
    for e in events(egui::TouchPhase::Start, from) {
        h.event(e);
    }
    h.step();
    // Up 240 points in six frames: about 1,400 points a second.
    for k in 1..=6 {
        for e in events(egui::TouchPhase::Move, from - egui::vec2(0.0, 40.0 * k as f32)) {
            h.event(e);
        }
        h.step();
    }
    let held = offset(&h);
    assert!(held > 150.0, "the note followed the finger: {held}");
    for e in events(egui::TouchPhase::End, from - egui::vec2(0.0, 240.0)) {
        h.event(e);
    }
    h.event(egui::Event::PointerGone);
    h.step();
    let mut steps = Vec::new();
    for _ in 0..4 {
        let a = offset(&h);
        for _ in 0..6 {
            h.step();
        }
        steps.push(offset(&h) - a);
    }
    assert!(steps[0] > 50.0, "it glides: {steps:?}");
    assert!(steps.windows(2).all(|w| w[1] < w[0]), "slowing down all the way: {steps:?}");
    // A glide that goes a constant step at first and stops short would show equal steps.
    assert!(steps[1] < 0.95 * steps[0], "slowing from the start: {steps:?}");
    assert!(h.state().palette.is_none(), "scrolled, not pulled");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-12-17, on the phone): the finger seemed not to grip the note. Among the
/// causes, the bars hid as the note scrolled down and the note grew up into their room, its
/// text jumping by a bar's height under the finger. Dragged up, the text follows the finger
/// point for point at every frame, while the bars hide and when they come back.
#[test]
fn the_text_stays_under_the_finger_while_the_bars_hide_and_come_back() {
    let (dir, s) = vault("note-grip");
    let long: String = (0..400).map(|i| format!("Line {i}\n")).collect();
    std::fs::write(dir.join("Long.md"), long).unwrap();
    let mut s = s;
    s.run("file.open", &json!({"path": "Long.md"})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(PHONE.0, PHONE.1)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    assert!(!h.state().bars_hidden);
    let finger = |h: &mut Harness<'static, App>, phase, pos| {
        let touch =
            egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(5), phase, pos, force: None };
        h.event(touch);
        h.event(egui::Event::PointerMoved(pos));
        if phase != egui::TouchPhase::Move {
            let pressed = phase == egui::TouchPhase::Start;
            let button = egui::PointerButton::Primary;
            h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
        }
        h.step();
    };
    // A line in the middle of the screen, followed.
    let line = 20;
    let y = |h: &Harness<'static, App>| h.state().editor.line_frame(line).map(|r| r.top());
    let mut at = Pos2::new(PHONE.0 / 2.0, PHONE.1 * 0.8);
    finger(&mut h, egui::TouchPhase::Start, at);
    let (mut hid, mut followed) = (false, 0);
    // Up by 6 points a frame, then down again: the bars hide, then come back.
    let steps: Vec<f32> = std::iter::repeat_n(-6.0, 50).chain(std::iter::repeat_n(6.0, 50)).collect();
    for dy in steps {
        let before = y(&h);
        at.y += dy;
        finger(&mut h, egui::TouchPhase::Move, at);
        hid |= h.state().bars_hidden;
        if let (Some(a), Some(b)) = (before, y(&h)) {
            // From the frame the touch is a scroll on, the line moves with the finger.
            if (b - a).abs() > 0.0 {
                followed += 1;
                assert!((b - a - dy).abs() < 0.5, "the text jumped: {a} → {b} for a finger moving {dy}");
            }
        }
    }
    finger(&mut h, egui::TouchPhase::End, at);
    assert!(hid, "the bars hid on the way");
    assert!(!h.state().bars_hidden, "and came back");
    assert!(followed > 80, "the line followed the finger: {followed} frames");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-12-17, on the phone): a task's box is ticked with a tap, and the
/// keyboard doesn't come for it (nor for a link or a fold: they act, they don't write). A tap
/// on the text still brings it.
#[test]
fn ticking_a_box_does_not_bring_the_keyboard() {
    let (dir, s) = vault("tick");
    std::fs::write(dir.join("Tasks.md"), "intro\n- [ ] buy milk\n").unwrap();
    let mut s = s;
    s.run("file.open", &json!({"path": "Tasks.md"})).unwrap();
    let mut h = phone(s);
    h.run();
    let p = h.state().editor.checkbox_center(1).expect("the box is drawn");
    tap(&mut h, p);
    h.run();
    assert!(h.state().session.tab.doc.plain_text().starts_with("intro\n- [x] buy milk"), "ticked");
    assert!(h.output().platform_output.ime.is_none(), "the tick brought the keyboard");
    let text = h.state().editor.lines.first().map(|l| l.screen_rect().center()).expect("laid out");
    tap(&mut h, text);
    h.run();
    assert!(h.output().platform_output.ime.is_some(), "a tap on the text brings it");
    let _ = std::fs::remove_dir_all(&dir);
}
