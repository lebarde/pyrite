//! The theme's transitions in the window (owner's request): what is hovered or chosen goes to its
//! new look little by little, then the window rests. And its animations (owner's request): what
//! the theme animates goes through its keyframes by the window's time, the window awake while it
//! does.

use std::time::Duration;

use crate::App;
use egui::{Color32, Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::Session;
use pyrite_engine::model::Document;
use serde_json::json;

/// The time between two frames, as a screen's.
const FRAME: f32 = 1.0 / 60.0;

/// A window on `s` with the real time between its frames (kittest's own is longer than any
/// transition), at rest.
fn harness(s: Session) -> Harness<'static, App> {
    let mut h =
        Harness::builder().with_size(egui::vec2(900.0, 600.0)).with_step_dt(FRAME).with_max_steps(60).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            App::new(s),
        );
    h.run();
    h
}

fn note() -> Session {
    Session::new(Document::from_text("one\ntwo").unwrap())
}

/// [`note`], under a theme of these rules.
fn themed(css: &str) -> Session {
    let mut s = note();
    s.run("appearance.setTheme", &json!({"css": css})).unwrap();
    s
}

/// Buttons whose look is easy to tell: black, white under the pointer, over 10 frames.
const BUTTONS: &str = "toolbar button { background: #000000; transition: background 160ms linear; }\
                       toolbar button:hover { background: #ffffff; }";

/// Every shape painted at the last frame.
pub(crate) fn shapes(h: &Harness<'_, App>) -> Vec<Shape> {
    fn flat(s: &Shape, out: &mut Vec<Shape>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| flat(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| flat(&s.shape, &mut out));
    out
}

/// What fills the box at `r`, if anything.
fn fill(h: &Harness<'_, App>, r: egui::Rect) -> Option<Color32> {
    shapes(h).iter().find_map(|s| match s {
        Shape::Rect(b) if b.rect.center().distance(r.center()) < 1.0 && b.fill.a() > 0 => Some(b.fill),
        _ => None,
    })
}

/// How white the ribbon's Open Graph is, 0 to 255.
fn white(h: &Harness<'_, App>) -> u8 {
    fill(h, h.get_by_label("Open Graph").rect()).expect("a filled box").r()
}

/// Whether the window waits for something to happen before its next frame.
pub(crate) fn at_rest(h: &Harness<'_, App>) -> bool {
    h.output().viewport_output.values().all(|v| v.repaint_delay > Duration::ZERO)
}

/// The pointer over Open Graph, or away from it; one frame.
fn point(h: &mut Harness<'_, App>, over: bool) {
    let at = if over { h.get_by_label("Open Graph").rect().center() } else { egui::pos2(500.0, 400.0) };
    h.hover_at(at);
    h.step();
}

/// A button under the pointer takes its look little by little, the first step in the very frame
/// the pointer comes; then the window rests.
#[test]
fn a_button_hovered_changes_little_by_little() {
    let mut h = harness(themed(BUTTONS));
    assert_eq!(white(&h), 0);
    point(&mut h, true);
    let mut seen = vec![white(&h)];
    while !at_rest(&h) {
        h.step();
        seen.push(white(&h));
    }
    assert!(seen[0] > 0, "its answer shows at once: {seen:?}");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "never back: {seen:?}");
    assert!(seen.iter().filter(|w| (1..255).contains(*w)).count() >= 5, "little by little: {seen:?}");
    assert!(seen.len() <= 14, "for the time the theme says: {seen:?}");
    assert_eq!(seen.last(), Some(&255));
    for _ in 0..5 {
        h.step();
        assert!(at_rest(&h), "nothing moves any more");
    }
}

/// The pointer that leaves half-way: the button comes back from where it was.
#[test]
fn a_button_left_half_way_comes_back_from_there() {
    let mut h = harness(themed(BUTTONS));
    point(&mut h, true);
    (0..3).for_each(|_| h.step());
    let half = white(&h);
    assert!((30..200).contains(&half), "{half}");
    point(&mut h, false);
    let back = white(&h);
    assert!(back < half && back > half.saturating_sub(40), "no jump: {half} then {back}");
    h.run();
    assert_eq!(white(&h), 0);
}

