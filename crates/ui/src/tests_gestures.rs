//! One rule for opening a note with the mouse, whatever shows it: a click opens it in the tab,
//! Mod+click and the middle button in a new one ([`crate::shell::opens`]). Each view that shows
//! a note is tried with each gesture.

use crate::App;
use crate::tests::temp_root;
use egui::{Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pyrite_engine::Session;
use pyrite_engine::model::Document;
use serde_json::{Value, json};

/// The three ways to open a note, and whether each asks for a new tab.
const GESTURES: [(&str, PointerButton, Modifiers, bool); 3] = [
    ("click", PointerButton::Primary, Modifiers::NONE, false),
    ("Mod+click", PointerButton::Primary, Modifiers::COMMAND, true),
    ("middle button", PointerButton::Middle, Modifiers::NONE, true),
];

/// The columns of the window, left to right: the left sidebar, the note, the right sidebar.
#[derive(Clone, Copy)]
enum Column {
    Left,
    Middle,
    Right,
}

/// A window over a vault of two notes that link to each other, Home open and Goal to be
/// opened, once `commands` ran.
fn window(name: &str, commands: &[(&str, Value)]) -> (std::path::PathBuf, Harness<'static, App>) {
    let dir = temp_root().join(format!("pyrite-ui-gestures-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let home = "---\nsee: \"[[Goal]]\"\nalso:\n  - \"[[Goal]]\"\n---\nhome\n\n```query\nzebra\n```\n";
    std::fs::write(dir.join("Home.md"), home).unwrap();
    let goal = "---\ncoordinates: [48.85, 2.35]\nstatus: todo\n---\na zebra by [[Home]]\n";
    std::fs::write(dir.join("Goal.md"), goal).unwrap();
    let mut s = Session::new(Document::new());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Home.md"})).unwrap();
    for (id, params) in commands {
        s.run(id, params).unwrap_or_else(|e| panic!("{name}: {id}: {e}"));
    }
    let mut h = Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut App| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        App::new(s),
    );
    h.run_steps(8);
    (dir, h)
}

/// Where `label` shows in a column of the window, the first from the top: near its left, where
/// its text is, whatever room it has.
fn labelled(h: &Harness<'static, App>, label: &str, column: Column) -> Option<Pos2> {
    // Each sidebar takes less than a quarter of the window.
    let within = |p: Pos2| match column {
        Column::Left => p.x < 270.0,
        Column::Middle => (270.0..=900.0).contains(&p.x),
        Column::Right => p.x > 900.0,
    };
    let mut found: Vec<Pos2> = h
        .get_all_by_label(label)
        .map(|n| n.rect())
        .map(|r| egui::pos2(r.center().x.min(r.left() + 14.0), r.center().y))
        .filter(|p| within(*p))
        .collect();
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    found.first().copied()
}

/// Try the three gestures on what `find` finds, and say which don't do what they should.
fn wrong(
    name: &str,
    commands: &[(&str, Value)],
    find: impl Fn(&Harness<'static, App>) -> Option<Pos2>,
    clicks_open: bool,
) -> Vec<String> {
    let mut wrong = Vec::new();
    for (gesture, button, held, new_tab) in GESTURES {
        if button == PointerButton::Primary && !clicks_open {
            continue;
        }
        let (dir, mut h) = window(name, commands);
        let before = h.state().session.tabs().len();
        let Some(at) = find(&h) else {
            wrong.push(format!("{name}: Goal doesn't show"));
            break;
        };
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::ModifiersChanged(held));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: held });
        }
        h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(3);
        let s = &h.state().session;
        let shown = s.tab.path.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
        let opened = s.tabs().len().saturating_sub(before);
        if shown.as_deref() != Some("Goal") || opened != usize::from(new_tab) {
            wrong.push(format!("{name}, {gesture}: shows {shown:?}, {opened} new tab(s)"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    wrong
}

#[test]
fn every_view_opens_a_note_by_the_same_gestures() {
    let goal = |column| move |h: &Harness<'static, App>| labelled(h, "Goal", column);
    let line = |column| move |h: &Harness<'static, App>| labelled(h, "a zebra by [[Home]]", column);
    let base = |view: &'static str| {
        let group = ("bases.setGroup", json!({"property": "status"}));
        [("bases.new", json!({"name": "All", "folder": ""})), group, (view, json!({}))]
    };
    let mut found = Vec::new();
    // The side panels.
    found.extend(wrong("explorer", &[("workspace.showFiles", json!({}))], goal(Column::Left), true));
    let search = [("workspace.showSearch", json!({"query": "zebra"}))];
    found.extend(wrong("search", &search, goal(Column::Left), true));
    found.extend(wrong("search line", &search, line(Column::Left), true));
    let backlinks = [("workspace.showBacklinks", json!({}))];
    found.extend(wrong("backlinks", &backlinks, goal(Column::Right), true));
    found.extend(wrong("backlink's line", &backlinks, line(Column::Right), true));
    let bookmark = [
        ("file.open", json!({"path": "Goal.md"})),
        ("bookmark.toggleFile", json!({})),
        ("file.open", json!({"path": "Home.md"})),
        ("workspace.showBookmarks", json!({})),
    ];
    found.extend(wrong("bookmarks", &bookmark, goal(Column::Left), true));
    // Around and in the note.
    let link = |h: &Harness<'static, App>| labelled(h, "Open link", Column::Middle);
    found.extend(wrong("property", &[], link, true));
    let pill = |h: &Harness<'static, App>| labelled(h, "[[Goal]]", Column::Middle);
    found.extend(wrong("property's item", &[], pill, true));
    let foot = [("link.setBacklinksInDocument", json!({"value": true}))];
    found.extend(wrong("foot of the note", &foot, goal(Column::Middle), true));
    let query = |h: &Harness<'static, App>| {
        let block = h.state().session.tab.doc.blocks.iter().position(|b| b.text.starts_with("```query")).unwrap();
        h.state().editor.embed_rect(block).map(|r| r.left_top() + vec2(12.0, 44.0))
    };
    found.extend(wrong("query block", &[], query, true));
    // The views that take the tab.
    for view in ["bases.viewTable", "bases.viewCards", "bases.viewList", "bases.viewKanban"] {
        found.extend(wrong(view, &base(view), goal(Column::Middle), true));
    }
    let pin = |h: &Harness<'static, App>| h.state().base_view.map.shown().0.first().map(|(_, p)| *p);
    found.extend(wrong("map", &base("bases.viewMap"), pin, true));
    let dot = |h: &Harness<'static, App>| h.state().graph.screen_pos("Goal.md");
    found.extend(wrong("graph", &[("graph.openGlobal", json!({}))], dot, true));
    // A click selects a card: only the middle button opens it.
    let board = [("canvas.new", json!({"name": "Board"})), ("canvas.addNote", json!({"file": "Goal.md"}))];
    let card = |h: &Harness<'static, App>| {
        let s = &h.state().session;
        let id = s.tab.canvas.as_ref().unwrap().canvas.nodes.first().unwrap().id.clone();
        h.state().board.screen_rect(s, &id).map(|r| r.center())
    };
    found.extend(wrong("canvas", &board, card, false));
    assert!(found.is_empty(), "{found:#?}");
}

/// A page preview opens its note as the link it comes from would.
#[test]
fn a_preview_opens_its_note_by_the_same_gestures() {
    let links = [("caret.docEnd", json!({})), ("text.insert", json!({"text": "\n\nto [[Goal]]"}))];
    for (gesture, button, held, new_tab) in GESTURES {
        let (dir, mut h) = window("preview", &links);
        h.state_mut().run("link.preview", json!({}));
        h.run_steps(3);
        let at = h.state().preview.shown().map(|(_, r)| r.center()).expect("the preview shows");
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::ModifiersChanged(held));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: held });
        }
        h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(3);
        let s = &h.state().session;
        assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("Goal.md")), "{gesture}");
        assert_eq!(s.tabs().len(), 1 + usize::from(new_tab), "{gesture}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
