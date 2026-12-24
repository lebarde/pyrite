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
use pyrite_engine::synthetic::bench::{
    Samples, big_vault, big_vault_named, canvas_vault, huge_note_file, notes, sized, spoil, told_vault,
};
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
    /// The window's size, in points.
    size: egui::Vec2,
}

impl Window {
    fn new(s: Session) -> Window {
        Window::sized(s, vec2(1400.0, 900.0))
    }

    /// A phone's screen in portrait (a Pixel 9 Pro's, in points): the compact layout.
    fn phone(s: Session) -> Window {
        Window::sized(s, vec2(412.0, 915.0))
    }

    fn sized(s: Session, size: egui::Vec2) -> Window {
        let mut w = Window { ctx: egui::Context::default(), app: App::new(s), time: 0.0, size };
        // The first frames install the fonts and lay everything out once.
        for _ in 0..3 {
            w.frame(Vec::new());
        }
        w
    }

    /// One frame with these input events; its time in ms.
    fn frame(&mut self, events: Vec<Event>) -> f64 {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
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
    // A note saved (as autosave does while typing): the explorer reads the vault's tree again.
    let mut saved = Samples::new();
    for _ in 0..5 {
        w.run("file.save", json!({}));
        saved.time(|| w.frame(Vec::new()));
    }
    saved.report(&format!("file explorer: the frame after a save ({n} notes)"), FRAME);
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

/// The graph on the map of 20,000 notes: at rest, all in view, zoomed in among the notes, and with a question.
#[test]
#[ignore]
fn bench_frames_map() {
    let count = sized(20_000);
    let mut s = session();
    s.run("vault.open", &json!({"path": told_vault(count).unwrap()})).unwrap();
    // Drawn before: these are the window's frames.
    s.run("map.search", &json!({"query": "nothing"})).unwrap();
    s.run("graph.openMap", &json!({})).unwrap();
    let mut w = Window::new(s);
    w.frames(3, |_| Vec::new()).report(&format!("map: first 3 frames ({count} notes)"), 3.0 * 200.0);
    w.frames(70, |_| Vec::new());
    w.frames(30, |_| Vec::new()).report(&format!("map: frame at rest, all in view ({count} notes)"), FRAME);
    w.frames(20, |_| wheel(60.0)).report(&format!("map: frame zooming in ({count} notes)"), FRAME);
    w.frames(20, |_| wheel(120.0)).report(&format!("map: frame among the notes ({count} notes)"), FRAME);
    w.frames(40, |_| wheel(-120.0)).report(&format!("map: frame zooming out ({count} notes)"), FRAME);
    w.app.run("graph.toggleLayout", json!({}));
    w.app.run("graph.toggleLayout", json!({}));
    w.frames(20, |_| Vec::new()).report(&format!("map: dots gliding to it ({count} notes)"), FRAME);
}

/// A note full of what the modules draw, over the big vault: what is asked goes through every note.
const DASHBOARD: &str = "\
```dataview\nTABLE status, length(file.outlinks) AS Links FROM #area3 SORT file.name DESC LIMIT 500\n```\n\n\
```dataview\nLIST FROM #area1 WHERE contains(file.name, \"99\")\n```\n\n\
```tasks\nnot done\nlimit 200\ngroup by filename\n```\n\n\
There are `= length(this.file.outlinks)` links here.\n\nend\n";

#[test]
#[ignore]
fn bench_frames_modules() {
    let dir = big_vault_named("-modules").unwrap();
    spoil(&dir).unwrap();
    std::fs::write(dir.join("Dashboard.md"), DASHBOARD).unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    for id in ["calendar", "icons", "recent-files", "homepage", "actions", "style-settings", "tag-tools", "templater"] {
        s.run("plugins.setCorePlugin", &json!({"plugin": id, "on": true})).unwrap();
    }
    let n = notes();
    // What is made on other threads, timed on its own.
    let mut read = Samples::new();
    s.run("file.open", &json!({"path": "Dashboard.md"})).unwrap();
    let ask = |s: &Session, i: usize| {
        let source = DASHBOARD.split("```").nth(1 + 2 * i).unwrap();
        let (language, source) = source.split_once('\n').unwrap();
        s.drawing(
            pyrite_engine::plugins::Subject::Block { info: language.into(), source: source.into() },
            s.open_note(),
        )
    };
    let _ = ask(&s, 0);
    let job = s.vault_job().expect("the vault to read");
    read.time(|| s.vault_read(job.run()));
    read.report(&format!("modules, on a thread: read the vault ({n} notes)"), 4000.0);
    for (i, what) in ["a table of 500 rows", "a list, by its names", "200 tasks by note"].iter().enumerate() {
        let mut t = Samples::new();
        for _ in 0..5 {
            let drawing = ask(&s, i).unwrap();
            t.time(|| drawing.draw());
        }
        t.report(&format!("modules, on a thread: {what} ({n} notes)"), 500.0);
    }
    let mut w = Window::new(s);
    let settle = |w: &mut Window| {
        let mut t = Samples::new();
        for i in 0..600 {
            t.time(|| w.frame(Vec::new()));
            if i > 5 && !w.app.editor.drawings.at_work() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        t
    };
    settle(&mut w).report("modules: frames while the drawings are made", FRAME);
    w.frames(30, |_| Vec::new()).report("modules: idle frame, a note full of queries", FRAME);
    w.frames(60, |_| wheel(-80.0)).report("modules: scrolling a note full of queries", FRAME);
    w.run("caret.docEnd", json!({}));
    w.frames(30, |_| typed("x")).report("modules: typing in a note full of queries", FRAME);
    // A note saved: it is read again, alone, and what asks the vault is asked again.
    let mut after = Samples::new();
    for _ in 0..5 {
        w.run("file.save", json!({}));
        after.time(|| w.frame(Vec::new()));
        settle(&mut w);
    }
    after.report("modules: the frame after a save", FRAME);
    w.run("workspace.showFiles", json!({}));
    w.run("ext.calendar.show", json!({}));
    w.frames(30, |_| Vec::new()).report("modules: idle, icons in the explorer, a calendar", FRAME);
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

/// An agent that gives its answer a word at a time, when `open` lets one go (once a frame,
/// as a model streams), or all at once while `flood`.
struct Drip {
    answer: String,
    events: std::collections::VecDeque<pyrite_harness::Event>,
    open: std::sync::Arc<std::sync::atomic::AtomicBool>,
    flood: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl pyrite_harness::Agent for Drip {
    fn start(&mut self, _: pyrite_harness::Turn<'_>) {
        use pyrite_harness::Event;
        self.events = self.answer.split_inclusive(' ').map(|w| Event::Said(w.to_string())).collect();
        self.events.push_back(Event::Spent(pyrite_harness::Spent {
            model: "drip".into(),
            calls: 1,
            ..Default::default()
        }));
        self.events.push_back(Event::Done);
    }
    fn poll(&mut self) -> Option<pyrite_harness::Event> {
        use std::sync::atomic::Ordering::Relaxed;
        (self.flood.load(Relaxed) || self.open.swap(false, Relaxed)).then(|| self.events.pop_front()).flatten()
    }
    fn result(&mut self, _: &pyrite_harness::Returned) {}
    fn stop(&mut self) {
        self.events.clear();
    }
}

/// The chat (2026-12-12, H8): a conversation of 60 turns, each answer some 1,600 characters of
/// Markdown; then an answer that grows a word a frame, as a model streams.
#[test]
#[ignore]
fn bench_frames_chat() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let dir = std::env::temp_dir().join(format!("pyrite-bench-chat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Note.md"), "A note.").unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    let mut w = Window::new(s);
    let paragraph = "The **concert** is in May, at the [[Note|church]] of the village; the choir \
                     sings *three* pieces, and the rehearsals are on Tuesday evenings. ";
    let answer = format!(
        "## What the notes say\n\n{}\n\n- First, the {}\n- Then, the {}\n\n{}",
        paragraph.repeat(4),
        paragraph,
        paragraph,
        paragraph.repeat(3)
    );
    let (open, flood) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(true)));
    let (o, f, a) = (Arc::clone(&open), Arc::clone(&flood), answer.clone());
    w.app.connect = Some(Box::new(move |_, _| {
        Box::new(Drip { answer: a.clone(), events: Default::default(), open: Arc::clone(&o), flood: Arc::clone(&f) })
    }));
    // (A frame tells the session the window has an assistant.)
    w.frame(Vec::new());
    w.run("chat.setConnector", json!({"name": "Home", "address": "http://127.0.0.1:1/v1"}));
    w.run("chat.addModel", json!({"model": "Home/drip"}));
    w.run("workspace.showChat", json!({}));
    w.frames(3, |_| Vec::new());
    for i in 0..60 {
        w.run("chat.send", json!({"text": format!("Question {i}: when is the concert?")}));
        for _ in 0..4 {
            w.frame(Vec::new());
        }
    }
    let records = w.app.chat.records().len();
    assert!(records >= 180, "60 turns: {records} records");
    w.frames(20, |_| Vec::new()).report("chat: idle frame (60 turns)", FRAME);
    let over_chat = |dy: f32| {
        let mut e = wheel(dy);
        e[0] = Event::PointerMoved(pos2(1200.0, 450.0));
        e
    };
    w.frames(30, |_| over_chat(120.0)).report("chat: scrolling frame (60 turns)", FRAME);
    flood.store(false, Relaxed);
    w.run("chat.send", json!({"text": "And the rehearsals?"}));
    w.frame(Vec::new());
    w.frames(60, |_| {
        open.store(true, Relaxed);
        Vec::new()
    })
    .report("chat: a word streamed a frame (60 turns)", FRAME);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The panels of 2026-12 on the note of 200,000 lines in Live Preview: the commands in their
/// place at the right (opened, a keystroke), the settings (each section's first frame, the
/// Assistant's among them), and the theme changed (light and dark, a built-in theme), which
/// computes every style again.
#[test]
#[ignore]
fn bench_frames_panels_and_themes() {
    let file = huge_note_file(sized(200_000)).unwrap();
    let mut s = session();
    s.run("file.open", &json!({"path": file})).unwrap();
    let mut w = Window::new(s);
    // The commands at the right, every one listed.
    let mut open = Samples::new();
    for _ in 0..5 {
        w.app.open_commands();
        open.time(|| w.frame(Vec::new()));
        w.frames(2, |_| Vec::new());
        w.app.palette = None;
        w.frames(2, |_| Vec::new());
    }
    open.report("commands at the right: open (every command)", 32.0);
    w.app.open_commands();
    w.frames(3, |_| Vec::new());
    w.frames(20, |_| Vec::new()).report("commands at the right: idle frame", FRAME);
    w.frames(8, |i| typed(&"link"[i % 4..i % 4 + 1])).report("commands at the right: keystroke frame", 32.0);
    w.app.palette = None;
    // The settings, each section.
    w.app.settings = Some(crate::settings::Dialog::default());
    w.frames(3, |_| Vec::new());
    assert!(w.app.settings.is_some(), "the settings show");
    let sections = pyrite_engine::cmd::settings::describe(&w.app.session)["sections"].as_array().map_or(0, Vec::len);
    let mut first = Samples::new();
    for i in 0..sections {
        if let Some(d) = w.app.settings.as_mut() {
            d.section = i;
        }
        first.time(|| w.frame(Vec::new()));
    }
    first.report(&format!("settings: a section's first frame ({sections} sections)"), FRAME);
    w.frames(20, |_| Vec::new()).report("settings: idle frame", FRAME);
    w.app.settings = None;
    w.frames(3, |_| Vec::new());
    // The theme: every style computed again.
    let mut changed = Samples::new();
    for scheme in ["dark", "light", "dark", "light"] {
        w.run("appearance.setScheme", json!({"scheme": scheme}));
        changed.time(|| w.frame(Vec::new()));
        w.frames(2, |_| Vec::new());
    }
    changed.report("theme: light or dark, the first frame (200k lines)", FRAME);
    let mut builtin = Samples::new();
    for theme in ["nocturne", "ember", "nocturne", "ember"] {
        w.run("appearance.setScheme", json!({"scheme": "dark"}));
        w.run("appearance.setTheme", json!({"builtin": theme}));
        builtin.time(|| w.frame(Vec::new()));
        w.frames(2, |_| Vec::new());
    }
    builtin.report("theme: a built-in theme, the first frame (200k lines)", FRAME);
    w.frames(20, |_| wheel(-120.0)).report("theme: scrolling frame in a built-in theme (200k lines)", FRAME);
}

/// The terminal (2026-12-12): a tab holding one, fed by hand (no program: the screen is
/// written with `feed`), filled with coloured text, and timed idle, written whole at each
/// frame (the worst case: the `cat` of a big file), and scrolling a 10,000-line history.
#[test]
#[ignore]
fn bench_frames_terminal() {
    // A screen of coloured text, as `ls --color` and a compiler's output paint it:
    // 60 lines of some 160 characters (a pane's width), a colour from the 7 ANSI ones
    // per line, bold every third word, one truecolor run per line.
    const LINES: usize = 60;
    const WORDS: usize = 20;
    let row = |n: usize| {
        let colour = format!("\x1b[3{}m", n % 7 + 1);
        let mut s = colour.clone();
        for w in 0..WORDS {
            if w % 3 == 2 {
                s.push_str("\x1b[1m");
            }
            if w == 4 {
                s.push_str(&format!("\x1b[38;2;{};{};{}m", 90 + n % 140, 140 - n % 90, 40 + n % 200));
            }
            s.push_str(&format!(" word{n}"));
            if w % 3 == 2 {
                // The bold ends; the line keeps its colour for the words that follow.
                s.push_str(&format!("\x1b[0m{colour}"));
            }
        }
        s.push_str("\x1b[0m\r\n");
        s
    };
    let screen: Vec<u8> = (0..LINES).flat_map(|n| row(n).into_bytes()).collect();
    let dir = std::env::temp_dir().join(format!("pyrite-bench-terminal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Note.md"), "A note.").unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    let mut w = Window::new(s);
    w.run("terminal.open", json!({}));
    // A terminal without a program (as the window's tests attach one); its clone shares
    // the same screen. The scrollback of the settings' default, for the third row.
    let tab = w.app.session.tab.terminal.clone().expect("a terminal tab");
    let options = pyrite_terminal::Options { scrollback: 10_000, ..pyrite_terminal::Options::default() };
    assert!(tab.attach(pyrite_terminal::Terminal::offline(&options, pyrite_terminal::Size::default())));
    let fed = || tab.terminal().expect("the attached terminal");
    // The window resizes the terminal to its pane.
    w.frames(3, |_| Vec::new());
    fed().feed(&screen);
    // What is timed is a terminal painted full: drawn in its pane, every row written.
    let id = w.app.session.tab.id;
    assert!(w.app.terminals.drawn(id).is_some(), "the terminal's tab is drawn");
    let rows = fed().screen().text();
    let written = rows.iter().filter(|r| r.contains("ord")).count();
    assert!(written + 1 >= rows.len() && rows.len() > 20, "a full screen: {rows:?}");
    w.frames(60, |_| Vec::new()).report("terminal: idle frame (a full screen)", FRAME);
    w.frames(60, |_| {
        fed().feed(&screen);
        Vec::new()
    })
    .report("terminal: a full screen written each frame", FRAME);
    // A full scrollback of history, scrolled with the wheel (7 lines a frame here).
    let history: Vec<u8> = (0..10_000).flat_map(|n| row(n).into_bytes()).collect();
    fed().feed(&history);
    w.frames(60, |_| wheel(120.0)).report("terminal: scrolling the history (10,000 lines)", FRAME);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A phone in portrait (the owner's: a Pixel 9 Pro), the vault of 20,000 notes: a note, the
/// files' drawer, the Quick Switcher at the bottom. Without the phone's own
/// slowness: a phone's core is some three to five times slower than this machine's.
#[test]
#[ignore]
fn bench_frames_phone() {
    let dir = big_vault().unwrap();
    let mut s = session();
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("file.open", &json!({"path": note_path(5, notes())})).unwrap();
    let n = notes();
    let mut w = Window::phone(s);
    assert!(w.app.compact, "the phone's layout");
    w.frames(20, |_| Vec::new()).report(&format!("phone: idle frame ({n} notes)"), FRAME);
    w.frames(20, |_| wheel(-120.0)).report(&format!("phone: scrolling frame ({n} notes)"), FRAME);
    w.frames(20, |_| typed("x")).report(&format!("phone: typing frame ({n} notes)"), FRAME);
    w.run("workspace.toggleLeftSidebar", json!({}));
    w.frames(30, |_| Vec::new());
    w.frames(20, |_| Vec::new()).report(&format!("phone: files' drawer, idle ({n} notes)"), FRAME);
    w.frames(20, |_| wheel(-120.0)).report(&format!("phone: files' drawer, scrolling ({n} notes)"), FRAME);
    w.run("workspace.toggleLeftSidebar", json!({}));
    w.frames(30, |_| Vec::new());
    let mut open = Samples::new();
    w.app.palette = Some(Palette { notes: true, ..Palette::default() });
    open.time(|| w.frame(Vec::new()));
    open.report(&format!("phone: Quick Switcher at the bottom, open ({n} notes)"), 64.0);
    w.frames(8, |i| typed(&"note"[i % 4..i % 4 + 1]))
        .report(&format!("phone: Quick Switcher, keystroke frame ({n} notes)"), 32.0);
    w.frames(20, |_| Vec::new()).report(&format!("phone: Quick Switcher, idle ({n} notes)"), FRAME);
}
