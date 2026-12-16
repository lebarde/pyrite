//! A phone's bars (2026-12-16, as Obsidian's): the editing toolbar shows only over the soft
//! keyboard, and the navigation bar gives way to it; a drawer is full width on a phone in
//! portrait and capped on a wider window. The keyboard is the window's bottom inset,
//! as the phone's glue gives it (Android's room, iOS's safe area).
#![cfg(not(target_arch = "wasm32"))]

use egui::Pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::App;
use crate::tests_sheet::{PHONE, phone, rect_of, tap, vault};

/// The soft keyboard's height in points, in a test (a phone's keyboard in portrait is about this).
const KEYBOARD: f32 = 300.0;

/// Tells the window the keyboard takes its foot: the room the content has is above it, as the
/// phone's glue tells it (`safe_area_insets`, which iOS sets from the keyboard's height).
fn keyboard_up(h: &mut Harness<'static, App>, height: f32) {
    h.input_mut().safe_area_insets =
        Some(egui::SafeAreaInsets(egui::epaint::MarginF32 { bottom: height, ..Default::default() }));
    h.state_mut().soft_keyboard_shown(height > 0.0);
    h.run();
}

/// The editing toolbar (Bold and its row) shows only while the keyboard is up for the note; the
/// navigation bar hides while it is up, and comes back when it goes.
#[test]
fn the_editing_toolbar_shows_only_over_the_keyboard() {
    let (dir, s) = vault("keyboard-toolbar");
    let mut h = phone(s);
    h.run();
    tap(&mut h, Pos2::new(200.0, 300.0));
    h.run();
    assert!(h.query_by_label("Bold").is_none(), "no keyboard: no editing toolbar");
    assert!(h.query_by_label("Navigate Back").is_some(), "no keyboard: the navigation bar shows");
    keyboard_up(&mut h, KEYBOARD);
    let row = h.get_by_label("Bold").rect().center().y;
    assert!(row > PHONE.1 - KEYBOARD - 60.0 && row < PHONE.1 - KEYBOARD, "right above the keyboard: {row}");
    assert!(h.query_by_label("Navigate Back").is_none(), "the keyboard is up: the navigation bar hides");
    keyboard_up(&mut h, 0.0);
    assert!(h.query_by_label("Bold").is_none(), "the keyboard went: the toolbar goes");
    assert!(h.query_by_label("Navigate Back").is_some(), "and the navigation bar is back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drawer fills a phone held upright, and on a wider window (a phone turned sideways, 900 × 412)
/// it takes at most 400 points, the note beside it visible; a tap on the note closes it.
#[test]
fn a_drawer_fills_a_phone_and_is_capped_on_a_wider_window() {
    // Portrait: the drawer is as wide as the window.
    let (dir, s) = vault("drawer-portrait");
    let mut h = phone(s);
    h.run();
    h.state_mut().run("workspace.toggleLeftSidebar", json!({"value": true}));
    h.run();
    let ctx = h.ctx.clone();
    let width = crate::frame::drawer_size(&ctx).x;
    assert_eq!(width, PHONE.0, "a phone in portrait: the drawer is all its width");
    let _ = std::fs::remove_dir_all(&dir);

    // Landscape: a 900 × 412 window keeps the phone's layout, and its drawer is capped.
    let (dir, s) = vault("drawer-landscape");
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 412.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s).touch_screen(),
    );
    h.run();
    assert!(h.state().compact, "a phone's layout on a wide window: the shorter side decides");
    h.state_mut().run("workspace.toggleLeftSidebar", json!({"value": true}));
    h.run();
    let ctx = h.ctx.clone();
    let width = crate::frame::drawer_size(&ctx).x;
    assert_eq!(width, 400.0, "capped at 400 points on a wide window");
    assert!(rect_of(&h, "Switch vault").left() < 400.0, "the drawer's contents are in it");
    // The note beside the drawer is visible: a tap there closes the drawer.
    tap(&mut h, Pos2::new(800.0, 200.0));
    h.run();
    assert!(h.query_by_label("Switch vault").is_none(), "a tap on the note closed the drawer");
    let _ = std::fs::remove_dir_all(&dir);
}
