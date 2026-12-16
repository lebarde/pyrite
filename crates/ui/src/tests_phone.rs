//! A phone's bars (2026-12-16, as Obsidian's): the editing toolbar shows only over the soft
//! keyboard, and the navigation bar gives way to it. The keyboard is the window's bottom inset,
//! as the phone's glue gives it (Android's room, iOS's safe area).
#![cfg(not(target_arch = "wasm32"))]

use egui::Pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::App;
use crate::tests_sheet::{PHONE, phone, tap, vault};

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