/// The built-in theme's buttons do too; a snippet of one line stops it all, the menus' and the
/// windows' fade with it.
#[test]
fn a_snippet_turns_the_transitions_off() {
    // How many looks the button takes once hovered, and how long what opens fades in.
    let looks = |s: Session| {
        let mut h = harness(s);
        let button = h.get_by_label("Open Graph").rect();
        point(&mut h, true);
        let mut seen = vec![fill(&h, button)];
        for _ in 0..20 {
            h.step();
            seen.push(fill(&h, button));
        }
        assert!(at_rest(&h));
        seen.dedup();
        (seen.len(), h.ctx.global_style().animation_time)
    };
    let (moving, fade) = looks(note());
    assert!(moving >= 5, "{moving}");
    assert!((fade - 0.12).abs() < 0.001, "{fade}");
    assert_eq!(looks(themed("* { transition: none }")), (1, 0.0));
    assert_eq!(looks(themed(":root { --transition-fast: 0ms }")), (1, 0.0));
}

/// A new theme shows at once: nothing goes from the old one's colours.
#[test]
fn a_new_theme_shows_at_once() {
    let mut h = harness(themed(BUTTONS));
    let red = BUTTONS.replace("#000000", "#ff0000");
    h.state_mut().session.run("appearance.setTheme", &json!({"css": red})).unwrap();
    h.step();
    assert_eq!(fill(&h, h.get_by_label("Open Graph").rect()), Some(Color32::RED));
}

/// A button held down has the look of `:active`.
#[test]
fn a_button_pressed_shows_it() {
    let mut h = harness(themed("* { transition: none } toolbar button:active { background: #ff0000 }"));
    let at = h.get_by_label("Open Graph").rect();
    h.hover_at(at.center());
    h.drag_at(at.center());
    h.run();
    assert_eq!(fill(&h, at), Some(Color32::RED));
}

/// How much is painted over the ribbon's column.
fn in_the_ribbon(h: &Harness<'_, App>) -> usize {
    let column = egui::Rect::from_x_y_ranges(h.get_by_label("Open Graph").rect().x_range(), 0.0..=600.0);
    let seen = h.output().shapes.iter().map(|s| s.clip_rect.intersect(s.shape.visual_bounding_rect()));
    seen.filter(|r| r.intersect(column).is_positive()).count()
}

/// The left panel slides out and in, the note following its edge, and never over the ribbon.
#[test]
fn the_left_panel_slides() {
    let mut h = harness(note());
    let left = |h: &Harness<'_, App>| h.state().editor.view_rect.unwrap().left();
    for open in [false, true] {
        let from = left(&h);
        h.state_mut().run("workspace.toggleLeftSidebar", json!({"value": open}));
        let (mut seen, mut ribbons) = (Vec::new(), Vec::new());
        h.step();
        while !at_rest(&h) {
            seen.push(left(&h));
            ribbons.push(in_the_ribbon(&h));
            h.step();
        }
        let (to, ribbon) = (left(&h), in_the_ribbon(&h));
        assert!((from - to).abs() > 200.0, "{from} then {to}");
        let between = seen.iter().filter(|x| **x > from.min(to) + 1.0 && **x < from.max(to) - 1.0).count();
        assert!(between >= 4, "{seen:?}");
        assert!(ribbons.iter().all(|n| *n == ribbon), "{ribbons:?}, then {ribbon}");
    }
}

