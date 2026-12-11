//! The window's performance benchmarks: how long a frame takes on colossal data.
//!
//! A frame is what the desktop app does sixty times a second: [`App::logic`] and [`App::ui`]
//! inside `egui::Context::run_ui`, then the tessellation of the shapes into triangles. Only
//! the GPU upload and the drawing are left out. The data comes from the engine's fixtures
//! (`engine::synthetic::bench`): a note of 200,000 lines, a vault of 20,000 notes, its graph,
//! a canvas of 10,000 cards, 100 tabs. The budget of a frame is 16 ms (60 frames a second).
//!
//! Ignored tests, run in release by `cargo xtask bench`; results in `docs/performance.md`.

use egui::{Event, Modifiers, MouseWheelUnit, Pos2, RawInput, Rect, TouchPhase, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_engine::synthetic::bench::{Samples, big_vault, canvas_vault, huge_note_file, notes, sized, spoil};
use pyrite_engine::synthetic::note_path;
use serde_json::{Value, json};

use crate::App;
use crate::palette::Palette;

/// A frame at 60 Hz.
const FRAME: f64 = 16.0;

/// A window on its own (no eframe): an egui context, the app and the clock.
struct Window {
    ctx: egui::Context,
    app: App,
    time: f64,
}

impl Window {
    fn new(s: Session) -> Window {
        let mut w = Window { ctx: egui::Context::default(), app: App::new(s), time: 0.0 };
        // The first frames install the fonts and lay everything out once.
        for _ in 0..3 {
            w.frame(Vec::new());
        }
        w
    }

    /// One frame with these input events; its time in ms.
    fn frame(&mut self, events: Vec<Event>) -> f64 {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        self.time += 1.0 / 60.0;
        let started = std::time::Instant::now();
        let app = &mut self.app;
        let out = self.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        });
        let _ = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        started.elapsed().as_secs_f64() * 1000.0
    }

    /// `n` frames, each with the events `events` makes, timed.
    fn frames(&mut self, n: usize, mut events: impl FnMut(usize) -> Vec<Event>) -> Samples {
        let mut t = Samples::new();
        for i in 0..n {
            let ev = events(i);
            t.time(|| self.frame(ev));
        }
        t
    }

    fn run(&mut self, id: &str, params: Value) -> Value {
        self.app.session.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
    }
}

fn session() -> Session {
    let mut s = Session::new(Document::new());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s
}

fn wheel(dy: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos2(700.0, 450.0)),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn typed(text: &str) -> Vec<Event> {
    vec![Event::Text(text.into())]
}

