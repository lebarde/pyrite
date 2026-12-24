//! The window's tests: egui_kittest drives the real `App` (clicks, keys, the accessibility
//! tree) and checks the session. One file per theme; what several share is here.

mod bases;
mod canvas;
mod chat;
mod direction;
mod dock;
mod editor;
mod embeddings;
mod explorer;
mod files;
mod gestures;
mod graph;
mod keyboard;
mod links;
mod media;
mod narrow;
mod palette;
mod panels;
mod phone;

mod prints;
mod properties;
mod rendering;
mod settings;
mod sheet;
mod tables;
mod tabs;
mod terminal;
mod touch;
mod transition;
mod vaults;
mod vim;
mod widgets;
mod window;

use crate::*;
use egui::{Key, Modifiers};
use pyrite_engine::Session;
use pyrite_engine::sample::sample_document;
use serde_json::json;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

/// One frame of the window, as eframe runs it.
fn frame(ui: &mut egui::Ui, app: &mut App) {
    let ctx = ui.ctx().clone();
    app.logic(&ctx);
    app.ui(ui);
}

/// A window of 900 by 600 points on `s`.
fn harness(s: Session) -> Harness<'static, App> {
    Harness::builder().with_size(egui::vec2(900.0, 600.0)).build_ui_state(frame, App::new(s))
}

fn click(h: &mut Harness<'static, App>, p: egui::Pos2) {
    h.hover_at(p);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    // One frame: its output holds what the click asked the window to do.
    h.step();
}

/// The system's temp folder as the app shows and stores paths: its links followed (on macOS
/// `/var` is `/private/var`, which is what the app's canonical paths carry), and without the
/// `\\?\` that `std::fs::canonicalize` puts on Windows.
fn temp_root() -> std::path::PathBuf {
    let tmp = std::env::temp_dir();
    let Ok(real) = std::fs::canonicalize(&tmp) else { return tmp };
    match real.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => real,
    }
}

/// An empty folder of the test's own: `name` says which test, the process which run.
fn fresh_dir(name: &str) -> std::path::PathBuf {
    let dir = temp_root().join(format!("pyrite-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A vault on disk for the shell tests: `A.md`, and `sub/B.md` linking to it.
fn vault(name: &str) -> (std::path::PathBuf, Session) {
    let dir = fresh_dir(name);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("A.md"), "# A\nalpha\n").unwrap();
    std::fs::write(dir.join("sub/B.md"), "see [[A]]\n").unwrap();
    let mut s = Session::new(pyrite_engine::model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.run();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run();
    for k in 1..=6 {
        let p = from + (to - from) * (k as f32 / 6.0);
        h.event(egui::Event::PointerMoved(p));
        h.run();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    h.run();
}

/// A frame of the desktop app: its input goes through [`App::raw_input`] first.
fn desktop_step(h: &mut Harness<'static, App>) {
    let ctx = h.ctx.clone();
    let mut raw = std::mem::take(h.input_mut());
    h.state_mut().raw_input(&ctx, &mut raw);
    *h.input_mut() = raw;
    h.run();
}

fn pointer(h: &mut Harness<'static, App>, at: egui::Pos2, pressed: Option<bool>) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    if let Some(pressed) = pressed {
        let e = egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        h.input_mut().events.push(e);
    }
    desktop_step(h);
}

/// A real click: the press and the release in two frames, the pointer still in between.
fn real_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    pointer(h, at, None);
    pointer(h, at, Some(true));
    pointer(h, at, Some(false));
}

/// The sample note without its property: on top of the note, its field would be one more
/// text input to tell from the one a test looks for.
fn no_properties() -> Session {
    let mut s = Session::new(sample_document());
    s.tab.doc.frontmatter.clear();
    s
}

/// A vault with these notes open in tabs of one pane.
fn open_tabs(name: &str, notes: &[&str]) -> (std::path::PathBuf, Session) {
    let dir = fresh_dir(&format!("tabs-{name}"));
    for n in notes {
        std::fs::write(dir.join(format!("{n}.md")), format!("text of {n}\n")).unwrap();
    }
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    for (i, n) in notes.iter().enumerate() {
        s.run("file.open", &json!({"path": format!("{n}.md"), "newTab": i > 0})).unwrap();
    }
    (dir, s)
}

/// The node with this label highest in the window: a tab, rather than the file in the explorer
/// or the note's title.
fn top_most<'a, S: 'static>(h: &'a Harness<'_, S>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label).min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).expect("a node with this label")
}

/// A note open with the caret at its end, to type in.
fn typing_in(text: &str) -> Harness<'static, App> {
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.run("caret.docEnd", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    h
}

fn press(h: &mut Harness<'static, App>, p: egui::Pos2, button: egui::PointerButton, mods: Modifiers) {
    h.event(egui::Event::ModifiersChanged(mods));
    h.hover_at(p);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button, pressed, modifiers: mods });
    }
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

fn narrow_harness(s: Session) -> Harness<'static, App> {
    Harness::builder().with_size(egui::vec2(400.0, 800.0)).build_ui_state(frame, App::new(s))
}

/// A finger dragged from `from` by `dy` down, in steps.
fn pull(h: &mut Harness<'static, App>, from: egui::Pos2, dy: f32) {
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(8),
        phase,
        pos,
        force: None,
    };
    h.event(touch(egui::TouchPhase::Start, from));
    h.run();
    for step in 1..=4 {
        h.event(touch(egui::TouchPhase::Move, from + egui::vec2(0.0, dy * step as f32 / 4.0)));
        h.run();
    }
    h.event(touch(egui::TouchPhase::End, from + egui::vec2(0.0, dy)));
    h.run();
}

/// A secondary click (a long press, on a touch screen) at `p`.
fn secondary_at(h: &mut Harness<'static, App>, p: egui::Pos2) {
    h.hover_at(p);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
}

/// A click while something keeps the window drawing (a sound playing): steps, not runs.
fn tap(h: &mut Harness<'static, App>, p: egui::Pos2) {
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