/// The right panel slides in, to the chat's width, and out; dragged by its edge, it follows the
/// pointer at once.
#[test]
fn the_right_panel_slides() {
    let mut s = note();
    s.vault_root = Some(crate::tests::temp_root());
    s.run("workspace.toggleRightSidebar", &json!({"value": false})).unwrap();
    let mut h = harness(s);
    h.state_mut().connect = Some(Box::new(|_, _| Box::new(pyrite_harness::testing::Script::default())));
    h.run();
    let right = |h: &Harness<'_, App>| h.state().editor.view_rect.unwrap().right();
    let steps = [
        ("workspace.showOutline", json!({})),
        ("workspace.showChat", json!({})),
        ("workspace.showOutline", json!({})),
        ("workspace.toggleRightSidebar", json!({"value": false})),
    ];
    for (id, params) in steps {
        let from = right(&h);
        h.state_mut().run(id, params);
        let mut seen = Vec::new();
        h.step();
        while !at_rest(&h) && seen.len() < 60 {
            seen.push(right(&h));
            h.step();
        }
        let to = right(&h);
        assert!((from - to).abs() > 90.0, "{id}: {from} then {to}");
        let between = seen.iter().filter(|x| **x > from.min(to) + 1.0 && **x < from.max(to) - 1.0).count();
        assert!(between >= 3, "{id}: {from} to {to}: {seen:?}");
        let goes_one_way = seen.windows(2).all(|w| (w[1] - w[0]) * (to - from) >= -0.1);
        assert!(goes_one_way, "{id}: {from} to {to}: {seen:?}");
    }
    h.state_mut().run("workspace.showOutline", json!({}));
    h.run();
    // Its edge, where the pointer says so.
    let before = right(&h);
    let edge = (500..900).map(|x| egui::pos2(x as f32, 300.0)).find(|at| {
        h.hover_at(*at);
        h.step();
        h.output().platform_output.cursor_icon == egui::CursorIcon::ResizeColumn
    });
    let edge = edge.expect("an edge to drag");
    let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
    h.event(egui::Event::PointerButton { pos: edge, button, pressed: true, modifiers });
    h.step();
    h.hover_at(edge - egui::vec2(100.0, 0.0));
    h.run_steps(2);
    assert!((before - right(&h) - 100.0).abs() < 10.0, "{before} then {}", right(&h));
}

/// A row of the explorer is known by its note: the list changing above it (a folder opened)
/// doesn't make it look chosen anew, nor another row look left.
#[test]
fn a_row_moved_by_the_list_does_not_change_its_look() {
    let dir = crate::tests::temp_root().join(format!("pyrite-ui-row-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("F")).unwrap();
    for path in ["F/In.md", "F/Out.md", "Z.md"] {
        std::fs::write(dir.join(path), "x\n").unwrap();
    }
    let mut s = Session::new(Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Z.md"})).unwrap();
    s.run("files.toggleFolder", &json!({"path": "F", "open": false})).unwrap();
    s.run("appearance.setTheme", &json!({"css": "sidebar item.is-active { background: #ff0000 }"})).unwrap();
    let mut h = harness(s);
    h.state_mut().run("files.toggleFolder", json!({"path": "F", "open": true}));
    h.step();
    h.step();
    let red: Vec<Color32> = shapes(&h)
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(b) if b.fill.r() > 0 && b.fill.g() == 0 && b.fill.b() == 0 => Some(b.fill),
            _ => None,
        })
        .collect();
    assert_eq!(red, [Color32::RED], "one row, wholly");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A switch's knob slides from one end to the other.
#[test]
fn a_switch_slides() {
    use crate::look::Look;
    let theme = note().appearance.theme().clone();
    let mut h = Harness::builder().with_step_dt(FRAME).with_max_steps(60).build_ui_state(
        |ui, (look, on): &mut (Look, bool)| {
            look.start_frame(ui.ctx());
            crate::switch::switch(ui, look, on, "Spell check");
            look.end_frame(ui.ctx());
        },
        (Look::new(theme), false),
    );
    h.run();
    let knob = |h: &Harness<'_, (Look, bool)>| {
        let circle = h.output().shapes.iter().find_map(|s| match &s.shape {
            Shape::Circle(c) => Some(c.center.x),
            _ => None,
        });
        circle.expect("a knob")
    };
    let off = knob(&h);
    h.get_by_label("Spell check").click();
    h.step();
    let start = knob(&h);
    h.step();
    h.step();
    let way = knob(&h);
    h.run();
    let on = knob(&h);
    assert!(on - off > 8.0, "{off} then {on}");
    assert!(start - off < 2.0, "it starts slowly: {off} then {start}");
    assert!(way > start && way < on, "{start}, {way}, {on}");
}

/// The ribbon's buttons, from black to white in a second, forever.
const PULSE: &str = "@keyframes pulse { from { background: #000000 } to { background: #ffffff } } \
                     toolbar button { animation: pulse 1s linear infinite }";

/// A window at rest given the theme `css`, whose next frame will be its first.
fn animated(css: &str) -> Harness<'static, App> {
    let mut h = harness(note());
    h.state_mut().session.run("appearance.setTheme", &json!({"css": css})).unwrap();
    h
}