#[test]
#[ignore]
fn bench_frames_huge_note() {
    let lines = sized(200_000);
    let file = huge_note_file(lines).unwrap();
    let mut s = session();
    s.run("file.open", &json!({"path": file})).unwrap();
    for mode in ["source", "livePreview", "reading"] {
        s.run("workspace.setViewMode", &json!({"mode": mode})).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        let mut first = Samples::new();
        let mut w = first.time(|| Window::new(s));
        first.report(&format!("{mode}: first 3 frames (200k lines)"), 3.0 * 500.0);
        w.frames(20, |_| Vec::new()).report(&format!("{mode}: idle frame (200k lines)"), FRAME);
        w.frames(30, |_| wheel(-120.0)).report(&format!("{mode}: scrolling frame (200k lines)"), FRAME);
        if mode != "reading" {
            // Into a paragraph in the middle of the note (the view follows the caret there).
            let doc = &w.app.session.tab.doc;
            let middle = (doc.blocks.len() / 2..doc.blocks.len()).find(|b| {
                doc.block(*b)
                    .is_some_and(|b| b.text.starts_with("The ") && b.kind == pyrite_engine::model::BlockKind::Normal)
            });
            w.run("select.set", json!({"anchor": {"block": middle.unwrap_or(0), "off": 4}}));
            w.app.editor.reveal = true;
            w.frames(2, |_| Vec::new());
            let before = w.app.session.tab.doc.blocks.iter().map(|b| b.text.len()).sum::<usize>();
            w.frames(30, |_| typed("x")).report(&format!("{mode}: typing frame (200k lines)"), FRAME);
            let after = w.app.session.tab.doc.blocks.iter().map(|b| b.text.len()).sum::<usize>();
            assert_eq!(after, before + 30, "the frames typed into the note");
            w.frames(10, |_| {
                vec![Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            })
            .report(&format!("{mode}: Enter frame (200k lines)"), FRAME);
        }
        w.run("caret.docEnd", json!({}));
        w.app.editor.reveal = true;
        w.frames(1, |_| Vec::new()).report(&format!("{mode}: jump to the end (200k lines)"), FRAME);
        s = std::mem::replace(&mut w.app.session, session());
        // Leave the note unchanged for the next mode.
        while s.can_undo() {
            s.run("edit.undo", &json!({})).unwrap();
        }
    }
}

/// The left panel sliding: the panes change width at each frame, and the note with them.
#[test]
#[ignore]
fn bench_frames_panel() {
    let lines = sized(200_000);
    let file = huge_note_file(lines).unwrap();
    for (readable, text) in [(true, "a readable line"), (false, "the pane's width")] {
        let mut s = session();
        s.run("file.open", &json!({"path": file})).unwrap();
        s.options.readable_length = readable;
        let mut w = Window::new(s);
        w.frames(5, |_| wheel(-120.0));
        let mut sliding = Samples::new();
        for _ in 0..4 {
            w.run("workspace.toggleLeftSidebar", json!({}));
            for _ in 0..8 {
                sliding.time(|| w.frame(Vec::new()));
            }
        }
        sliding.report(&format!("left panel sliding, text as wide as {text} (200k lines)"), FRAME);
    }
}

#[test]
#[ignore]
fn bench_frames_vault() {
    let dir = big_vault().unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("file.open", &json!({"path": note_path(5, notes())})).unwrap();
    let n = notes();
    let mut w = Window::new(s);
    w.run("workspace.showFiles", json!({}));
    w.frames(1, |_| Vec::new()).report(&format!("file explorer: first frame ({n} notes)"), FRAME * 4.0);
    w.frames(20, |_| Vec::new()).report(&format!("file explorer: idle frame ({n} notes)"), FRAME);
    w.frames(20, |_| typed("x")).report(&format!("file explorer: typing frame ({n} notes)"), FRAME);
    w.run("workspace.showBacklinks", json!({}));
    w.frames(20, |_| Vec::new()).report(&format!("backlinks: idle frame ({n} notes)"), FRAME);
    w.run("workspace.showTags", json!({}));
    w.frames(20, |_| Vec::new()).report(&format!("tags: idle frame ({n} notes)"), FRAME);
    w.run("workspace.showSearch", json!({"query": "copper"}));
    w.frames(1, |_| Vec::new()).report(&format!("search pane: frame that searches ({n} notes)"), 200.0);
    w.frames(20, |_| Vec::new()).report(&format!("search pane: idle frame ({n} notes)"), FRAME);
    w.frames(10, |_| typed("x")).report(&format!("search pane: keystroke in its box ({n} notes)"), FRAME);
    // The query field had the keyboard: give it back to the note.
    w.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    w.frames(20, |_| typed("x")).report(&format!("search pane: typing in the note ({n} notes)"), FRAME);
    // The Quick Switcher: a frame per keystroke, then idle while the list shows.
    w.app.palette = Some(Palette { notes: true, ..Palette::default() });
    w.frames(1, |_| Vec::new()).report(&format!("quick switcher: open ({n} notes)"), FRAME * 4.0);
    w.frames(8, |i| typed(if i % 2 == 0 { "n" } else { "1" }))
        .report(&format!("quick switcher: keystroke frame ({n} notes)"), FRAME * 2.0);
    w.frames(20, |_| Vec::new()).report(&format!("quick switcher: idle frame ({n} notes)"), FRAME);
}

#[test]
#[ignore]
fn bench_frames_graph() {
    let dir = big_vault().unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("graph.openGlobal", &json!({})).unwrap();
    let mut first = Samples::new();
    let mut w = first.time(|| Window::new(s));
    first.report(&format!("graph: first 3 frames ({} notes)", notes()), 3.0 * 200.0);
    w.frames(30, |_| Vec::new()).report(&format!("graph: frame while it settles ({} notes)", notes()), FRAME);
    w.frames(20, |_| wheel(-120.0)).report(&format!("graph: zooming frame ({} notes)", notes()), FRAME);
}

#[test]
#[ignore]
fn bench_frames_canvas() {
    let cards = sized(20_000).min(pyrite_engine::canvas::MAX_ITEMS / 2);
    let dir = canvas_vault(cards).unwrap();
    spoil(&dir).unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("canvas.open", &json!({"path": "Board.canvas"})).unwrap();
    let mut w = Window::new(s);
    w.frames(20, |_| Vec::new()).report(&format!("canvas: idle frame ({cards} cards)"), FRAME);
    w.frames(20, |_| wheel(-120.0)).report(&format!("canvas: scrolling frame ({cards} cards)"), FRAME);
    let mut moves = Samples::new();
    for i in 0..10 {
        w.run("canvas.moveCard", json!({"id": format!("c{i}"), "x": i * 5, "y": 3}));
        moves.time(|| w.frame(Vec::new()));
    }
    moves.report(&format!("canvas: frame after a move ({cards} cards)"), FRAME);
}

#[test]
#[ignore]
fn bench_frames_tabs() {
    let dir = big_vault().unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    // Room is left for the two panes split below (each opens a tab).
    for i in 0..pyrite_engine::tabs::MAX_TABS - 3 {
        s.run("file.open", &json!({"path": note_path(i, notes()), "newTab": true})).unwrap();
    }
    let mut w = Window::new(s);
    w.frames(20, |_| Vec::new()).report("98 tabs: idle frame", FRAME);
    w.frames(20, |_| typed("x")).report("98 tabs: typing frame", FRAME);
    let mut switch = Samples::new();
    for _ in 0..20 {
        w.run("workspace.nextTab", json!({}));
        switch.time(|| w.frame(Vec::new()));
    }
    switch.report("98 tabs: frame after switching tab", FRAME);
    w.run("workspace.splitVertical", json!({}));
    w.run("workspace.splitHorizontal", json!({}));
    w.frames(20, |_| Vec::new()).report("100 tabs, 3 panes: idle frame", FRAME);
}