/// The frame at egui's `time`.
pub(crate) fn frame_at(h: &mut Harness<'_, App>, time: f64) {
    h.input_mut().time = Some(time);
    h.step();
}

/// How white Open Graph is in the frame at `time`.
fn white_at(h: &mut Harness<'_, App>, time: f64) -> u8 {
    frame_at(h, time);
    white(h)
}

/// An animation goes through its keyframes by the window's time, from the frame its node is
/// first shown in, and keeps asking for frames.
#[test]
fn an_animation_follows_the_window_time() {
    let mut h = animated(PULSE);
    assert_eq!(white_at(&mut h, 10.0), 0, "its first keyframe");
    assert_eq!(white_at(&mut h, 10.25), 64);
    assert_eq!(white_at(&mut h, 10.5), 128);
    assert_eq!(white_at(&mut h, 12.75), 191, "again and again");
    assert!(!at_rest(&h), "a loop keeps the window awake");
}

/// An animation played twice stays where it ended, and the window rests.
#[test]
fn an_animation_that_ended_lets_the_window_rest() {
    let mut h = animated(&PULSE.replace("infinite", "2 forwards"));
    assert_eq!(white_at(&mut h, 10.0), 0);
    assert_eq!(white_at(&mut h, 11.5), 128);
    assert!(!at_rest(&h));
    assert_eq!(white_at(&mut h, 12.5), 255, "where its second time ended");
    for _ in 0..3 {
        h.step();
        assert!(at_rest(&h), "nothing moves any more");
    }
    assert_eq!(white(&h), 255);
}

/// The points of the lines drawn in `r`.
pub(crate) fn lines_in(h: &Harness<'_, App>, r: egui::Rect) -> Vec<egui::Pos2> {
    let inside = |p: &egui::epaint::PathShape| p.points.iter().all(|q| r.expand(1.0).contains(*q));
    let paths = shapes(h).into_iter().filter_map(|s| match s {
        Shape::Path(p) if inside(&p) => Some(p.points),
        _ => None,
    });
    paths.flatten().collect()
}

/// A button's icon turns as its `rotate` goes: a spinner of quarter turns.
#[test]
fn an_icon_turns_as_its_animation_says() {
    let mut h =
        animated("@keyframes spin { to { rotate: 1turn } } toolbar button { animation: spin 1s steps(4) infinite }");
    let button = h.get_by_label("Open Graph").rect();
    frame_at(&mut h, 10.0);
    let still = lines_in(&h, button);
    frame_at(&mut h, 10.3);
    let turned = lines_in(&h, button);
    assert!(!still.is_empty() && still.len() == turned.len(), "{still:?}, {turned:?}");
    let c = button.center();
    let quarter = |p: egui::Pos2| c + egui::vec2(c.y - p.y, p.x - c.x);
    for (from, to) in still.iter().zip(&turned) {
        assert!(quarter(*from).distance(*to) < 0.01, "{from:?} turned a quarter is not {to:?}");
    }
}
